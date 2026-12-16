pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

pub struct AppState;

pub fn app() -> perk::App<AppState> {
    perk::App::new(generated::manifest(), AppState)
}

pub mod sources {
    use serde::{Deserialize, Serialize};

    #[derive(Deserialize)]
    pub struct ChapterArgs {
        slug: String,
    }

    #[derive(Serialize)]
    pub struct Chapter {
        pub title: String,
        pub preview: bool,
        pub paragraphs: Vec<Paragraph>,
    }

    #[derive(Serialize)]
    pub struct Paragraph {
        pub id: String,
        pub text: String,
    }

    pub async fn chapter(
        _: &perk::RequestContext<super::AppState>,
        args: ChapterArgs,
    ) -> Result<Chapter, perk::Error> {
        // The preview is a separate record. No private body is loaded.
        let (title, count) = match args.slug.as_str() {
            "coast" => ("The salt path", 36),
            "journey" => ("A thousand islands", 2000),
            "fragment" => ("Loose leaves", 12),
            "preview" => ("Beyond the headland", 1),
            "missing" => return Err(perk::Error::Upstream("fixture unavailable".into())),
            _ => return Err(perk::Error::NotFound),
        };
        let paragraphs = (1..=count).map(|i| Paragraph {
            id: if args.slug == "fragment" && i % 2 == 0 { String::new() } else { format!("p{i}") },
            text: match i {
                1 => "At dawn the tide left a line of silver across the sand.".into(),
                2 => "The map said <shore> & the compass disagreed.".into(),
                3 => "عند الغروب عدنا إلى البحر.".into(),
                _ => format!("Day {i}. From the ridge we counted {} small boats. By the time we reached the harbour the fog had taken them all.", i % 17 + 1),
            },
        }).collect();
        Ok(Chapter { title: title.into(), preview: args.slug == "preview", paragraphs })
    }
}
