pub const SLOTS: [&str; 6] = [
    "icon-transparent.png",
    "favicon.ico",
    "banner-light.png",
    "banner-dark.png",
    "apple-touch-icon.png",
    "elsewhere-icon.png",
];

pub fn mime(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if data.starts_with(b"\0\0\x01\0") {
        Some("image/x-icon")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_active_content() {
        assert!(mime(b"<svg onload='bad'>").is_none());
        assert!(mime(b"<html>").is_none());
        assert_eq!(mime(b"\x89PNG\r\n\x1a\n"), Some("image/png"));
    }
}
