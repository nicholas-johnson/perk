//! A small book catalogue with ordinary links and opt-in navigation.
pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

#[derive(Default)]
pub struct AppState;

pub mod sources {
    #[derive(serde::Deserialize)]
    pub struct NoteArgs {
        #[serde(default)]
        initial: String,
    }

    #[derive(serde::Serialize)]
    pub struct Note {
        pub text: String,
        pub internal: String,
    }

    pub async fn note(
        _: &perk::RequestContext<super::AppState>,
        args: NoteArgs,
    ) -> Result<Note, perk::Error> {
        Ok(Note {
            text: args.initial,
            internal: "private metadata".into(),
        })
    }

    #[derive(serde::Serialize)]
    pub struct Book {
        pub title: String,
    }

    // Exercise the library's nested error page without an external dependency.
    pub async fn unavailable(
        _: &perk::RequestContext<super::AppState>,
    ) -> Result<Book, perk::Error> {
        Err(perk::Error::Upstream("private catalogue details".into()))
    }
}

pub fn app() -> perk::App<AppState> {
    perk::App::new(generated::manifest(), AppState)
}
