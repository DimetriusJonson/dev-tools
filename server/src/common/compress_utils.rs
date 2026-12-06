use std::io::Write;

use flate2::{
    Compression,
    write::{GzDecoder, GzEncoder},
};

pub fn compress_bytes(data: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    let compressed_bytes = encoder.finish()?;
    Ok(compressed_bytes)
}

pub fn decompress_bytes(data: Vec<u8>) -> std::io::Result<Vec<u8>> {
    let mut writer = Vec::new();
    let mut decoder = GzDecoder::new(writer);
    decoder.write_all(&data)?;
    writer = decoder.finish()?;

    Ok(writer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_restores_original_bytes() {
        let original: Vec<u8> = (0..=255u8).cycle().take(10_000).collect();
        let compressed = compress_bytes(&original).unwrap();
        assert_eq!(decompress_bytes(compressed).unwrap(), original);
    }

    #[test]
    fn roundtrip_empty_slice() {
        assert_eq!(decompress_bytes(compress_bytes(&[]).unwrap()).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn decompress_garbage_fails() {
        assert!(decompress_bytes(b"not gzip data".to_vec()).is_err());
    }
}
