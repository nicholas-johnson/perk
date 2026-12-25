# perk-markdown

GitHub-flavoured Markdown to HTML for [Perk](https://perk-rs.com) pages.
Every heading gets an `id` from its text, and `document` returns the `h2`
and `h3` headings with those ids.

Most apps reach this through the `markdown` feature of
[`perk`](https://crates.io/crates/perk) (`perk::markdown::render`) or through
[`perk-compiler`](https://crates.io/crates/perk-compiler), which renders a
`.md` route into the layout. Depend on this crate directly when you want the
same renderer without the rest of Perk.

```toml
perk-markdown = "0.19"
```

Raw HTML in the Markdown is passed through. Render only text you trust.

- Source: <https://github.com/nicholas-johnson/perk>

Licensed under either of MIT or Apache-2.0, at your option.
