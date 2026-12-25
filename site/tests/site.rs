//! perk-rs.com, served and built through Perk.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn get(router: &axum::Router, path: &str) -> (StatusCode, String, String) {
    let res = router.clone().oneshot(Request::get(path).body(Body::empty()).unwrap()).await.unwrap();
    let status = res.status();
    let location = res.headers().get("location").map(|v| v.to_str().unwrap().to_owned()).unwrap_or_default();
    let body = String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    (status, body, location)
}

#[tokio::test]
async fn the_site_serves_and_builds() {
    let state = site::AppState::load();
    let docs = site::generated::MARKDOWN.iter().filter(|p| p.url.starts_with("/docs/")).count();
    let app = site::app(state);
    assert!(app.routes().iter().all(|r| r.prerender), "perk.toml makes every page static");

    let dir = std::env::temp_dir().join(format!("perk-site-build-{}", std::process::id()));
    let report = app.build(&dir).await.unwrap_or_else(|e| panic!("{e}"));
    assert!(report.broken_links.is_empty(), "{:?}", report.broken_links);
    for f in ["index.html", "docs/index.html", "docs/caching/index.html", "tutorials/counter/index.html", "404.html", "search.json", "sitemap.xml", "robots.txt", "CNAME", ".nojekyll", "site.js", "favicon.svg", "social.png"] {
        assert!(dir.join(f).is_file(), "{f} was not written");
    }
    for f in report.files.iter().filter(|f| f.ends_with(".html")) {
        let html = std::fs::read_to_string(dir.join(f)).unwrap();
        let (head, _) = html.split_once("</head>").unwrap();
        for property in ["title", "description", "type", "site_name", "url", "image", "image:secure_url"] {
            let tag = format!(r#"<meta property="og:{property}" content=""#);
            assert_eq!(head.matches(&tag).count(), 1, "{f} og:{property}");
            let content = head.split_once(&tag).unwrap().1.split('"').next().unwrap();
            assert!(!content.trim().is_empty(), "{f} og:{property}");
            match property {
                "url" => assert_eq!(content, format!("https://perk-rs.com/{}", f.trim_end_matches("index.html")), "{f}"),
                "image" | "image:secure_url" => assert_eq!(content, "https://perk-rs.com/social.png", "{f}"),
                _ => {}
            }
        }
        assert!(head.contains(r#"<meta name="twitter:card" content="summary_large_image">"#), "{f}");
    }
    assert_eq!(report.files.iter().filter(|f| f.starts_with("docs/") && f.ends_with("/index.html")).count(), docs + 1);
    assert!(!report.files.iter().any(|f| f.ends_with("__data.json")), "a static site writes no page data");
    std::fs::remove_dir_all(&dir).ok();

    let router = site::app(site::AppState::load()).into_router().await.unwrap();
    let (status, page, _) = get(&router, "/docs/caching").await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("<title>Caching · Perk</title>"), "{}", &page[..600]);
    assert!(page.contains(r#"<meta property="og:title" content="Caching · Perk">"#));
    assert!(page.contains("<link rel=\"canonical\" href=\"https://perk-rs.com/docs/caching/\">"));
    assert!(page.contains("<body class=\"page-docs\">"));
    assert!(page.contains("<a href=\"/docs/caching/\" aria-current=\"page\">Caching</a>"), "the sidebar marks the page");
    assert!(page.contains("class=\"anchor\""), "the Markdown body is written as HTML");

    let css = page.split("rel=\"stylesheet\" href=\"").nth(1).unwrap().split('"').next().unwrap();
    let (status, body, _) = get(&router, css).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(".topbar"));
    assert_eq!(get(&router, "/site.js").await.0, StatusCode::OK);
    assert!(get(&router, "/search.json").await.1.starts_with("[{\"t\":"));

    let (status, _, location) = get(&router, "/docs/caching/").await;
    assert_eq!((status, location.as_str()), (StatusCode::PERMANENT_REDIRECT, "/docs/caching"));
    let (status, body, _) = get(&router, "/no/such/page").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("Nothing rendered here"));

    let (_, home, _) = get(&router, "/").await;
    let title = "Perk – Rust web framework for Svelte-style components";
    assert!(home.contains(&format!("<title>{title}</title>")));
    assert!(home.contains(&format!(r#"<meta property="og:title" content="{title}">"#)));
    assert!(home.contains(r#"href="/playground/">Try Perk"#));
    assert!(home.contains(r#"href="/docs/quickstart/">Quickstart</a>"#));
    for route in ["/playground", "/docs/quickstart", "/examples", "/docs/comparison"] {
        assert_eq!(get(&router, route).await.0, StatusCode::OK, "{route}");
    }
    let (_, examples, _) = get(&router, "/examples").await;
    let mut rest = examples.as_str();
    for name in [
        "hello",
        "todos",
        "account-demo",
        "lending-library",
        "checklist",
        "tests",
    ] {
        let link = format!("https://github.com/nicholas-johnson/perk/tree/main/examples/{name}\"");
        rest = rest
            .split_once(&link)
            .unwrap_or_else(|| panic!("Missing or misplaced {name}"))
            .1;
        let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples")
            .join(name);
        assert!(
            directory.join("README.md").is_file(),
            "missing guide for {name}"
        );
        if name != "tests" {
            for route in ["index.perk", "index.native.perk"] {
                assert!(
                    directory.join("src/routes").join(route).is_file(),
                    "missing {name}/{route}"
                );
            }
        }
    }
    assert!(home.contains("generated · render()"), "the landing page shows the compiler's output");
    assert!(home.contains("href=\"/benchmark/\">Benchmark</a>"), "the header links the benchmark");
    assert!(page.contains("href=\"/benchmark/\">Benchmark</a>"), "docs pages share that header");

    let (status, bench, _) = get(&router, "/benchmark").await;
    assert_eq!(status, StatusCode::OK);
    let (current, archive) = bench.split_once(r#"id="archive""#).unwrap();
    for figure in ["11,872", "844", "117", "8.6 MiB", "356.8 MiB", "389.9 MiB"] {
        let cell = format!(">{figure}<");
        assert!(current.contains(&cell) && home.contains(&cell), "missing catalog figure {figure}");
    }
    assert!(current.contains("/catalog-2026-12-17.csv"));
    assert!(archive.contains("120,850"), "cached-page throughput");
    assert!(archive.contains("29,945"), "catalog throughput");
    assert!(bench.contains("5.4 MB"), "catalog memory");
    assert!(bench.contains("SvelteKit") && bench.contains("22,060"), "sveltekit cached throughput");
    assert!(bench.contains("Next.js") && bench.contains(">272<"), "next catalog throughput");
    assert!(bench.contains("270.4 MB"), "next resident memory");
    assert!(bench.contains("href=\"/docs/performance/\""));
    assert!(bench.contains("href=\"/benchmark/\" aria-current=\"page\">Benchmark</a>"), "the benchmark page marks its header link");
}
