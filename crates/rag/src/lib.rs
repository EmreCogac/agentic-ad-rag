//! Chunking, ingestion, and tenant-scoped Qdrant retrieval.

mod chunker;
mod identity;
#[cfg(feature = "integration-test-support")]
pub mod test_support;

use agentic_ad_core::{Error, Result, TenantScope};
use agentic_ad_embeddings::EmbeddingProvider;
use qdrant_client::qdrant::{
    value, vectors_config, Condition, CountPointsBuilder, CreateCollectionBuilder,
    CreateFieldIndexCollectionBuilder, DeletePointsBuilder, Distance, FieldType, Filter,
    PayloadIncludeSelector, PayloadSchemaType, PointId, PointStruct, QueryPointsBuilder, Range,
    ScoredPoint, ScrollPointsBuilder, UpsertPointsBuilder, VectorParamsBuilder,
};
use qdrant_client::{Payload, Qdrant};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// Most documents returned by [`RagStore::list_documents`].
pub const MAX_LISTED_DOCUMENTS: usize = 500;
/// Approximate cap on chunks scanned by one listing (checked per page).
pub const MAX_LISTED_CHUNKS: usize = 50_000;
const LIST_PAGE_SIZE: u32 = 512;

/// Limits and collection namespace for the RAG store.
#[derive(Debug, Clone)]
pub struct RagConfig {
    /// Qdrant gRPC URL. Defaults to `QDRANT_URL` or `http://localhost:6334`.
    pub qdrant_url: String,
    /// Namespace for all collections managed by this store; must end in `_`.
    pub collection_prefix: String,
    /// Maximum Unicode characters in each chunk.
    pub chunk_size_chars: usize,
    /// Unicode characters repeated between adjacent chunks.
    pub chunk_overlap_chars: usize,
    /// Maximum UTF-8 bytes accepted for a document or search query.
    pub max_input_bytes: usize,
    /// Maximum texts in one embedding request.
    pub embedding_batch_size: usize,
}

impl Default for RagConfig {
    fn default() -> Self {
        Self {
            qdrant_url: std::env::var("QDRANT_URL")
                .unwrap_or_else(|_| "http://localhost:6334".into()),
            collection_prefix: "agentic_ad_".into(),
            chunk_size_chars: 800,
            chunk_overlap_chars: 100,
            max_input_bytes: 1_048_576,
            embedding_batch_size: 32,
        }
    }
}

impl RagConfig {
    fn validate(&self) -> Result<()> {
        if self.collection_prefix.is_empty()
            || self.collection_prefix.len() > 64
            || !self.collection_prefix.ends_with('_')
            || !self
                .collection_prefix
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err(Error::Storage(
                "collection prefix must contain 1..=64 ASCII letters, digits or underscores and end in underscore".into(),
            ));
        }
        if self.chunk_size_chars == 0 || self.chunk_overlap_chars >= self.chunk_size_chars {
            return Err(Error::Storage("invalid chunk size or overlap".into()));
        }
        if self.max_input_bytes == 0 || self.embedding_batch_size == 0 {
            return Err(Error::Storage(
                "input limit and batch size must be positive".into(),
            ));
        }
        Ok(())
    }
}

/// Type of stored company knowledge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnowledgeKind {
    /// Product description or facts.
    Product,
    /// Company voice and style.
    BrandVoice,
    /// Past campaign material.
    Campaign,
    /// Any other company knowledge.
    Other,
}

impl KnowledgeKind {
    /// Stable lowercase name, as stored in the payload and used by the API.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Product => "product",
            Self::BrandVoice => "brand_voice",
            Self::Campaign => "campaign",
            Self::Other => "other",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        match value {
            "product" => Ok(Self::Product),
            "brand_voice" => Ok(Self::BrandVoice),
            "campaign" => Ok(Self::Campaign),
            "other" => Ok(Self::Other),
            _ => Err(Error::Storage(
                "invalid knowledge kind in Qdrant payload".into(),
            )),
        }
    }
}

/// One tenant-scoped search result.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Original document identifier.
    pub doc_id: String,
    /// Zero-based chunk position in that document.
    pub chunk_index: usize,
    /// Stored chunk text.
    pub text: String,
    /// Embedding provider and model identifier.
    pub embedding_model_id: String,
    /// Source knowledge type.
    pub kind: KnowledgeKind,
    /// Qdrant cosine similarity score.
    pub score: f32,
}

