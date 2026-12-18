use axum::{
    Extension,
    body::Body,
    http::{Request, StatusCode},
};
use perk::{
    App, Data, Error, Guard, Manifest, MatchedRoute, Page, RequestContext, Route, RouteKind, Screen,
};
use std::sync::Mutex;
use std::time::Duration;
use tower::ServiceExt;

#[derive(Clone)]
struct Viewer(&'static str);
type Events = Mutex<Vec<&'static str>>;
type Ctx = RequestContext<Events>;

async fn audit(ctx: &Ctx, route: &MatchedRoute<'_>) -> Result<(), Error> {
    ctx.lock().unwrap().push("audit");
    assert_eq!(route.pattern, "/u/{handle}/dashboard");
    assert_eq!(route.param("handle"), "ada");
    assert_eq!(route.data_path(), Some(perk::data_path(route.path)));
    if route.kind == RouteKind::NativeData {
        assert_eq!(route.layouts, ["layout.native.perk"]);
    } else {
        assert_eq!(route.layouts, ["layout.perk", "u/layout.perk"]);
    }
    Ok(())
}

async fn signed_in(ctx: &Ctx, route: &MatchedRoute<'_>) -> Result<Guard, Error> {
    ctx.lock().unwrap().push("login");
    if ctx.extension::<Viewer>()?.0.is_empty() {
        return Ok(route.redirect_with_next("/login?via=web"));
    }
    Ok(Guard::Allow)
}

async fn owner(ctx: &Ctx, route: &MatchedRoute<'_>) -> Result<Guard, Error> {
    ctx.lock().unwrap().push("owner");
    tokio::task::yield_now().await;
    Ok(match ctx.extension::<Viewer>()?.0 {
        name if name == route.param("handle") => Guard::allow(),
        "blocked" => Guard::NotFound,
        _ => Guard::Forbidden,
    })
}

async fn protected(ctx: &Ctx) -> Result<String, Error> {
    ctx.lock().unwrap().push("load");
    Ok("secret".into())
}

fn app(prerender: bool) -> App<Events> {
    let mut route = Route {
        path: "/u/{handle}/dashboard",
        params: &["handle"],
        optional: &[],
        layouts: &["layout.perk", "u/layout.perk"],
        prerender,
        trailing_slash: "never",
        error_pages: vec![],
        render: |ctx, input| {
            Box::pin(async move {
                Ok(Page {
                    html: perk::resolve(protected, "account", ctx, input.args()).await?,
                    stream: None,
                    sources_time: Duration::ZERO,
                    render_time: Duration::ZERO,
                })
            })
        },
        data: Some(|ctx, input| {
            Box::pin(async move {
                Ok(Data {
                    value: perk::resolve(protected, "account", ctx, input.args())
                        .await?
                        .into(),
                    sources_time: Duration::ZERO,
                })
            })
        }),
        native_data: None,
        js_bytes: 0,
        css_bytes: 0,
    };
    route.native_data = route.data;
    route.error_pages.push(route.render);
    let screen = Screen {
        path: route.path,
        params: route.params,
        optional: &[],
        layouts: &["layout.native.perk"],
        document: "{}",
    };
    App::new(
        Manifest {
            routes: vec![route],
            screens: vec![screen],
            native_data: vec![],
            assets: vec![],
            endpoints: vec![],
            public: vec![],
            not_found: None,
            error_page: None,
            native_not_found: None,
            static_output: false,
        },
        Events::default(),
    )
    .request_extension::<Viewer>()
    // Deliberately register the child before its parents.
    .guard("/u/[handle]/dashboard/**", owner)
    .route_middleware("/u/**", audit)
    .guard("/u/**", signed_in)
}

#[tokio::test]
async fn same_checks_precede_html_and_data_loaders() {
    let app = app(false);
    let events = app.state();
    let router = app.into_router().await.unwrap();
    for suffix in [
        "?",
        "/__data.json?__only=account&",
        "/__data.json?__client=native&",
    ] {
        for (viewer, status) in [
            ("", StatusCode::SEE_OTHER),
            ("eve", StatusCode::FORBIDDEN),
            ("blocked", StatusCode::NOT_FOUND),
            ("ada", StatusCode::OK),
        ] {
            let url = format!("/u/%61da/dashboard{suffix}tab=a%26b&tab=c");
            let req = Request::get(url)
                .extension(Viewer(viewer))
                .body(Body::empty())
                .unwrap();
            let res = router.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status(), status);
            assert!(
                res.headers()["cache-control"]
                    .to_str()
                    .unwrap()
                    .contains("no-store")
            );
            let mut expected = vec!["audit", "login"];
            if viewer.is_empty() {
                assert_eq!(
                    res.headers()["location"],
                    "/login?via=web&next=%2Fu%2F%2561da%2Fdashboard%3Ftab%3Da%2526b%26tab%3Dc"
                );
            } else {
                expected.push("owner");
            }
            if status == StatusCode::OK {
                expected.push("load");
            }
            assert_eq!(std::mem::take(&mut *events.lock().unwrap()), expected);
        }
    }
}

#[tokio::test]
async fn invalid_registration_fails_before_rendering() {
    for (app, reason) in [
        (app(true), "prerendered route"),
        (app(false).guard("/missing/**", owner), "matches no page"),
    ] {
        let events = app.state();
        let err = app.into_router().await.unwrap_err();
        assert!(err.to_string().contains(reason), "{err}");
        assert!(events.lock().unwrap().is_empty());
    }
}

#[tokio::test]
async fn invalid_form_cannot_render_a_protected_referer() {
    let app = app(false)
        .file("/token", "text/plain", |file| async move {
            Ok(file.ctx.csrf_token())
        })
        .action("/submit", |_, _| async {
            Ok(perk::Outcome::Invalid(perk::Invalid::field(
                "title", "missing",
            )))
        });
    let events = app.state();
    let router = app
        .into_router()
        .await
        .unwrap()
        .layer(Extension(Viewer("eve")));
    let token = router
        .clone()
        .oneshot(Request::get("/token").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let cookie = token.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let csrf = axum::body::to_bytes(token.into_body(), 1024).await.unwrap();
    let req = Request::post("/submit")
        .header("host", "example.test")
        .header("referer", "https://example.test/u/ada/dashboard")
        .header("cookie", cookie)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(format!(
            "_csrf={}",
            std::str::from_utf8(&csrf).unwrap()
        )))
        .unwrap();
    assert_eq!(
        router.oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(*events.lock().unwrap(), ["audit", "login", "owner"]);
}

#[tokio::test]
async fn exact_middleware_can_stop_loading_after_parent_guards() {
    async fn paused(ctx: &Ctx, route: &MatchedRoute<'_>) -> Result<(), Error> {
        ctx.lock().unwrap().push("paused");
        assert_eq!(
            route.input.query,
            [("preview".to_owned(), "a b".to_owned())]
        );
        Err(Error::Forbidden)
    }

    let app = app(false).route_middleware("/u/{handle}/dashboard", paused);
    let events = app.state();
    let router = app.into_router().await.unwrap();
    let req = Request::get("/u/ada/dashboard?preview=a+b")
        .extension(Viewer("ada"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        router.oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        *events.lock().unwrap(),
        ["audit", "login", "owner", "paused"]
    );
}
