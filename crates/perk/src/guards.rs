//! Checks attached to compiled page patterns, before any protected loader runs.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteKind {
    Html,
    WebData,
    NativeData,
}

/// The selected page or screen. Data URLs use the underlying page path.
#[derive(Debug)]
pub struct MatchedRoute<'a> {
    pub pattern: &'static str,
    pub path: &'a str,
    pub layouts: &'static [&'static str],
    pub input: &'a RouteInput,
    pub kind: RouteKind,
    pub(super) has_data: bool,
}

impl<'a> MatchedRoute<'a> {
    pub(super) fn html<S>(route: &Route<S>, path: &'a str, input: &'a RouteInput) -> Self {
        Self {
            pattern: route.path,
            path,
            layouts: route.layouts,
            input,
            kind: RouteKind::Html,
            has_data: route.data.is_some(),
        }
    }

    /// The corresponding endpoint, without query parameters.
    pub fn data_path(&self) -> Option<String> {
        self.has_data.then(|| data_path(self.path))
    }

    pub fn param(&self, name: &str) -> &str {
        self.input.param(name)
    }

    /// Return to the page after login. Keep repeated application parameters
    /// and drop Perk's transport options, including __only and __client.
    pub fn redirect_with_next(&self, login: &str) -> Guard {
        let mut next = self.path.to_owned();
        let mut separator = '?';
        for (key, value) in self
            .input
            .query
            .iter()
            .filter(|(k, _)| !k.starts_with("__"))
        {
            next.push(separator);
            separator = '&';
            next.push_str(&crate::site::encode_segment(key));
            next.push('=');
            next.push_str(&crate::site::encode_segment(value));
        }
        let (base, fragment) = login.split_at(login.find('#').unwrap_or(login.len()));
        let sep = if base.contains('?') { '&' } else { '?' };
        Guard::Redirect(format!(
            "{base}{sep}next={}{fragment}",
            crate::site::encode_segment(&next)
        ))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Guard {
    Allow,
    Redirect(String),
    Forbidden,
    NotFound,
}

impl Guard {
    pub fn allow() -> Self {
        Self::Allow
    }
    pub fn redirect(to: impl Into<String>) -> Self {
        Self::Redirect(to.into())
    }
}

impl From<()> for Guard {
    fn from(_: ()) -> Self {
        Self::Allow
    }
}

// Name the future separately for each request lifetime so an ordinary async
// function can borrow both arguments across an await.
#[doc(hidden)]
pub trait Handler<'a, S: 'a, R> {
    fn call(
        &self,
        ctx: &'a RequestContext<S>,
        route: &'a MatchedRoute<'a>,
    ) -> BoxFut<'a, Result<Guard, Error>>;
}

impl<'a, S: 'a, R, F, Fut> Handler<'a, S, R> for F
where
    F: Fn(&'a RequestContext<S>, &'a MatchedRoute<'a>) -> Fut,
    Fut: Future<Output = Result<R, Error>> + Send + 'a,
    R: Into<Guard>,
{
    fn call(
        &self,
        ctx: &'a RequestContext<S>,
        route: &'a MatchedRoute<'a>,
    ) -> BoxFut<'a, Result<Guard, Error>> {
        let future = self(ctx, route);
        Box::pin(async move { future.await.map(Into::into) })
    }
}

type Check<S> = Box<
    dyn for<'a> Fn(&'a RequestContext<S>, &'a MatchedRoute<'a>) -> BoxFut<'a, Result<Guard, Error>>
        + Send
        + Sync,
>;

struct Rule<S> {
    pattern: String,
    prefix: String,
    nested: bool,
    check: Check<S>,
}

impl<S> Rule<S> {
    fn matches(&self, pattern: &str) -> bool {
        pattern == self.prefix
            || self.nested
                && pattern
                    .strip_prefix(&self.prefix)
                    .is_some_and(|tail| tail.starts_with('/'))
    }
}

pub(super) struct Rules<S>(Vec<Rule<S>>);

impl<S> Rules<S> {
    pub(super) fn new() -> Self {
        Self(Vec::new())
    }

