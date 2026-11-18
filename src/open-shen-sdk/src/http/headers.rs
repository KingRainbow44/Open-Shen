use axum::http::HeaderMap;

const MAX_DEVICE_ID_LEN: usize = 128;

/// The `x-rpc-device_id` header: 1 to 128 bytes of `[A-Za-z0-9_-]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceId(String);

impl DeviceId {
    pub fn parse(raw: &str) -> Option<Self> {
        let allowed = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
        let fits = (1..=MAX_DEVICE_ID_LEN).contains(&raw.len());
        (fits && raw.bytes().all(allowed)).then(|| Self(raw.to_owned()))
    }

    /// `None` when the header is absent, repeated or malformed.
    pub fn from_headers(headers: &HeaderMap) -> Option<Self> {
        let mut values = headers.get_all("x-rpc-device_id").iter();
        let (Some(value), None) = (values.next(), values.next()) else {
            return None;
        };
        Self::parse(value.to_str().ok()?)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    #[test]
    fn a_device_id_is_1_to_128_url_safe_bytes() {
        assert!(DeviceId::parse("a1b2-c3_D4").is_some());
        assert!(DeviceId::parse(&"a".repeat(128)).is_some());
        assert!(DeviceId::parse("").is_none());
        assert!(DeviceId::parse(&"a".repeat(129)).is_none());
        assert!(DeviceId::parse("a b").is_none());
        assert!(DeviceId::parse("a/b").is_none());
    }

    #[test]
    fn the_device_id_is_read_from_its_header() {
        let mut headers = HeaderMap::new();
        assert!(DeviceId::from_headers(&headers).is_none());
        headers.insert("x-rpc-device_id", HeaderValue::from_static("dev-1"));
        assert_eq!(DeviceId::from_headers(&headers).unwrap().as_str(), "dev-1");
        headers.append("x-rpc-device_id", HeaderValue::from_static("dev-2"));
        assert!(DeviceId::from_headers(&headers).is_none());
    }
}