/// Metadata about one stored document. Never includes document text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentSummary {
    /// Document identifier.
    pub doc_id: String,
    /// Knowledge type the document was stored as.
    pub kind: KnowledgeKind,
    /// Number of stored chunks.
    pub chunks: usize,
    /// Embedding models that hold chunks of this document, sorted.
    pub embedding_model_ids: Vec<String>,
}

/// One tenant's documents, sorted by id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DocumentList {
    /// Documents, at most [`MAX_LISTED_DOCUMENTS`].
    pub documents: Vec<DocumentSummary>,
    /// True if documents or chunks were left out because of the caps.
    pub truncated: bool,
}

/// Groups chunk payloads into per-document summaries under a document cap.
struct DocumentAggregator {
    documents: BTreeMap<String, (KnowledgeKind, usize, BTreeSet<String>)>,
    max_documents: usize,
    truncated: bool,
}

impl DocumentAggregator {
    fn new(max_documents: usize) -> Self {
        Self {
            documents: BTreeMap::new(),
            max_documents,
            truncated: false,
        }
    }

    fn add(&mut self, doc_id: String, kind: KnowledgeKind, model_id: String) {
        if !self.documents.contains_key(&doc_id) && self.documents.len() >= self.max_documents {
            self.truncated = true;
            return;
        }
        let entry = self
            .documents
            .entry(doc_id)
            .or_insert_with(|| (kind, 0, BTreeSet::new()));
        entry.1 += 1;
        entry.2.insert(model_id);
    }

    fn finish(self) -> DocumentList {
        DocumentList {
            documents: self
                .documents
                .into_iter()
                .map(|(doc_id, (kind, chunks, models))| DocumentSummary {
                    doc_id,
                    kind,
                    chunks,
                    embedding_model_ids: models.into_iter().collect(),
                })
                .collect(),
            truncated: self.truncated,
        }
    }
}

/// Owns Qdrant access and applies tenant filters to every point operation.
pub struct RagStore {
    client: Qdrant,
    config: RagConfig,
}

impl RagStore {
    /// Build a gRPC client from the supplied configuration.
    pub fn new(config: RagConfig) -> Result<Self> {
        config.validate()?;
        let client = Qdrant::from_url(&config.qdrant_url)
            .build()
            .map_err(storage_error)?;
        Ok(Self { client, config })
    }

    /// Ingest a document, overwriting its chunks and then deleting stale chunks.
    /// Returns the number of chunks stored.
    pub async fn ingest(
        &self,
        scope: &TenantScope,
        doc_id: &str,
        kind: KnowledgeKind,
        text: &str,
        embedder: &dyn EmbeddingProvider,
    ) -> Result<usize> {
        let started = Instant::now();
        self.check_input(text)?;
        if doc_id.is_empty() {
            return Err(Error::Storage("document id must not be empty".into()));
        }
        let dimensions = self.dimensions(embedder)?;
        let collection =
            identity::collection_name(&self.config.collection_prefix, embedder.id(), dimensions);
        self.ensure_collection(&collection, dimensions).await?;
        let chunks = chunker::chunk_text(
            text,
            self.config.chunk_size_chars,
            self.config.chunk_overlap_chars,
        )?;
        let points = self
            .embed_chunks(scope, doc_id, kind, &chunks, embedder)
            .await?;
        if !points.is_empty() {
            self.client
                .upsert_points(UpsertPointsBuilder::new(&collection, points).wait(true))
                .await
                .map_err(storage_error)?;
        }
        self.delete_stale_chunks(scope, doc_id, &collection, chunks.len())
            .await?;
        tracing::info!(
            tenant_id = scope.tenant().as_str(),
            doc_id,
            chunk_count = chunks.len(),
            duration_ms = started.elapsed().as_secs_f64() * 1000.0,
            "rag ingest completed"
        );
        Ok(chunks.len())
    }

