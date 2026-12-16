//! Classify the URL from an app link, universal link or notification.
//! This is a routing decision only. An authentication callback still needs
//! a live authentication request, matching state and a one-time exchange.
pub fn classify(url: &str, hosts: &[&str], callback: &str) -> &'static str {
    let Some(rest) = url.strip_prefix("https://") else {
        return "reject";
    };
    let Some((host, tail)) = rest.split_once('/') else {
        return "reject";
    };
    let path = tail.split(['?', '#']).next().unwrap_or_default();
    // Match the platform URL parsers before decoded control bytes or
    // separators can change the route selected by a second parser.
    for (i, b) in path.bytes().enumerate() {
        if b == b'%' {
            let Some(byte) = path
                .get(i + 1..i + 3)
                .and_then(|s| u8::from_str_radix(s, 16).ok())
            else {
                return "reject";
            };
            if byte.is_ascii_control() || matches!(byte, b'/' | b'.' | b'\\') {
                return "reject";
            }
        }
    }
    if host.contains(['?', '#'])
        || url.contains('\\')
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
        || path.starts_with('/')
        || path.split('/').any(|s| matches!(s, "." | ".."))
        || path.contains("//")
    {
        return "reject";
    }
    if !url.contains('#') && url.split('?').next() == Some(callback) {
        "callback"
    } else if hosts.contains(&host) {
        "link"
    } else {
        "reject"
    }
}
