//! Dispatch an HTML page and its data endpoint from the same URL pattern.
use super::*;
use crate::site::{match_route, normalize, select};
use axum::http::request::Parts;

pub(super) struct PageRouter<S> {
    pub shared: Arc<Shared<S>>,
    pub fixed: HashMap<&'static str, usize>,
    pub native: Vec<NativeData<S>>,
    pub screens: Vec<Screen>,
    pub pages: Arc<HashMap<String, String>>,
    pub page_data: Arc<HashMap<String, String>>,
}

impl<S: Send + Sync + 'static> PageRouter<S> {
    fn page(&self, path: &str) -> Option<(usize, Vec<(String, String)>)> {
        if let Some(index) = self.fixed.get(path) {
            return Some((*index, vec![]));
        }
        match_route(&self.shared.routes, path)
    }

    async fn data(
        &self,
        path: &str,
        query: Vec<(String, String)>,
        parts: &Parts,
    ) -> Response<Body> {
        let shared = &self.shared;
        let web = self
            .page(path)
            .map(|(i, params)| (&shared.routes[i], params));
        // The web and native clients can have different fallback patterns.
        // Resolve the native screen before checking whether it has a source.
        let native = select(
            self.screens
                .iter()
                .map(|screen| (screen.path, screen.optional, screen)),
            path,
        )
        .map(|(screen, params)| {
            let pattern = screen.path;
            let handler = self
                .native
                .iter()
                .find(|n| n.path == pattern)
                .map(|n| n.data)
                .or_else(|| {
                    shared
                        .routes
                        .iter()
                        .find(|r| r.path == pattern)
                        .and_then(|r| r.native_data)
                });
            (handler, params, screen)
        });
        let mut input = RouteInput {
            params: vec![],
            query,
        };
        let client = match input.client() {
            Ok(c) => c,
            Err(e) => return json_error(&e),
        };
        let (data, prerendered) = web
            .as_ref()
            .map_or((None, false), |(r, _)| (r.data, r.prerender));
        let native_data = native.as_ref().and_then(|n| n.0).or_else(|| {
            // Hand-built manifests can provide data without a screen document.
            if self.screens.is_empty() {
                web.as_ref().and_then(|(r, _)| r.native_data)
            } else {
                None
            }
        });
        if data.is_none() && native_data.is_none() {
            return shared.error(&Error::NotFound, None).await;
        }
        let handler = match client {
            Client::Web => data,
            Client::Native => native_data,
        };
        let Some(handler) = handler else {
            let message = match client {
                Client::Web => "this route has no web view",
                Client::Native => "this route has no native view",
            };
            return json_error(&Error::BadRequest(message.into()));
        };
        if client == Client::Web
            && prerendered
            && input.only().is_none()
            && let Some(json) = self.page_data.get(&data_path(path))
        {
            return static_json(json.clone());
        }
        if parts
            .headers
            .get("sec-fetch-site")
            .is_some_and(|v| v == "cross-site")
        {
            return json_error(&Error::Forbidden);
        }
        let (pattern, layouts, params) = match (client, native, web) {
            (Client::Native, Some((_, params, screen)), _) => (screen.path, screen.layouts, params),
            (_, _, Some((route, params))) => (route.path, route.layouts, params),
            _ => return json_error(&Error::NotFound),
        };
        input.params = params;
        let ctx = shared.context(&parts.headers, shared.extensions.capture(&parts.extensions));
        let kind = if client == Client::Native {
            RouteKind::NativeData
        } else {
            RouteKind::WebData
        };
        let matched = MatchedRoute {
            pattern,
            layouts,
            path,
            input: &input,
            kind,
            has_data: true,
        };
        if let Some(response) = shared.check_guards(&ctx, matched).await {
            return response;
        }
        data_endpoint(&ctx, handler, &input).await
    }

    pub(super) async fn visit(&self, parts: &Parts) -> Response<Body> {
        let shared = &self.shared;
        let uri = &parts.uri;
        let raw = uri.path();
        if raw.starts_with("//") || raw.contains('\\') {
            return shared.error(&Error::NotFound, None).await;
        }
        let path = normalize(raw);
        let query = query_pairs(uri.query().unwrap_or(""));
        if let Some(base) = raw.strip_suffix("/__data.json") {
            return self
                .data(if base.is_empty() { "/" } else { base }, query, parts)
                .await;
        }
        // A data URL with a trailing slash is canonicalised before matching
        // HTML. Otherwise an "always" rest page could swallow the data URL.
        let matched = if path.ends_with("/__data.json") {
            None
        } else {
            self.page(path)
        };
        let policy = matched
            .as_ref()
            .map_or("never", |(i, _)| shared.routes[*i].trailing_slash);
        let slash = path != "/" && (policy == "always" || policy == "ignore" && raw.ends_with('/'));
        if raw.len() != path.len() + usize::from(slash) {
            let mut target = path.to_owned();
            if slash {
                target.push('/');
            }
            if let Some(q) = uri.query() {
                target.push('?');
                target.push_str(q);
            }
            return Response::builder()
                .status(StatusCode::PERMANENT_REDIRECT)
                .header(
                    header::LOCATION,
                    HeaderValue::from_str(&target).unwrap_or(HeaderValue::from_static("/")),
                )
                .body(Body::empty())
                .unwrap();
        }
        let Some((index, params)) = matched else {
            return shared.error(&Error::NotFound, None).await;
        };
        let route = &shared.routes[index];
        if route.prerender
            && let Some(html) = self.pages.get(path)
        {
            return static_html(html.clone());
        }
        let ctx = shared.context(&parts.headers, shared.extensions.capture(&parts.extensions));
        let mut input = RouteInput { params, query };
        if let Some(response) = shared
            .check_guards(&ctx, MatchedRoute::html(route, path, &input))
            .await
        {
            return response;
        }
        match (route.render)(&ctx, &input).await {
            Ok(page) => html_response(page, &ctx),
            Err(Error::Unauthorized) => redirect(
                &format!("{}?next={raw}", shared.login_path),
                ctx.take_set_cookies(),
            ),
            Err(e) => {
                input
                    .params
                    .insert(0, ("message".into(), e.public_message().into()));
                input
                    .params
                    .insert(0, ("status".into(), e.status().to_string()));
                for render in &route.error_pages {
                    match render(&ctx, &input).await {
                        Ok(page) => return html_error(page, &ctx, &e),
                        Err(failure) => eprintln!("perk: nested error.perk failed: {failure}"),
                    }
                }
                shared.error(&e, Some(&ctx)).await
            }
        }
    }
}