    /// Search the selected embedding collection for this tenant only.
    pub async fn search(
        &self,
        scope: &TenantScope,
        query: &str,
        top_k: usize,
        embedder: &dyn EmbeddingProvider,
    ) -> Result<Vec<Hit>> {
        let started = Instant::now();
        self.check_input(query)?;
        if query.is_empty() || top_k == 0 {
            return Err(Error::Storage("query and top_k must be non-empty".into()));
        }
        let dimensions = self.dimensions(embedder)?;
        let collection =
            identity::collection_name(&self.config.collection_prefix, embedder.id(), dimensions);
        if !self
            .client
            .collection_exists(&collection)
            .await
            .map_err(storage_error)?
        {
            tracing::info!(
                tenant_id = scope.tenant().as_str(),
                doc_ids = ?Vec::<&str>::new(),
                chunk_count = 0,
                duration_ms = started.elapsed().as_secs_f64() * 1000.0,
                "rag search completed"
            );
            return Ok(Vec::new());
        }
        self.check_collection(&collection, dimensions).await?;
        let vectors = embedder.embed(&[query.to_owned()]).await?;
        let vector = self.validate_vectors(vectors, 1, dimensions)?.remove(0);
        let response = self
            .client
            .query(
                QueryPointsBuilder::new(&collection)
                    .query(vector)
                    .filter(tenant_filter(scope))
                    .limit(
                        top_k
                            .try_into()
                            .map_err(|_| Error::Storage("top_k is too large".into()))?,
                    )
                    .with_payload(true),
            )
            .await
            .map_err(storage_error)?;
        let hits: Vec<Hit> = response
            .result
            .into_iter()
            .map(Hit::try_from)
            .collect::<Result<_>>()?;
        let doc_ids: Vec<&str> = hits.iter().map(|hit| hit.doc_id.as_str()).collect();
        tracing::info!(
            tenant_id = scope.tenant().as_str(),
            doc_ids = ?doc_ids,
            chunk_count = hits.len(),
            duration_ms = started.elapsed().as_secs_f64() * 1000.0,
            "rag search completed"
        );
        Ok(hits)
    }

    /// Delete a document for this tenant from collections in this store's namespace.
    pub async fn delete_document(&self, scope: &TenantScope, doc_id: &str) -> Result<()> {
        let started = Instant::now();
        if doc_id.is_empty() {
            return Err(Error::Storage("document id must not be empty".into()));
        }
        let collections = self
            .client
            .list_collections()
            .await
            .map_err(storage_error)?;
        let filter = Filter::must([
            Condition::matches("tenant_id", scope.tenant().as_str().to_owned()),
            Condition::matches("doc_id", doc_id.to_owned()),
        ]);
        let mut chunk_count = 0u64;
        for collection in collections.collections {
            if self.is_managed_collection(&collection.name) {
                let count = self
                    .client
                    .count(
                        CountPointsBuilder::new(&collection.name)
                            .filter(filter.clone())
                            .exact(true),
                    )
                    .await
                    .map_err(storage_error)?
                    .result
                    .ok_or_else(|| Error::Storage("Qdrant returned no point count".into()))?
                    .count;
                chunk_count = chunk_count.saturating_add(count);
                self.client
                    .delete_points(
                        DeletePointsBuilder::new(&collection.name)
                            .points(filter.clone())
                            .wait(true),
                    )
                    .await
                    .map_err(storage_error)?;
            }
        }
        tracing::info!(
            tenant_id = scope.tenant().as_str(),
            doc_id,
            chunk_count,
            duration_ms = started.elapsed().as_secs_f64() * 1000.0,
            "rag document deleted"
        );
        Ok(())
    }

