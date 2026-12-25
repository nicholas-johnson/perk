use crate::AppState;
use serde::Serialize;

#[derive(Serialize)]
pub struct Catalogue {
    pub reader: String,
    pub books: Vec<Entry>,
}

#[derive(Serialize)]
pub struct Entry {
    pub id: &'static str,
    pub title: &'static str,
    pub author: &'static str,
    pub revision: u64,
    pub status: &'static str,
    pub available: bool,
    pub mine: bool,
    pub button: String,
}

pub async fn catalogue(ctx: &perk::RequestContext<AppState>) -> Result<Catalogue, perk::Error> {
    let reader = ctx.user().map(|u| u.id).unwrap_or_default();
    let books = ctx
        .books
        .lock()
        .unwrap()
        .iter()
        .map(|book| {
            let mine = book.borrower.as_ref() == Some(&reader);
            let available = book.borrower.is_none();
            Entry {
                id: book.id,
                title: book.title,
                author: book.author,
                revision: book.revision,
                available,
                mine,
                status: if mine {
                    "On loan to you"
                } else if available {
                    "Available"
                } else {
                    "Already borrowed"
                },
                button: format!("{} {}", if mine { "Return" } else { "Borrow" }, book.title),
            }
        })
        .collect();
    Ok(Catalogue { reader, books })
}
