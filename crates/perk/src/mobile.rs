//! Private text downloads and application-verified native store requests.
use crate::Error;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, Response, StatusCode, header};
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// The application must verify the evidence with this store.
#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Store {
    Apple,
    Google,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum PurchaseOperation {
    Purchase,
    Restore,
}

/// Untrusted client data. Verify product, application, transaction and owner
/// with the store and record the grant idempotently before returning success.
/// Deliberately has no Debug implementation to avoid logging credentials.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurchaseEvidence {
    pub store: Store,
    pub product: String,
    pub operation: PurchaseOperation,
    /// Signed transaction JWS on Apple or purchase token on Google Play.
    pub evidence: String,
}

impl PurchaseEvidence {
    pub(crate) fn parse(body: serde_json::Value) -> Result<Self, Error> {
        let invalid = || Error::BadRequest("Invalid store request".into());
        let claim: Self = serde_json::from_value(body).map_err(|_| invalid())?;
        if !(1..=255).contains(&claim.product.len())
            || !claim
                .product
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || claim.evidence.trim().is_empty()
            || claim.evidence.len() > 256 * 1024
        {
            return Err(invalid());
        }
        Ok(claim)
    }
}

/// Parse one inclusive byte range. Reject ambiguous ranges and never slice
/// a String at a potentially non-character boundary.
fn byte_range(s: &str, len: usize) -> Option<(usize, usize)> {
    let (start, end) = s.strip_prefix("bytes=")?.split_once('-')?;
    let number = |s: &str| {
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<usize>().ok()
    };
    let last = len.checked_sub(1)?;
    if start.is_empty() {
        let count = number(end)?;
        return (count > 0).then_some((len.saturating_sub(count), last));
    }
    let start = number(start)?;
    let end = if end.is_empty() {
        last
    } else {
        number(end)?.min(last)
    };
    (start <= end).then_some((start, end))
}

pub(crate) fn download_response(
    text: Vec<u8>,
    binary: bool,
    headers: &HeaderMap,
) -> Response<Body> {
    let bytes = Bytes::from(text);
    let len = bytes.len();
    let tag = format!("\"{:x}\"", Sha256::digest(&bytes));
    let res = Response::builder()
        .header(header::CACHE_CONTROL, "private, no-store")
        .header(
            header::CONTENT_TYPE,
            if binary {
                "application/octet-stream"
            } else {
                "text/plain; charset=utf-8"
            },
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::ETAG, &tag)
        .header(header::ACCEPT_RANGES, "bytes");
    if let Some(range) = headers.get(header::RANGE)
        && headers
            .get(header::IF_RANGE)
            .is_none_or(|v| v.as_bytes() == tag.as_bytes())
    {
        let bounds = range.to_str().ok().and_then(|v| byte_range(v, len));
        let Some((first, last)) =
            bounds.filter(|_| headers.get_all(header::RANGE).iter().count() == 1)
        else {
            return res
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{len}"))
                .body(Body::empty())
                .unwrap();
        };
        return res
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {first}-{last}/{len}"))
            .header(header::CONTENT_LENGTH, last - first + 1)
            .body(Body::from(bytes.slice(first..=last)))
            .unwrap();
    }
    res.header(header::CONTENT_LENGTH, len)
        .body(Body::from(bytes))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_byte_ranges_handle_overflow_empty_and_suffix() {
        assert_eq!(byte_range("bytes=0-0", 5), Some((0, 0)));
        assert_eq!(byte_range("bytes=2-99", 5), Some((2, 4)));
        assert_eq!(byte_range("bytes=-2", 5), Some((3, 4)));
        assert_eq!(byte_range("bytes=0-", 0), None);
        for invalid in [
            "bytes=1-0",
            "bytes=5-",
            "bytes=-0",
            "bytes=1-3,4-5",
            "bytes=+1-3",
            "bytes=999999999999999999999999-",
        ] {
            assert_eq!(byte_range(invalid, 5), None);
        }
    }
}