    /// List this tenant's documents across the embedding collections in this
    /// store's namespace. Returns metadata only: the scroll requests just the
    /// `doc_id`, `kind` and `embedding_model_id` payload fields (never `text`)
    /// and every request carries the tenant filter.
    pub async fn list_documents(&self, scope: &TenantScope) -> Result<DocumentList> {
        let started = Instant::now();
        let collections = self
            .client
            .list_collections()
            .await
            .map_err(storage_error)?;
        let mut aggregator = DocumentAggregator::new(MAX_LISTED_DOCUMENTS);
        let mut scanned = 0usize;
        'collections: for collection in collections.collections {
            if !self.is_managed_collection(&collection.name) {
                continue;
            }
            let mut offset: Option<PointId> = None;
            loop {
                if scanned >= MAX_LISTED_CHUNKS {
                    aggregator.truncated = true;
                    break 'collections;
                }
                let mut request = ScrollPointsBuilder::new(&collection.name)
                    .filter(tenant_filter(scope))
                    .limit(LIST_PAGE_SIZE)
                    .with_payload(PayloadIncludeSelector {
                        fields: vec!["doc_id".into(), "kind".into(), "embedding_model_id".into()],
                    })
                    .with_vectors(false);
                if let Some(next) = offset.take() {
                    request = request.offset(next);
                }
                let page = self.client.scroll(request).await.map_err(storage_error)?;
                for point in &page.result {
                    scanned += 1;
                    aggregator.add(
                        string_field(&point.payload, "doc_id")?,
                        KnowledgeKind::parse(&string_field(&point.payload, "kind")?)?,
                        string_field(&point.payload, "embedding_model_id")?,
                    );
                }
                match page.next_page_offset {
                    Some(next) => offset = Some(next),
                    None => break,
                }
            }
        }
        let list = aggregator.finish();
        tracing::info!(
            tenant_id = scope.tenant().as_str(),
            document_count = list.documents.len(),
            chunks_scanned = scanned,
            truncated = list.truncated,
            duration_ms = started.elapsed().as_secs_f64() * 1000.0,
            "rag documents listed"
        );
        Ok(list)
    }

    async fn delete_stale_chunks(
        &self,
        scope: &TenantScope,
        doc_id: &str,
        collection: &str,
        new_count: usize,
    ) -> Result<()> {
        let filter = Filter::must([
            Condition::matches("tenant_id", scope.tenant().as_str().to_owned()),
            Condition::matches("doc_id", doc_id.to_owned()),
            Condition::range(
                "chunk_index",
                Range {
                    gte: Some(new_count as f64),
                    ..Default::default()
                },
            ),
        ]);
        self.client
            .delete_points(
                DeletePointsBuilder::new(collection)
                    .points(filter)
                    .wait(true),
            )
            .await
            .map_err(storage_error)?;
        Ok(())
    }

    fn is_managed_collection(&self, name: &str) -> bool {
        let Some(rest) = name.strip_prefix(&self.config.collection_prefix) else {
            return false;
        };
        let Some((head, hash)) = rest.rsplit_once('_') else {
            return false;
        };
        let Some((slug, dimensions)) = head.rsplit_once("_d") else {
            return false;
        };
        !slug.is_empty()
            && slug
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            && dimensions.parse::<usize>().is_ok_and(|n| n > 0)
            && hash.len() == 12
            && hash.chars().all(|c| c.is_ascii_hexdigit())
    }

    fn check_input(&self, text: &str) -> Result<()> {
        if text.len() > self.config.max_input_bytes {
            return Err(Error::Storage("input exceeds max_input_bytes".into()));
        }
        Ok(())
    }

    fn dimensions(&self, embedder: &dyn EmbeddingProvider) -> Result<usize> {
        let dimensions = embedder.dimensions();
        if dimensions == 0 || embedder.id().is_empty() {
            return Err(Error::Embedding(
                "embedding id and dimensions must be non-empty".into(),
            ));
        }
        Ok(dimensions)
    }

    async fn embed_chunks(
        &self,
        scope: &TenantScope,
        doc_id: &str,
        kind: KnowledgeKind,
        chunks: &[&str],
        embedder: &dyn EmbeddingProvider,
    ) -> Result<Vec<PointStruct>> {
        let mut points = Vec::with_capacity(chunks.len());
        for (batch_index, batch) in chunks.chunks(self.config.embedding_batch_size).enumerate() {
            let texts: Vec<String> = batch.iter().map(|text| (*text).to_owned()).collect();
            let vectors = embedder.embed(&texts).await?;
            let vectors = self.validate_vectors(vectors, batch.len(), embedder.dimensions())?;
            for (index, (text, vector)) in batch.iter().zip(vectors).enumerate() {
                let chunk_index = batch_index * self.config.embedding_batch_size + index;
                let mut payload = Payload::new();
                payload.insert("tenant_id", scope.tenant().as_str());
                payload.insert("doc_id", doc_id);
                payload.insert(
                    "chunk_index",
                    i64::try_from(chunk_index)
                        .map_err(|_| Error::Storage("too many chunks".into()))?,
                );
                payload.insert("text", *text);
                payload.insert("embedding_model_id", embedder.id());
                payload.insert("kind", kind.as_str());
                points.push(PointStruct::new(
                    identity::point_id(scope.tenant().as_str(), doc_id, chunk_index),
                    vector,
                    payload,
                ));
            }
        }
        Ok(points)
    }

    fn validate_vectors(
        &self,
        vectors: Vec<Vec<f32>>,
        expected: usize,
        dimensions: usize,
    ) -> Result<Vec<Vec<f32>>> {
        if vectors.len() != expected
            || vectors
                .iter()
                .any(|v| v.len() != dimensions || v.iter().any(|x| !x.is_finite()))
        {
            return Err(Error::Embedding(
                "embedding provider returned invalid vectors".into(),
            ));
        }
        Ok(vectors)
    }

    async fn ensure_collection(&self, name: &str, dimensions: usize) -> Result<()> {
        if !self
            .client
            .collection_exists(name)
            .await
            .map_err(storage_error)?
        {
            self.client
                .create_collection(CreateCollectionBuilder::new(name).vectors_config(
                    VectorParamsBuilder::new(dimensions as u64, Distance::Cosine),
                ))
                .await
                .map_err(storage_error)?;
        }
        self.check_collection(name, dimensions).await?;
        Ok(())
    }

    async fn check_collection(&self, name: &str, dimensions: usize) -> Result<()> {
        let info = self
            .client
            .collection_info(name)
            .await
            .map_err(storage_error)?
            .result
            .ok_or_else(|| Error::Storage("Qdrant returned no collection info".into()))?;
        let vector_config = info
            .config
            .and_then(|config| config.params)
            .and_then(|params| params.vectors_config)
            .and_then(|config| config.config);
        match vector_config {
            Some(vectors_config::Config::Params(params))
                if params.size == dimensions as u64
                    && params.distance == Distance::Cosine as i32 => {}
            _ => {
                return Err(Error::Storage(format!(
                    "collection {name} has a different vector size or distance"
                )))
            }
        }
        match info.payload_schema.get("tenant_id") {
            Some(schema) if schema.data_type == PayloadSchemaType::Keyword as i32 => Ok(()),
            Some(_) => Err(Error::Storage(
                "tenant_id has a non-keyword payload index".into(),
            )),
            None => {
                self.client
                    .create_field_index(
                        CreateFieldIndexCollectionBuilder::new(
                            name,
                            "tenant_id",
                            FieldType::Keyword,
                        )
                        .wait(true),
                    )
                    .await
                    .map_err(storage_error)?;
                Ok(())
            }
        }
    }
}

