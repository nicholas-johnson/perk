---
title: Pages and routes
description: How .perk files map to URLs, how the page title and document shell are produced, and how to prerender a page.
section: Core concepts
order: 201
---

Every `.perk` file under `src/routes` is a page, and every page is a route. There is no router configuration: the file's path *is* the URL. This page covers that mapping, the HTML document Perk wraps around your markup, and the `prerender` flag.

A file named `account.native.perk` is not a second web page. It is the phone screen for the same URL. See [Native screens](/docs/native-screens/).

## File paths become URLs

The compiler takes the path relative to `src/routes`, drops the `.perk` extension, and drops a final `index` segment.

| File | URL |
| --- | --- |
| `src/routes/index.perk` | `/` |
| `src/routes/login.perk` | `/login` |
| `src/routes/article.perk` | `/article` |
| `src/routes/account/index.perk` | `/account` |
| `src/routes/blog/first-post.perk` | `/blog/first-post` |
| `src/routes/docs/guides/index.perk` | `/docs/guides` |
| `src/routes/layout.perk` | not a route; wraps every page |
| `src/routes/blog/[slug].perk` | `/blog/{slug}` |
| `src/lib/Header.perk` | not a route; a component imported from `$lib` |

Directories nest as deeply as you like. Files are discovered in sorted order. A `.md` file is a [Markdown page](#markdown-pages). Anything else is ignored, so you can keep notes or fixtures next to pages without affecting the build.

A few details worth knowing:

- **A trailing slash redirects.** Routes are registered without one. `/blog/first-post/` answers `308 Permanent Redirect` to `/blog/first-post`, keeping the query string. A static host serves `blog/first-post/index.html` at the slash form, so links in either form work in both places.
- **`account.perk` and `account/index.perk` both mean `/account`.** Do not create both: axum panics when `into_router()` registers the same path twice. `account.native.perk` is allowed beside either of them: it is the phone screen, not a second HTML route.
- **Keep file names to letters, digits, `-` and `_`, plus `[param]`, `[...rest]` and `[[optional]]` segments.** The compiler turns each page's path into a Rust module name by replacing every other character with `_`. That means `blog/first-post.perk` and `blog/first_post.perk` would produce the same module name and fail to compile, and so would `blog/[slug].perk` and `blog/_slug_.perk`.
- **The URL keeps the file name as written**, hyphens included, so `first-post.perk` serves `/first-post`. A `[slug]` segment serves `{slug}`.

## Layouts

`layout.perk` in a folder is not a route. It wraps every page in that folder. Nested folders nest layouts, outermost first: a root `layout.perk` wraps `blog/layout.perk`, which wraps `blog/index.perk`.

```perk partial title=src/routes/layout.perk
<header><a href="/">Home</a></header>
<slot />

<style>
  header { font-weight: 600; }
</style>
```

`<slot />` (or an empty `<slot></slot>`) is where the page is rendered. A layout needs exactly one, with no name and no fallback content. A `<slot>` in a page is a compile error. A component may have a default `<slot />` and named slots; see [Components](#components).

A layout may use the same template constructs as a page. Its `<style>` becomes [its own stylesheet](/docs/styling/#one-stylesheet-per-layout), shared by every page under it, linked ahead of the page's and [scoped to the layout](/docs/styling/#styles-are-scoped-to-the-file). The page's rules win where both match the same element. A `$state` name declared in a layout cannot be declared again in a nested layout or the page.

A layout's module script can set `export const prerender = true` (or `false`) for every page under it; a page's own setting wins. See [Prerendered pages](#prerendered-pages).

A layout can write a [`<head>` block](#the-document-head) like a page. Where both set the same tag, the page's wins.

## Markdown pages

A `.md` file under `src/routes` is a page. `src/routes/docs/caching.md` is `/docs/caching`, the same way `caching.perk` would be. `guide.md` and `guide.perk` are the same route; keep one. A `[param].md` file is a compile error: a Markdown page is one file, not a pattern.

The file starts with front matter:

```markdown title=src/routes/docs/caching.md
---
title: Caching
description: How responses are cached.
order: 5
---

The first paragraph.

## What is stored
```

`title` is required. Other `key: value` lines are strings. `order` is a number used to sort the files in that directory; a missing `order` sorts as 100. The body is GitHub-flavoured Markdown. It is not a Perk template, so `{…}` in a sample stays text. The rendered HTML is the page, placed in the layout's `<slot />`.

A directory that contains a `.md` file gives every page in that directory two names. They are written when the page is rendered. A handler or a block the browser re-renders cannot read them.

- `page` is the Markdown file. On a `.perk` page in the same directory, such as `index.perk`, every string is empty, so `{#if page.title}` is the article and the `{:else}` is the index.
- `pages` is the Markdown files in that directory, sorted by `order`, then title. A nested directory has its own list.

`page.title` and `page.description` come from front matter. A missing key is `""`. These names are filled in by the compiler: `url` (with a trailing slash, so `/docs/caching/`), `slug`, `source` (`src/routes/docs/caching.md`), `num` (`01`, `02`, …), `prevUrl`, `prevTitle`, `nextUrl`, `nextTitle`. `page.headings` is the `h2` and `h3` headings, each with `level`, `id` and `text`. Each item of `pages` has the same front matter, plus `url`, `slug`, `source`, `num` and `current` (`"page"` for the file being rendered).

```perk partial title=src/routes/docs/layout.perk
{#if page.title}
  <h1>{page.title}</h1>
  <slot />
  {#if page.nextUrl}<a href={page.nextUrl}>{page.nextTitle}</a>{/if}
{:else}
  <slot />
{/if}
```

`Build::render_markdown` replaces the converter. The default is the `markdown` feature's renderer: tables, task lists, strikethrough, footnotes, `[!NOTE]` alerts, and an `id` on every heading. The hook receives the body after front matter and returns the HTML, the headings and optional search text. `perk::markdown::render` is the same converter for a resolver that builds HTML itself and writes it with `{@html}`.

## Components

A page or a layout can import a shared `.perk` file and render it by its import name.

```perk partial title=src/routes/index.perk
<script>
  import Header from "$lib/Header.perk";
  import Card from "$lib/Card.perk";
</script>

<Header label="Notes" />
<Card title="Today">
  <p>Three things to do.</p>
</Card>
```

`$lib` is the `lib` directory next to `src/routes`, so `src/lib` when routes live in `src/routes`. A relative path that ends in `.perk` resolves from the importing file: `./Badge.perk` or `../ui/Card.perk`. That is how one component imports another. Keep component files out of `src/routes`, or the compiler will also publish them as pages.

The import is one line. The name starts with an uppercase letter, and that name is the tag.

```perk partial title=src/lib/Card.perk
<section class="card">
  <h2>{title}</h2>
  <slot />
</section>

<style>
  .card { border: 1px solid #ccc; padding: 0.75rem; }
</style>
```

The compiler inlines the component into the page, the same way it inlines a layout. Both renderers walk one tree. There is no component runtime.

What gets merged into the page, once per component file:

- `$state` declarations. The first use of a component keeps its `$state` names; each further use on the page gets its own copy. A `$state` name cannot also be declared in the page, a layout, or another component file on the same page when the first use keeps the original name.
- `import { … } from "$sources"` lines. A source imported by a component counts as an import from every page and layout that uses the component. Routes can take several `[param]` segments, a rest segment, and optional segments; see [Dynamic segments](#dynamic-segments).
- Any other script, copied into the page module.
- `<style>`, concatenated ahead of the importing file, nested components first, and [scoped to that file](/docs/styling/#styles-are-scoped-to-the-file). Layout composition still puts the outer layout first and the page last. Slot children stay in the parent's scope.

A component can declare props with `let { title, count = 0 } = $props()`. A type annotation such as `let { title, onpick }: Props = $props()` is erased at build time. Use the values in markup and inline handlers. For example, `<RowButton {...row} onpick={() => choose(row.id)} />` supplies the rendered fields of the row and a callback that runs in the browser. The compiler expands field names statically. Explicit props override the field path spread.

A prop can also be inferred from a name the component's template reads. Pass a static string (`title="Today"`) or one expression (`title={data.title}`). A top-level `let title = "Today"` in the component is the default when the tag omits it. A name with no default is required. There are no bare attributes and no mixed strings. An event attribute on the tag is forwarded to the root element unless the component consumes it as a callback. The first use of a component keeps its `$state` names; each further use on the page gets its own copy. When the parent passes a path (`user={data.author}`), the component can read its fields (`{user.name}`). A string, a literal, or an expression such as `user={a && b}` still has no fields. Object literals (`user={{ name: "Ada" }}`) are not props.

`<slot />` receives the children that have no `slot` attribute. `<slot name="title" />` receives the direct children marked `slot="title"`. A component can have one default slot and any number of distinct names. A layout still has exactly one unnamed `<slot />`. Those children stay in the parent's scope, so they can read the page's state and they cannot read the component's props. A component with no slot cannot have children. Whitespace between the tags is not children. `slot` is not a prop.

A component can add to the [document head](#the-document-head), with tags that read its props. `export const prerender` belongs on a page or a layout, not a component. A layout and a page under it can import the same component. Each use still has its own `$state`. Importing the same name twice in one script is an error.

## Dynamic segments

A directory or file named `[param]` is one URL segment. `blog/[slug].perk` and `blog/[slug]/index.perk` are both `/blog/{slug}`; do not create both. The name must be a Rust identifier, and not `self`, `super`, `crate` or `Self`.

```perk partial title=src/routes/blog/[slug].perk
<script>
  import { post } from "$sources";
</script>

<DataSource source={post} load="server" let:data>
  <h1>{data.title}</h1>
</DataSource>
<p>Slug: {slug}</p>
```

`{slug}` is in scope in that page and in a `layout.perk` that sits inside the `[slug]` directory. The generated page module has `struct Params { pub slug: String }`.

The parameter is also an argument to every source the page loads. A resolver that needs it takes an args struct with a field of the same name:

```rust partial
#[derive(Deserialize)]
pub struct PostArgs {
    pub slug: String,
}

pub async fn post(ctx: &RequestContext<AppState>, args: PostArgs) -> Result<PostView, Error>
```

The value comes from the path, percent-decoded, and the query string cannot override it. The same source can also be used from a fixed path if that page supplies `slug` another way, for example `args={{ slug: "intro" }}`. See [Arguments](/docs/data-sources/#arguments).

A client-loaded source on this page is fetched from `/blog/notes/__data.json?__only=post`; the parameter is in the path. When the browser module reads `{slug}`, the handoff payload also carries `params.slug`.

A route may contain several `[param]` segments: `blog/[type]/[slug].perk` is `/blog/{type}/{slug}`. `[...path]` takes the rest of the path and has to be the last segment. `[[slug]]` is optional: the router also serves the path with that segment left out, and the missing name is an empty string. A dynamic page can be prerendered for the values you list; see [Prerendering dynamic routes](/docs/prerendering/#dynamic-routes).

If rendering a dynamic page returns `Error::Unauthorized`, `next` is the path that was requested, with the captured segment percent-encoded (`/blog/a%20b`), not the pattern `/blog/{slug}`.

## What a page renders

A page file has up to four top-level parts: a `<script>`, a `<script context="module">`, a `<style>`, and the template, which is everything else. Order does not matter, but `<script>` and `<style>` must be at the top level, not inside an element, and a page can have at most one script of each kind.

```perk title=about.perk
<title>About us</title>

<nav><a href="/">Home</a> <a href="/about">About</a></nav>
<h1>About us</h1>
<p>We build small, fast pages.</p>

<style>
  nav { display: flex; gap: 1rem; }
</style>
```

The template is the contents of `<body>`. Perk writes the document around it. A [`<head>` block](#the-document-head) adds to the document's head, and `<html />` and `<body />` set their attributes.

### The document shell

Every page, prerendered or not, is wrapped by `perk::document()` into this shape:

```html
<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>About us</title>
…tags from <head> blocks…
<link rel="stylesheet" href="/_perk/assets/about.1a2b3c4d.css">
<link rel="modulepreload" href="/_perk/assets/about.5e6f7a8b.js">
</head>
<body>
…your template…
<script type="application/json" id="perk-payload">…</script>
<script type="module" src="/_perk/assets/about.5e6f7a8b.js"></script>
</body>
</html>
```

The stylesheet link appears only if the page has a non-empty `<style>`. The `modulepreload` hint and module script appear only if the page needs JavaScript. The payload appears only if a browser-rendered part of the page reads server data or contains a post form (see [The handoff payload](/docs/handoff-payload/)).

Stylesheets come in cascade order: `src/app.css` and Tailwind, then one per layout, then the page's own; see [Styling](/docs/styling/).

### The document head

A `<head>` block adds tags to the document's head. It can go in a page, a layout or a component, anywhere in the template, including inside `{#if}`, `{#each}` and a server-loaded `<DataSource>`, so it can read the data in scope:

```perk title=src/routes/blog/[slug].perk
<script>
  import { post } from "$sources";
</script>

<DataSource source={post} load="server" let:data>
  <head>
    <title>{data.title}</title>
    <meta name="description" content={data.summary}>
    <link rel="canonical" href={data.url}>
  </head>
  <h1>{data.title}</h1>
</DataSource>
```

A `<head>` block holds `<title>`, `<meta>`, `<link>`, `<script>`, `<noscript>` and `<base>`. A `<script>` in it is written as it is: it is not the page script, and `{…}` in it is text. Anything else, including text, is a compile error. Head content is written once, by the server, so it cannot read `$state` or sit inside a `load="client"` source.

**One tag per key.** A page, its layouts and its components can all write head tags. Tags with the same key are kept once, from the innermost file: the page beats its layout, which beats the root layout, whatever order they render in. The keys are:

| Tag | Key |
| --- | --- |
| `<title>` | one per page |
| `<meta name="…">`, `<meta property="…">`, `<meta http-equiv="…">` | the attribute's value |
| `<meta charset>` | one per page (Perk always writes `utf-8`) |
| `<link rel="canonical">`, `<link rel="icon">` (without `sizes`), `<link rel="manifest">` | the `rel` |
| `<base>` | one per page |
| any tag with `key="…"` | that value (the `key` attribute is not written) |

Tags without a key, such as `<link rel="preconnect">` or a `<script>`, are all kept. A `<meta name="viewport">` replaces Perk's default.

**Title templates.** A layout's `<title template="%s · My site">My site</title>` wraps the title of every page under it: a page with `<title>About</title>` gets `About · My site`, and a page without a title gets `My site`. When the page title is the template's own text, Perk writes that text once, so a page titled `My site` stays `My site` rather than `My site · My site`. The template is written out and must contain `%s`.

**A bare `<title>`** anywhere in a template is shorthand for `<head><title>…</title></head>`. A `<title>` inside an `<svg>` stays in the drawing. A title holds text and `{…}` only; its text is escaped once when written, so write `<title>Q&A</title>`, not `Q&amp;A`.

**Document attributes.** `<html lang="fr" />` and `<body class="docs" />` set attributes on the document's elements. They take attributes only, follow the same innermost-wins rule per attribute, and `lang` is `en` unless a file sets it.

## Request-rendered pages

By default a page is rendered by Rust **for every request**. Its renderer runs the page's server-loaded sources, then writes the HTML. This is what you want for anything personalised or frequently changing.

Request-rendered responses get:

- `Content-Type: text/html; charset=utf-8`
- `Server-Timing: sources;dur=…, render;dur=…`
- `Cache-Control: private, no-store` and `Vary: Cookie` if rendering read the session in any way (for example a resolver called `ctx.user()`, or the page contains a post form, which needs the session's CSRF token). Otherwise `Cache-Control: no-cache`.
- `Set-Cookie` if rendering created a session.

If a resolver returns `Error::Unauthorized`, the visitor is redirected with `303 See Other` to the login path (by default `/login`) with `?next=` set to the path that was requested. On a dynamic route that is the concrete path, with the segment percent-encoded. See [Errors](/docs/errors/) and [Caching](/docs/caching/).

## Prerendered pages

A page that is the same for every visitor can be rendered once instead. Add a module script, to the page or to a layout that wraps it:

```perk title=article.perk
<script context="module">
  export const prerender = true;
</script>

<title>Why render on the server?</title>

<article>
  <h1>Why render on the server?</h1>
  <p>This page was rendered once and is served as a static file.</p>
</article>
```

A prerendered page is rendered:

- by `App::into_router()`, once at startup, and then served from memory with `Cache-Control: public, max-age=300`; and
- by `App::build(dir)`, which writes it to `<dir>/<path>/index.html` (or `<dir>/index.html` for `/`), along with every asset.

Prerendered pages use a context with no request and no session. A resolver that calls `ctx.require_user()` fails with an internal error that tells you to remove `prerender` or load that source in the browser. Server-loaded sources that do not depend on the visitor work fine.

The compiler reads `export const prerender = true` or `false` from the module script; any other value is a compile error. A page's own setting wins over its layouts', and the nearest layout wins over outer ones. A dynamic page is prerendered for the values you list with [`App::entries`](/docs/prerendering/#dynamic-routes) and those other prerendered pages link to.

> [!WARNING]
> A `<form method="post">` on a prerendered page is a compile error. The CSRF token would be rendered once, from a session no visitor has. Put forms on request-rendered pages.

See [Prerendering](/docs/prerendering/) for building a static site and deploying the output.

## Not found and other errors

Any path that is not a page, an action, an asset, a public file, a file route or a page's `__data.json` gets the 404 page. Write your own as `src/routes/404.perk`: it is wrapped in the root layout, prerendered, served with status 404, and written as `404.html` by `App::build`. Other HTML errors use `src/routes/error.perk`, which can read `status` and `message` and is rendered for that request. Without either file, Perk sends a minimal page. See [Errors](/docs/errors/).

## Summary

- One `.perk` file per route; the path is the URL; `index.perk` means the directory.
- Perk writes the document shell; you write the body.
- A `<title>`, or a `<head>` block, sets the document head; the innermost file wins.
- `export const prerender = true` in `<script context="module">` renders a page, or every page under a layout, once.
- `src/routes/404.perk` is the not-found page. `src/routes/error.perk` is every other HTML error.
