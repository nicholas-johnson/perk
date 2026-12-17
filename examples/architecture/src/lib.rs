pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

#[derive(Default)]
pub struct AppState(pub std::sync::atomic::AtomicUsize);

pub fn app() -> perk::App<AppState> {
    perk::App::new(generated::manifest(), AppState::default()).secure_cookies(false)
}

pub mod sources {
    #[derive(serde::Deserialize)]
    pub struct Search {
        #[serde(deserialize_with = "perk::structured")]
        filter: Filter,
        per: usize,
    }

    #[derive(serde::Deserialize)]
    struct Filter {
        page: u32,
        tags: Vec<String>,
    }

    #[derive(serde::Serialize)]
    pub struct Results {
        pub summary: String,
    }

    pub async fn results(
        _: &perk::RequestContext<super::AppState>,
        args: Search,
    ) -> Result<Results, perk::Error> {
        Ok(Results {
            summary: format!(
                "Page {} of {} ({})",
                args.filter.page,
                args.per,
                args.filter.tags.join(", ")
            ),
        })
    }
}