fn tenant_filter(scope: &TenantScope) -> Filter {
    Filter::must([Condition::matches(
        "tenant_id",
        scope.tenant().as_str().to_owned(),
    )])
}

impl TryFrom<ScoredPoint> for Hit {
    type Error = Error;

    fn try_from(point: ScoredPoint) -> Result<Self> {
        let payload = &point.payload;
        let doc_id = string_field(payload, "doc_id")?;
        let text = string_field(payload, "text")?;
        let embedding_model_id = string_field(payload, "embedding_model_id")?;
        let kind = KnowledgeKind::parse(&string_field(payload, "kind")?)?;
        let chunk_index = payload
            .get("chunk_index")
            .and_then(|value| value.kind.as_ref())
            .and_then(|kind| match kind {
                value::Kind::IntegerValue(value) => usize::try_from(*value).ok(),
                _ => None,
            })
            .ok_or_else(|| Error::Storage("invalid chunk_index in Qdrant payload".into()))?;
        Ok(Self {
            doc_id,
            chunk_index,
            text,
            embedding_model_id,
            kind,
            score: point.score,
        })
    }
}

fn string_field(
    payload: &std::collections::HashMap<String, qdrant_client::qdrant::Value>,
    field: &str,
) -> Result<String> {
    match payload.get(field).and_then(|value| value.kind.as_ref()) {
        Some(value::Kind::StringValue(value)) => Ok(value.clone()),
        _ => Err(Error::Storage(format!(
            "missing or invalid {field} in Qdrant payload"
        ))),
    }
}

fn storage_error(error: impl std::fmt::Display) -> Error {
    Error::Storage(error.to_string())
}

#[cfg(test)]
mod list_tests {
    use super::*;

    #[test]
    fn aggregates_chunks_per_document_sorted() {
        let mut aggregator = DocumentAggregator::new(10);
        for (doc, model) in [("b", "m1"), ("a", "m1"), ("b", "m1"), ("b", "m2")] {
            aggregator.add(doc.into(), KnowledgeKind::Product, model.into());
        }
        let list = aggregator.finish();
        assert!(!list.truncated);
        let ids: Vec<&str> = list.documents.iter().map(|d| d.doc_id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
        assert_eq!(list.documents[1].chunks, 3);
        assert_eq!(list.documents[1].embedding_model_ids, ["m1", "m2"]);
    }

    #[test]
    fn caps_documents_and_flags_truncation() {
        let mut aggregator = DocumentAggregator::new(2);
        for doc in ["a", "b", "c", "a"] {
            aggregator.add(doc.into(), KnowledgeKind::Other, "m".into());
        }
        let list = aggregator.finish();
        assert!(list.truncated);
        assert_eq!(list.documents.len(), 2);
        // Chunks of documents already admitted are still counted.
        assert_eq!(list.documents[0].chunks, 2);
    }
}
