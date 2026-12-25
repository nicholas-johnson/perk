---
title: Contributing
description: How the repository is laid out, how to run the tests, how the website is built, and how code samples in the docs are verified.
section: Project
order: 704
---

Perk is small on purpose, and the whole codebase is readable in an afternoon. This page explains where things live, how to check your change, and how the documentation stays honest.

## Good first issues

Check the [open good first issues on GitHub](https://github.com/nicholas-johnson/perk/labels/good%20first%20issue) and leave a comment before starting. Here are three small contributions that fit in one pull request each.

- **Add a character counter.** Extend the greeting in `examples/hello/src/routes/index.perk` to show the length of the name. Test both empty and populated inputs.
- **Document a reading preference.** Add a short example to `site/src/routes/docs/state-and-events.md` showing a button that toggles a larger font with a class directive. Run `cargo test -p site` to check the snippet.
- **Test the social card.** Extend `site/tests/site.rs` to compare the PNG dimensions in `site/public/social.png` with the width and height in the Open Graph tags. Read the PNG header directly to avoid adding a dependency.

## Repository layout

```text
perk/
├── Cargo.toml                     workspace: edition 2024, version 0.19.0
├── README.md
├── crates/
│   ├── perk-compiler/          build-time compiler
│   │   └── src/
│   │       ├── lib.rs             entry points, route mapping, asset hashing, manifest output
│   │       ├── parse.rs           .perk parser: scripts, style, title, template tree
│   │       ├── expr.rs            template expression parser and its diagnostics
│   │       ├── script.rs          page script: $sources imports, component imports, $state declarations
│   │       ├── javascript.rs      Oxc parsing and lexical references
│   │       ├── browser.rs         browser module selection and byte counts
│   │       ├── component.rs       load and inline imported .perk components
│   │       ├── route.rs           layouts, path patterns, and component composition
│   │       ├── codegen.rs         Rust and JavaScript generation, blocks, handoff payload
│   │       ├── runtime.js         the shared browser runtime
│   │       └── tests.rs           compiler tests
│   └── perk/                   runtime linked into your app
│       └── src/
│           ├── app.rs             App, router, actions, endpoints, document shell
│           ├── context.rs         RequestContext, users, CSRF, login/logout
│           ├── session.rs         session store (memory or a file), tokens
│           ├── error.rs           Error and its HTTP mapping
│           └── js.rs              JavaScript value semantics for the Rust renderer
├── examples/
│   └── account-demo/              reference app and acceptance tests
└── site/                          this website
    ├── src/routes/docs/           documentation pages (Markdown, plus layout.perk)
    ├── src/routes/tutorials/      tutorials (Markdown, plus layout.perk)
    ├── src/                       the Perk app that serves the site
    └── static/                    CSS, JS and images for the site
```

### How the pieces relate

- `perk-compiler` runs in every user's build script and does not link the server runtime. It depends on `perk-markdown` to render `.md` routes. Keep new dependencies out of it unless a route feature needs them.
- `perk` is what generated code links against. Anything the generated Rust calls must be public here. Items used only by generated code live under `perk::__private`.
- `runtime.js` is embedded into the compiler with `include_str!` and shipped to browsers. Its size matters; it is counted in every interactive page's JavaScript bytes.
- `examples/account-demo` is both documentation and the integration test bed. Its acceptance tests check the four properties from the [design proposal](/docs/design/).
- `site` depends on `perk-compiler` so it can compile every `perk` code sample in the docs.

## Building and testing

You need a Rust toolchain with edition 2024 support (1.85 or newer).

```bash
cargo test
```

This runs everything in the workspace:

| Tests | Where | What they check |
| --- | --- | --- |
| Compiler unit tests | `crates/perk-compiler/src/tests.rs`, plus `#[cfg(test)]` modules in `expr.rs` and `script.rs` | The proposal's account page compiles; static pages ship no JavaScript; key diagnostics fire with the right position and help text; the state rewrite |
| Runtime unit tests | `crates/perk/src/js.rs`, `crates/perk/src/session.rs` | Number formatting, truthiness and comparison match JavaScript; the payload cannot close its `<script>`; a session file survives a new store |
| Acceptance tests | `examples/account-demo/tests/acceptance.rs` | The real router, in process: prerendering, one upstream read per page, minimal payload, per-user isolation, 401/403 handling, CSRF and origin checks, escaping, a signed-in session that survives a new process |

Run one crate's tests with `-p`:

```bash
cargo test -p perk-compiler
cargo test -p account-demo
```

The acceptance tests drive the router with `tower::ServiceExt::oneshot`, so they need no network and no browser. Run `perk test -p hello` to exercise handler attachment and block updates in Chromium. See [Testing](/docs/testing/) for setup. If your change affects `runtime.js`, include the browser scenarios you verified in your pull request.

To see your change in a running app:

```bash
cargo run -p account-demo -- serve 127.0.0.1:3000
```

## Guidelines for changes

Keep framework APIs reusable across applications. Describe the capability in terms another app can use and test it with synthetic fixtures. Keep product names, private service contracts, business rules and migration plans in the application repository. For example, Perk can provide typed messages for an embedded view while each application defines the messages it accepts.

- **Keep both renderers in agreement.** Any change to template semantics must change the Rust walk and the JavaScript walk in `codegen.rs` together, and anything the Rust side evaluates must go through `perk::js` so it matches the browser. Add a test showing both produce the same text.
- **Prefer a diagnostic to a surprise.** If a construct cannot be supported correctly yet, reject it at compile time with a message and a `help` line that tells the author what to do instead. The existing diagnostics in `expr.rs` and `codegen.rs` show the style: say what is wrong, then why, then the fix.
- **Do not grow the payload or the endpoint surface by accident.** The acceptance tests assert exactly what reaches the browser. If your change sends more, explain why.
- **Update the docs.** If behaviour changes, update the relevant page under `site/src/routes/docs/`, and the [roadmap](/docs/roadmap/) if a gap closes.

## Building the website

The site is a Perk app. Each doc and tutorial is a Markdown file under `site/src/routes/`, wrapped by the `layout.perk` in that folder. To include the [playground](/playground/), build its WebAssembly compiler before rendering the site.

```bash
rustup target add wasm32-unknown-unknown
sh site/build-playground.sh
cargo run -p site -- build site/dist
```

The build:

1. Reads each Markdown file's front matter (`title`, `description`, `section`, `order`). A missing front matter block or title, or a docs `section` that is not one of the known sections, fails the build.
2. Renders Markdown with heading anchors, callouts (`> [!NOTE]`, `> [!TIP]`, `> [!IMPORTANT]`, `> [!WARNING]`), tables and highlighted code. The site passes its own renderer to `Build::render_markdown`; the default renderer does not compile samples.
3. **Compiles every `perk` code sample** with the real compiler.
4. Checks every root-relative link and `#anchor` when the pages are prerendered.
5. Writes HTML, a search index and a sitemap.

Open `site/dist/index.html` in a browser, or serve the directory with any static file server, to review the result.

### Writing a doc page

Create `site/src/routes/docs/<slug>.md`:

```markdown
---
title: Page title
description: One sentence shown under the title and in search.
section: Core concepts
order: 3
---

Introductory paragraph.

## First section
```

Use `##` and `###` headings only; the title comes from front matter. Link to other pages with root-relative URLs such as `/docs/template-syntax/` or `/docs/template-syntax/#each-blocks`. An anchor is the heading text in lowercase, with every run of other characters replaced by `-`.

### How `perk` samples are verified

Every fenced block tagged `perk` is compiled when the site is built, with the same `compile_page` function your build script uses. The page shows the sample with the generated Rust and JavaScript underneath, or a note that the page ships no JavaScript. That is how these docs stay accurate as the compiler changes: a sample that stops compiling breaks the site build.

Flags after the language control this:

| Info string | Behaviour |
| --- | --- |
| `perk title=counter.perk` | Compiled; must succeed. The title labels the sample. |
| `perk title=bad.perk fail` | Compiled; must **fail**. The rendered diagnostic is shown under it. If it compiles, the build fails. |
| `perk partial` | Not compiled. Use for fragments that are not a whole page. |

A sample must be a complete page, but data sources do not need to exist: `import { anything } from "$sources"` compiles, because the samples are only checked by `perk-compiler`, not by `rustc`. That also means a sample can reference view fields that no real resolver has. Keep samples realistic anyway; readers copy them.

`compile_page` checks one file. It does not read `src/lib`, so a sample that imports a component must be marked `partial` (or `fail`, if the point is the diagnostic). Compiling a routes directory is what loads component files.

## Reporting problems

When you report a bug, include the `.perk` file (or the smallest page that reproduces it), the full diagnostic or the wrong output, and what you expected. For a mismatch between the server HTML and what the browser renders after an update, include both; that class of bug is the one Perk most wants to hear about.