    pub(super) fn validate(&self, manifest: &Manifest<S>) -> Result<(), Error> {
        for rule in &self.0 {
            let mut matched = false;
            for route in manifest.routes.iter().filter(|r| rule.matches(r.path)) {
                if route.prerender {
                    return Err(Error::Internal(format!(
                        "guard {} covers prerendered route {}. Disable prerendering for protected pages",
                        rule.pattern, route.path
                    )));
                }
                matched = true;
            }
            if !matched && !manifest.screens.iter().any(|s| rule.matches(s.path)) {
                return Err(Error::Internal(format!(
                    "guard {} matches no page or screen",
                    rule.pattern
                )));
            }
        }
        Ok(())
    }
}

impl<S: Send + Sync + 'static> App<S> {
    /// Check a page pattern or a subtree ending in `/**` before loading data.
    /// Parents run first. Ties run in registration order.
    pub fn guard<F>(self, pattern: &str, f: F) -> Self
    where
        F: for<'a> Handler<'a, S, Guard> + Send + Sync + 'static,
    {
        self.add_rule(pattern, f)
    }

    /// Run pre-load middleware on the same chain as guards. Return `Ok(())`
    /// to continue or an error to stop the request.
    pub fn route_middleware<F>(self, pattern: &str, f: F) -> Self
    where
        F: for<'a> Handler<'a, S, ()> + Send + Sync + 'static,
    {
        self.add_rule(pattern, f)
    }

    fn add_rule<F, R>(mut self, pattern: &str, f: F) -> Self
    where
        F: for<'a> Handler<'a, S, R> + Send + Sync + 'static,
    {
        let pattern = crate::site::normalize(pattern);
        let nested = pattern.ends_with("/**");
        let base = pattern.strip_suffix("/**").unwrap_or(pattern);
        // Match the compiler's pattern, never a second interpretation of the URL.
        let prefix = base
            .split('/')
            .map(|part| {
                if let Some(name) = part.strip_prefix("[...").and_then(|s| s.strip_suffix(']')) {
                    format!("{{*{name}}}")
                } else if let Some(name) = part
                    .strip_prefix("[[")
                    .and_then(|s| s.strip_suffix("]]"))
                    .or_else(|| part.strip_prefix('[').and_then(|s| s.strip_suffix(']')))
                {
                    format!("{{{name}}}")
                } else {
                    part.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("/");
        self.guards.0.push(Rule {
            pattern: pattern.into(),
            prefix,
            nested,
            check: Box::new(move |ctx, route| f.call(ctx, route)),
        });
        self.guards
            .0
            .sort_by_key(|r| (r.prefix.matches('/').count(), !r.nested));
        self
    }
}

impl<S> Shared<S> {
    pub(super) async fn check_guards(
        &self,
        ctx: &RequestContext<S>,
        route: MatchedRoute<'_>,
    ) -> Option<Response<Body>> {
        for rule in self
            .guards
            .0
            .iter()
            .filter(|rule| rule.matches(route.pattern))
        {
            let error = match (rule.check)(ctx, &route).await {
                Ok(Guard::Allow) => continue,
                Ok(Guard::Redirect(to)) => return Some(redirect(&to, ctx.take_set_cookies())),
                Ok(Guard::Forbidden) => Error::Forbidden,
                Ok(Guard::NotFound) => Error::NotFound,
                Err(e) => e,
            };
            // Never enter a nested error boundary that could load the protected layout.
            let mut response = if route.kind != RouteKind::Html {
                json_error(&error)
            } else if error == Error::NotFound {
                self.error(&error, Some(ctx)).await
            } else {
                error_page(&error)
            };
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            for cookie in ctx.take_set_cookies() {
                if let Ok(value) = HeaderValue::from_str(&cookie) {
                    response.headers_mut().append(header::SET_COOKIE, value);
                }
            }
            return Some(response);
        }
        None
    }
}
