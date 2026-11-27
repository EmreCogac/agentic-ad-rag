// SHA-1 is used only for stable names and RFC 4122 UUID v5 point identifiers.
// These hashes are not authentication or integrity checks.
const POINT_NAMESPACE: [u8; 16] = [
    0x7b, 0x66, 0x55, 0xb4, 0x1e, 0x7c, 0x48, 0x9c, 0x9c, 0x35, 0x9a, 0x1c, 0x6f, 0x02, 0xd4, 0x35,
];

pub(crate) fn collection_name(prefix: &str, embedding_id: &str, dimensions: usize) -> String {
    let slug: String = embedding_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    let digest = sha1(embedding_id.as_bytes());
    let suffix = hex(&digest[..6]);
    format!("{prefix}{slug}_d{dimensions}_{suffix}")
}

pub(crate) fn point_id(tenant_id: &str, doc_id: &str, chunk_index: usize) -> String {
    let mut name = Vec::with_capacity(tenant_id.len() + doc_id.len() + 32);
    name.extend_from_slice(&(tenant_id.len() as u64).to_be_bytes());
    name.extend_from_slice(tenant_id.as_bytes());
    name.extend_from_slice(&(doc_id.len() as u64).to_be_bytes());
    name.extend_from_slice(doc_id.as_bytes());
    name.extend_from_slice(&(chunk_index as u64).to_be_bytes());
    uuid_v5(&POINT_NAMESPACE, &name)
}

fn uuid_v5(namespace: &[u8; 16], name: &[u8]) -> String {
    let mut input = Vec::with_capacity(namespace.len() + name.len());
    input.extend_from_slice(namespace);
    input.extend_from_slice(name);
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&sha1(&input)[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex = hex(&bytes);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(output, "{byte:02x}");
    }
    output
}

fn sha1(input: &[u8]) -> [u8; 20] {
    let mut state = [
        0x6745_2301u32,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut data = input.to_vec();
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bit_len.to_be_bytes());

    for block in data.as_chunks::<64>().0 {
        let mut words = [0u32; 80];
        for (index, word) in words.iter_mut().take(16).enumerate() {
            let start = index * 4;
            *word = u32::from_be_bytes([
                block[start],
                block[start + 1],
                block[start + 2],
                block[start + 3],
            ]);
        }
        for index in 16..80 {
            words[index] =
                (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16])
                    .rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (index, word) in words.iter().enumerate() {
            let (function, constant) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5a82_7999),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(function)
                .wrapping_add(e)
                .wrapping_add(constant)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = next;
        }
        for (value, next) in state.iter_mut().zip([a, b, c, d, e]) {
            *value = value.wrapping_add(next);
        }
    }

    let mut result = [0u8; 20];
    for (chunk, value) in result.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        chunk.copy_from_slice(&value.to_be_bytes());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_v5_matches_rfc_example() {
        let dns = [
            0x6b, 0xa7, 0xb8, 0x10, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4,
            0x30, 0xc8,
        ];
        assert_eq!(
            uuid_v5(&dns, b"www.widgets.com"),
            "21f7f8de-8051-5b89-8680-0195ef798b6a"
        );
    }

    #[test]
    fn names_are_stable_and_distinct() {
        assert_eq!(point_id("a", "doc", 0), point_id("a", "doc", 0));
        assert_ne!(point_id("a", "doc", 0), point_id("b", "doc", 0));
        assert_ne!(point_id("a", "doc", 0), point_id("a", "doc", 1));
        assert_ne!(
            collection_name("rag_", "a:b", 4),
            collection_name("rag_", "a/b", 4)
        );
        assert!(
            collection_name("rag_", "api:openai/model", 4).starts_with("rag_api_openai_model_d4_")
        );
    }
}
