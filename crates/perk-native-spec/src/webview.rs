//! WebView messaging, version 1. The platform checks origin, main frame,
//! active document and lifecycle before accepting an application message.
//! A fresh random instance is assigned on every load. Control messages
//! (ready, back and dismiss) never dispatch to application event handlers.
//! The native runtime reports lifecycle changes via the status handler.
//! A guarded view stays open until the document echoes the active back
//! request ID in dismiss, or the user explicitly confirms discard.
//!
//! Host messages use the same envelope, with the send declaration and a
//! larger byte budget so apps can inject data into a local document.

use serde_json::Value;

pub const VERSION: u64 = 1;
pub const INBOUND_LIMIT: usize = 65536;
pub const OUTBOUND_LIMIT: usize = 4 * 1024 * 1024;

/// Validate one inbound application message against a compiler-checked
/// receive declaration. JSON types are exact, without string coercion.
pub fn accepts(receive: &str, instance: &str, raw: &str) -> bool {
    if raw.len() > INBOUND_LIMIT || instance.is_empty() {
        return false;
    }
    let Ok(Value::Object(message)) = serde_json::from_str(raw) else {
        return false;
    };
    if message.len() != 4
        || message.get("version").and_then(Value::as_u64) != Some(VERSION)
        || message.get("instance").and_then(Value::as_str) != Some(instance)
    {
        return false;
    }
    let Some(name) = message.get("type").and_then(Value::as_str) else {
        return false;
    };
    let Some(value) = message.get("value") else {
        return false;
    };
    !matches!(name, "ready" | "status" | "back" | "dismiss")
        && receive.split(',').any(|entry| {
            let Some((key, kind)) = entry.split_once(':') else {
                return false;
            };
            name == key
                && match kind {
                    "string" => value.is_string(),
                    "number" => value.is_number(),
                    "boolean" => value.is_boolean(),
                    _ => false,
                }
        })
}

#[test]
fn inbound_limit_is_utf8_bytes() {
    let mut message = serde_json::json!({"version":1,"instance":"token","type":"label","value":"é".repeat(20000)}).to_string();
    message.push_str(&" ".repeat(INBOUND_LIMIT - message.len()));
    assert!(accepts("label:string", "token", &message));
    message.push(' ');
    assert!(!accepts("label:string", "token", &message));
}

/// Check a launch grant before exchanging it. The installed source URL and
/// exchange URL are literals. Only the server supplies the grant, which must
/// remain outside browser scripts, URL parameters, logs and persisted state.
/// Each exchange consumes a fresh grant. A failure must never fall through
/// to an unprotected document load.
pub fn accepts_grant(policy: &str, src: &str, exchange: &str, grant: &str) -> bool {
    fn authority(url: &str) -> Option<&str> {
        let rest = url.strip_prefix("https://")?;
        let host = rest.split(['/', '?', '#']).next()?;
        if host.is_empty()
            || host.contains('@')
            || !url.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
        {
            return None;
        }
        Some(host.strip_suffix(":443").unwrap_or(host))
    }
    policy == "trusted"
        && (16..=512).contains(&grant.len())
        && grant
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        && !exchange.contains(['?', '#'])
        && exchange
            .strip_prefix("https://")
            .is_some_and(|s| s.contains('/'))
        && authority(src).is_some_and(|host| Some(host) == authority(exchange))
}
