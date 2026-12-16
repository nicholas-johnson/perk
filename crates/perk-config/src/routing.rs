//! URL matching shared by the compiler, server and native reference evaluator.
use std::cmp::Reverse;

/// A larger score wins. On equal scores callers choose the smaller pattern.
pub type Score = (Vec<u8>, Reverse<usize>);
pub type PathMatch = (Score, Vec<(String, String)>);

/// Match a single decoded path segment without coercing its value.
pub fn matches(matcher: &str, value: &str) -> bool {
    match matcher {
        "int" => !value.is_empty() && value.bytes().all(|c| c.is_ascii_digit()),
        "alpha" => !value.is_empty() && value.bytes().all(|c| c.is_ascii_alphabetic()),
        "uuid" => {
            value.len() == 36
                && value.bytes().enumerate().all(|(i, c)| {
                    if matches!(i, 8 | 13 | 18 | 23) {
                        c == b'-'
                    } else {
                        c.is_ascii_hexdigit()
                    }
                })
        }
        _ => false,
    }
}

fn segments(pattern: &str) -> impl Iterator<Item = &str> {
    pattern.split('/').filter(|s| !s.is_empty())
}

fn param(segment: &str) -> Option<(&str, Option<&str>)> {
    let key = segment.strip_prefix('{')?.strip_suffix('}')?;
    Some(
        key.split_once('=')
            .map_or((key, None), |(name, kind)| (name, Some(kind))),
    )
}

/// Every pattern obtained by omitting zero or more optional parameters.
/// Mask order matters when adjacent optional parameters are interchangeable.
pub fn expand_optional(pattern: &str, optional: &[&str]) -> Vec<String> {
    if optional.is_empty() {
        return vec![pattern.to_owned()];
    }
    // Mirror the compiler's eight-optional limit for hand-built manifests.
    if optional.len() > 8 {
        return vec![];
    }
    (0..(1usize << optional.len()))
        .map(|mask| {
            let kept = segments(pattern).filter(|seg| {
                let index =
                    param(seg).and_then(|(name, _)| optional.iter().position(|&o| o == name));
                index.is_none_or(|i| mask & (1 << i) != 0)
            });
            format!("/{}", kept.collect::<Vec<_>>().join("/"))
        })
        .collect()
}

/// Compare from the left, then prefer the pattern with fewer omitted segments.
pub fn score(pattern: &str, optional: &[&str], concrete: &str) -> Score {
    let rank: Vec<u8> = segments(concrete)
        .map(|seg| match param(seg) {
            None => 5,
            Some((name, _)) if name.starts_with('*') => 0,
            Some((name, matcher)) => {
                let base = if optional.contains(&name) { 1 } else { 3 };
                base + u8::from(matcher.is_some())
            }
        })
        .collect();
    let omitted = segments(pattern).count().saturating_sub(rank.len());
    (rank, Reverse(omitted))
}

/// Match one pattern against a URL path without query or fragment. Decode
/// after splitting so an escaped slash stays within its original parameter.
/// Missing optional parameters are absent from the returned pairs.
pub fn match_path(pattern: &str, optional: &[&str], path: &str) -> Option<PathMatch> {
    if path.trim_end_matches('/').contains("//") {
        return None;
    }
    let try_pattern = |concrete: &str| {
        let mut values = segments(path);
        let mut params = Vec::new();
        let mut parts = segments(concrete).peekable();
        while let Some(part) = parts.next() {
            let raw = values.next()?;
            if let Some((name, matcher)) = param(part) {
                if let Some(rest) = name.strip_prefix('*') {
                    if parts.peek().is_some() {
                        return None;
                    }
                    let value = std::iter::once(raw)
                        .chain(&mut values)
                        .map(percent_decode)
                        .collect::<Vec<_>>()
                        .join("/");
                    params.push((rest.to_owned(), value));
                } else {
                    let value = percent_decode(raw);
                    if matcher.is_some_and(|m| !matches(m, &value)) {
                        return None;
                    }
                    params.push((name.to_owned(), value));
                }
            } else if raw.contains('%') {
                if percent_decode(raw) != part {
                    return None;
                }
            } else if raw != part {
                return None;
            }
        }
        if values.next().is_some() {
            return None;
        }
        Some((score(pattern, optional, concrete), params))
    };
    if optional.is_empty() {
        return try_pattern(pattern);
    }
    let mut best: Option<PathMatch> = None;
    for concrete in expand_optional(pattern, optional) {
        if let Some(candidate) = try_pattern(&concrete)
            && best.as_ref().is_none_or(|b| candidate.0 > b.0)
        {
            best = Some(candidate);
        }
    }
    best
}

/// Decodes `%XX`. A `%` that does not start two hex digits stays as it is,
/// and bytes that are not UTF-8 become U+FFFD.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let (Some(hi), Some(lo)) = (hex(b[i + 1]), hex(b[i + 2]))
        {
            out.push(hi * 16 + lo);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_segments_match_ascii_constraints() {
        let path = "/p/{id=int}";
        assert_eq!(
            match_path(path, &[], "/p/%30%31/").unwrap().1,
            [("id".into(), "01".into())]
        );
        for invalid in ["/p/-1", "/p/%2F", "/p/１", "/p//1", "/p/"] {
            assert!(match_path(path, &[], invalid).is_none());
        }
        assert!(!matches("alpha", "résumé"));
        assert!(matches("uuid", "123e4567-e89b-12d3-a456-426614174000"));
        assert!(!matches("uuid", "123e4567-e89b-12d3-a456-42661417400G"));
        assert_eq!(percent_decode("%😄"), "%😄");
        assert_eq!(percent_decode("%+f"), "%+f");
    }

    #[test]
    fn specificity_and_optional_omission() {
        let ranked = [
            ("/p/1", false),
            ("/p/{id=int}", false),
            ("/p/{id}", false),
            ("/p/{id=int}", true),
            ("/p/{id}", true),
            ("/p/{*rest}", false),
        ]
        .map(|(pattern, optional)| {
            match_path(pattern, if optional { &["id"] } else { &[] }, "/p/1")
                .unwrap()
                .0
        });
        assert!(ranked.windows(2).all(|pair| pair[0] > pair[1]));
        assert!(
            match_path("/p", &[], "/p").unwrap().0
                > match_path("/p/{id=int}", &["id"], "/p").unwrap().0
        );
        assert!(match_path("/p/{*rest}", &[], "/p").is_none());
        assert_eq!(
            match_path("/{lang=alpha}/p/{id=int}", &["lang"], "/p/1")
                .unwrap()
                .1,
            [("id".into(), "1".into())]
        );
    }
}
