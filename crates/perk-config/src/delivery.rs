use super::{Deserialize, NativeConfig, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeTab {
    pub label: String,
    pub path: String,
}

// A deliberately narrow intersection of platform URL parsers, Android
// intent filters and Apple associated domains. No wildcards or ports.
fn host(name: &str) -> bool {
    name.len() <= 253
        && name.contains('.')
        && name
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_lowercase()))
        && name.split('.').all(|part| {
            (1..=63).contains(&part.len())
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn path(s: &str) -> bool {
    s.starts_with('/')
        && !s.contains("//")
        && !s.split('/').any(|p| matches!(p, "." | ".."))
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/_.-~".contains(&b))
}

impl NativeConfig {
    pub fn callback_parts(&self) -> Option<(&str, &str)> {
        let url = self.auth_callback.as_deref()?.strip_prefix("https://")?;
        let (domain, route) = url.split_at(url.find('/')?);
        (host(domain) && path(route)).then_some((domain, route))
    }
}

pub(super) fn problem(c: &NativeConfig) -> Option<(&'static str, String)> {
    let mut roots = BTreeSet::new();
    if !matches!(c.tabs.len(), 0 | 2..=5)
        || c.tabs.iter().any(|t| {
            t.label.trim().is_empty()
                || t.label.chars().any(char::is_control)
                || !path(&t.path)
                || !roots.insert(&t.path)
        })
    {
        return Some((
            "tabs",
            "use two to five labelled tabs with distinct absolute local paths".into(),
        ));
    }
    let mut hosts = BTreeSet::new();
    if c.link_hosts
        .iter()
        .any(|name| !host(name) || !hosts.insert(name.as_str()))
    {
        return Some((
            "link_hosts",
            "list unique lowercase DNS hosts without schemes, ports or wildcards".into(),
        ));
    }
    if c.auth_start.is_some() || c.auth_callback.is_some() || c.auth_finish.is_some() {
        let Some((domain, _)) = c.callback_parts() else {
            return Some((
                "auth_callback",
                "set auth_callback to a dedicated HTTPS URL including its exact path".into(),
            ));
        };
        if hosts.contains(domain) {
            return Some((
                "auth_callback",
                "the authentication host cannot also serve content links".into(),
            ));
        }
        if c.auth_start.is_none() || c.auth_finish.is_none() || c.auth_start == c.auth_finish {
            return Some((
                "auth_start",
                "set auth_start and auth_finish to distinct paths alongside auth_callback".into(),
            ));
        }
    }
    for (key, value) in [
        ("auth_start", &c.auth_start),
        ("auth_finish", &c.auth_finish),
        ("push_action", &c.push_action),
    ] {
        if value.as_deref().is_some_and(|s| !path(s)) {
            return Some((
                key,
                format!("{key} must be an absolute local path without a query or fragment"),
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn delivery_allowlists() {
        let parse = |s: &str| crate::Config::parse(s, "test");
        let auth = "auth_start='/start'\nauth_finish='/finish'\nauth_callback='https://login.example.com/callback'";
        assert!(parse(&format!("[native]\n{auth}\nlink_hosts=['example.com']\ntabs=[{{label='Home',path='/'}},{{label='More',path='/more'}}]\npush_action='/device'")).is_ok());
        for invalid in [
            "link_hosts=['*.example.com']",
            "link_hosts=['example.com:443']",
            "link_hosts=['example.com','example.com']",
            "tabs=[{label='A',path='/'},{label='B',path='/'}]",
            "push_action='//other.org'",
            "push_action='/../login'",
            "auth_start='/start'",
            "auth_callback='https://login.example.com/auth'",
            &format!("{auth}\nlink_hosts=['login.example.com']"),
            &format!("{auth}\npush_action='/test?arg=foo'"),
            &auth.replace("https://", "http://"),
            &auth.replace("/callback", "/%2f"),
        ] {
            assert!(
                parse(&format!("[native]\n{invalid}")).is_err(),
                "{invalid}"
            );
        }
    }
}
