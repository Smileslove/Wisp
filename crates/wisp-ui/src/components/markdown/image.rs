// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded Base64 data-URI image decoder and cache for Markdown live preview.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::backend::decode_png;

/// Maximum encoded base64 payload accepted for inline Markdown images (8 MiB).
const MAX_DATA_URI_BYTES: usize = 8 * 1024 * 1024;
/// Maximum decoded pixel count (4096 × 4096 = 16M pixels).
const MAX_IMAGE_PIXELS: usize = 4096 * 4096;
/// Maximum number of decoded images retained in the thread-local cache.
const MAX_CACHED_IMAGES: usize = 32;

/// Decoded RGBA bitmap ready for scaled blitting in `Painter`.
#[derive(Debug, Clone)]
pub(super) struct DecodedImage {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rgba: Vec<u8>,
}

/// Cached outcome for a `data:image/...` URI.
#[derive(Debug, Clone)]
pub(super) enum DataUriImage {
    Ready(Arc<DecodedImage>),
    UnsupportedFormat(String),
    Invalid,
}

thread_local! {
    static IMAGE_CACHE: RefCell<HashMap<u64, DataUriImage>> = RefCell::new(HashMap::new());
}

/// Return whether `url` looks like an inline `data:image/...` URI.
pub(super) fn is_data_image_uri(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.len() > 11 && trimmed.as_bytes()[..11].eq_ignore_ascii_case(b"data:image/")
}

/// Decode (or fetch from cache) a `data:image/...;base64,...` URI.
pub(super) fn resolve_data_uri_image(url: &str) -> DataUriImage {
    let trimmed = url.trim();
    let mut hasher = DefaultHasher::new();
    trimmed.hash(&mut hasher);
    let key = hasher.finish();

    if let Some(cached) = IMAGE_CACHE.with(|cache| cache.borrow().get(&key).cloned()) {
        return cached;
    }

    let decoded = decode_data_uri_uncached(trimmed);
    IMAGE_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if map.len() >= MAX_CACHED_IMAGES {
            map.clear();
        }
        map.insert(key, decoded.clone());
    });
    decoded
}

fn decode_data_uri_uncached(uri: &str) -> DataUriImage {
    if uri.len() > MAX_DATA_URI_BYTES || !is_data_image_uri(uri) {
        return DataUriImage::Invalid;
    }
    let Some(comma) = uri.find(',') else {
        return DataUriImage::Invalid;
    };
    let header = &uri[5..comma]; // strip "data:"
    let payload = &uri[comma + 1..];
    let mut parts = header.split(';');
    let mime = parts.next().unwrap_or("").trim();
    let is_base64 = parts.any(|p| p.trim().eq_ignore_ascii_case("base64"));
    if !is_base64 {
        return DataUriImage::UnsupportedFormat(mime.to_owned());
    }
    let subtype = mime
        .split_once('/')
        .map(|(_, sub)| sub.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if subtype != "png" {
        return DataUriImage::UnsupportedFormat(if subtype.is_empty() {
            "image".to_owned()
        } else {
            subtype
        });
    }
    let Some(bytes) = decode_base64(payload) else {
        return DataUriImage::Invalid;
    };
    match decode_png(&bytes, MAX_IMAGE_PIXELS) {
        Ok((width, height, rgba)) if width > 0 && height > 0 => {
            DataUriImage::Ready(Arc::new(DecodedImage {
                width,
                height,
                rgba,
            }))
        }
        _ => DataUriImage::Invalid,
    }
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    let mut saw_pad = false;

    for &b in input.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            saw_pad = true;
            continue;
        }
        if saw_pad {
            return None;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1u32 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Minimal valid 1x1 red PNG image encoded in Base64.
    const TINY_PNG_URI: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    #[test]
    fn decodes_valid_png_data_uri() {
        assert!(is_data_image_uri(TINY_PNG_URI));
        match resolve_data_uri_image(TINY_PNG_URI) {
            DataUriImage::Ready(img) => {
                assert_eq!(img.width, 1);
                assert_eq!(img.height, 1);
                assert_eq!(img.rgba.len(), 4);
                assert_eq!(img.rgba[0], 255);
                assert!(img.rgba[3] > 0);
            }
            other => panic!("expected Ready image, got {other:?}"),
        }
    }

    #[test]
    fn gracefully_reports_unsupported_and_invalid_data_uris() {
        assert!(matches!(
            resolve_data_uri_image("data:image/webp;base64,AAAA"),
            DataUriImage::UnsupportedFormat(ref fmt) if fmt == "webp"
        ));
        assert!(matches!(
            resolve_data_uri_image("data:image/png;base64,not*valid"),
            DataUriImage::Invalid
        ));
    }
}
