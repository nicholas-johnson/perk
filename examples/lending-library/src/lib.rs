//! One process owns the catalogue. Each title has one lendable copy.
use perk::{Error, Form, Redirect, RequestContext};
use std::sync::Mutex;

pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}
pub mod sources;

struct Book {
    id: &'static str,
    title: &'static str,
    author: &'static str,
    borrower: Option<String>,
    revision: u64,
}

pub struct AppState {
    books: Mutex<Vec<Book>>,
}

pub fn app() -> perk::App<AppState> {
    let books = [
        ("tide", "The Tide Atlas", "Fern Hill"),
        ("orchard", "Orchard Songs", "Lee Rowan"),
    ]
    .into_iter()
    .map(|(id, title, author)| Book {
        id,
        title,
        author,
        revision: 0,
        borrower: None,
    })
    .collect();
    perk::App::new(
        generated::manifest(),
        AppState {
            books: Mutex::new(books),
        },
    )
    .action("/join", |ctx, fields| async move {
        let Some(reader @ ("Alice" | "Bob")) = fields.get("reader") else {
            return Err(Error::BadRequest("Choose a demo reader.".into()));
        };
        ctx.login(reader);
        Ok(Redirect::to("/"))
    })
    .action("/leave", |ctx, _| async move {
        ctx.logout();
        Ok(Redirect::to("/"))
    })
    .action("/refresh", |_, _| async move { Ok(Redirect::to("/")) })
    .action("/borrow", |ctx, fields| change(ctx, fields, false))
    .action("/return", |ctx, fields| change(ctx, fields, true))
}

async fn change(
    ctx: RequestContext<AppState>,
    fields: Form,
    returning: bool,
) -> Result<Redirect, Error> {
    let reader = ctx.require_user()?.id;
    let revision: u64 = fields
        .get("revision")
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| Error::BadRequest("Missing book revision.".into()))?;
    // Read and write under one lock. A retry from an earlier loan cannot take
    // a book again after it is returned, even if it is now available.
    let mut books = ctx.books.lock().unwrap();
    let book = books
        .iter_mut()
        .find(|b| Some(b.id) == fields.get("book"))
        .ok_or_else(|| Error::BadRequest("Unknown book.".into()))?;
    if returning && book.borrower.as_ref() != Some(&reader) {
        return Err(Error::Forbidden);
    }
    if book.revision == revision && (returning || book.borrower.is_none()) {
        book.borrower = if returning { None } else { Some(reader) };
        book.revision += 1;
    }
    // The redirect also refreshes a stale client with the current loan status.
    Ok(Redirect::to("/"))
}
