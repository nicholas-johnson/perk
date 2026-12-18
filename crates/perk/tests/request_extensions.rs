use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{Response, StatusCode};
use axum::middleware::{Next, from_fn};
use perk::{App, Data, Error, Manifest, Page, Redirect, RequestContext, Route};
use tower::ServiceExt;

#[derive(Clone, Debug)]
struct Viewer(String);
#[derive(Clone)]
struct Site(String);
#[derive(Clone, Debug)]
struct Unregistered;

async fn middleware(mut req: Request, next: Next) -> Response<Body> {
    let site = Site(req.headers()["host"].to_str().unwrap().to_owned());
    req.extensions_mut().insert(site);
    if let Some(name) = req.headers().get("x-test-viewer") {
        let viewer = Viewer(name.to_str().unwrap().to_owned());
        assert!(req.extensions_mut().insert(viewer).is_none());
    }
    req.extensions_mut().insert(Unregistered);
    next.run(req).await
}

async fn identity(ctx: &RequestContext<()>) -> Result<String, Error> {
    let site = ctx.extension::<Site>()?;
    assert!(!ctx.is_personalised());
    tokio::task::yield_now().await;
    let cloned = ctx.clone();
    let viewer = cloned.extension::<Viewer>()?;
    assert!(ctx.is_personalised());
    assert!(std::ptr::eq(viewer, ctx.extension::<Viewer>()?));
    Ok(format!("{}@{}", viewer.0, site.0))
}

fn app() -> App<()> {
    let route = Route {
        path: "/",
        params: &[],
        optional: &[],
        trailing_slash: "never",
        prerender: false,
        layouts: &[],
        error_pages: vec![],
        render: |ctx, input| {
            Box::pin(async move {
                let html = if input.query.is_empty() {
                    perk::resolve(identity, "viewer", ctx, input.args()).await?
                } else {
                    ctx.extension::<Site>()?.0.clone()
                };
                Ok(Page {
                    html,
                    stream: None,
                    sources_time: Duration::ZERO,
                    render_time: Duration::ZERO,
                })
            })
        },
        data: Some(|ctx, _| {
            Box::pin(async move {
                Ok(Data {
                    value: identity(ctx).await?.into(),
                    sources_time: Duration::ZERO,
                })
            })
        }),
        native_data: None,
        js_bytes: 0,
        css_bytes: 0,
    };
    App::new(
        Manifest {
            routes: vec![route],
            endpoints: vec![],
            assets: vec![],
            public: vec![],
            screens: vec![],
            native_data: vec![],
            not_found: None,
            error_page: None,
            native_not_found: None,
            static_output: false,
        },
        (),
    )
    .request_extension::<Viewer>()
    .public_request_extension::<Site>()
}

async fn body(response: Response<Body>) -> String {
    String::from_utf8(to_bytes(response.into_body(), 4096).await.unwrap().to_vec()).unwrap()
}

#[tokio::test]
async fn concurrent_html_and_data_keep_separate_contexts() {
    let router = app()
        .into_router()
        .await
        .unwrap()
        .layer(from_fn(middleware));
    let visit = |path: &str, viewer: &str, site: &str| {
        router.clone().oneshot(
            Request::get(path)
                .header("host", site)
                .header("x-test-viewer", viewer)
                .body(Body::empty())
                .unwrap(),
        )
    };
    let (html, data) = tokio::join!(
        visit("/", "ann", "one.test"),
        visit("/__data.json", "bob", "two.test")
    );
    let (html, data) = (html.unwrap(), data.unwrap());
    for response in [&html, &data] {
        assert_eq!(response.headers()["cache-control"], "private, no-store");
    }
    assert_eq!(body(html).await, "ann@one.test");
    assert_eq!(body(data).await, r#""bob@two.test""#);

    let public = visit("/?public", "ann", "one.test").await.unwrap();
    assert_eq!(public.headers()["cache-control"], "no-cache");
    assert_eq!(body(public).await, "one.test");
}

#[tokio::test]
async fn post_handlers_keep_extensions_after_reading_the_body() {
    let router = app()
        .public_request_extension::<Viewer>() // Cannot downgrade the private registration.
        .action("/save", |ctx, form| async move {
            assert_eq!(form.get("title"), Some("Book"));
            Ok(Redirect(format!("/{}", identity(&ctx).await?)))
        })
        .command("/check", |ctx, _| async move {
            let missing = ctx.extension::<Viewer>().unwrap_err();
            assert!(missing.to_string().contains("middleware did not supply"));
            assert!(missing.to_string().contains("Viewer"));
            assert!(ctx.is_personalised());
            assert!(
                ctx.extension::<Unregistered>()
                    .unwrap_err()
                    .to_string()
                    .contains("not registered")
            );
            Err(missing)
        })
        .into_router()
        .await
        .unwrap()
        .layer(from_fn(middleware));
    let action = Request::post("/save")
        .header("host", "one.test")
        .header("perk-client", "native")
        .header("x-test-viewer", "ann")
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from("title=Book"))
        .unwrap();
    let result = router.clone().oneshot(action).await.unwrap();
    assert_eq!(result.status(), StatusCode::OK);
    assert!(body(result).await.contains("/ann@one.test"));

    let command = Request::post("/check")
        .header("host", "two.test")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let result = router.oneshot(command).await.unwrap();
    assert_eq!(result.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!body(result).await.contains("Viewer"));
}

#[tokio::test]
async fn prerender_has_no_middleware_values() {
    let app = app().prerendered_file("/viewer.txt", "text/plain", |file| async move {
        Ok(file.ctx.extension::<Viewer>()?.0.clone())
    });
    let Err(error) = app.prerender().await else {
        panic!("a request-dependent file was prerendered");
    };
    assert!(
        error
            .to_string()
            .contains("unavailable during prerendering"),
        "{error}"
    );
}
