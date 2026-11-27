use agentic_ad_core::{Error, Result};

/// Split text into chunks of Unicode scalar values, with a character overlap.
pub(crate) fn chunk_text(text: &str, size: usize, overlap: usize) -> Result<Vec<&str>> {
    if size == 0 || overlap >= size {
        return Err(Error::Storage(
            "chunk size must be positive and overlap must be smaller".into(),
        ));
    }
    if text.is_empty() {
        return Ok(Vec::new());
    }

    let mut boundaries: Vec<usize> = text.char_indices().map(|(index, _)| index).collect();
    boundaries.push(text.len());
    let count = boundaries.len() - 1;
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < count {
        let end = start.saturating_add(size).min(count);
        chunks.push(&text[boundaries[start]..boundaries[end]]);
        if end == count {
            break;
        }
        start = end - overlap;
    }
    Ok(chunks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_with_overlap() {
        assert_eq!(
            chunk_text("abcdefghi", 4, 2).unwrap(),
            ["abcd", "cdef", "efgh", "ghi"]
        );
    }

    #[test]
    fn preserves_turkish_characters() {
        assert_eq!(chunk_text("şğıİabc", 3, 1).unwrap(), ["şğı", "ıİa", "abc"]);
    }

    #[test]
    fn empty_and_invalid_config() {
        assert!(chunk_text("", 4, 1).unwrap().is_empty());
        assert!(chunk_text("abc", 0, 0).is_err());
        assert!(chunk_text("abc", 3, 3).is_err());
    }
}
