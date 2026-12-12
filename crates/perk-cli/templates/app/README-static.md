# {{name}}

A static [Perk](https://perk-rs.com) site. Every page is prerendered.

```bash
perk dev      # preview on http://127.0.0.1:3000
perk check    # compile every page and report errors
perk build    # write dist/
```

```text
perk.toml                     output = "static"; set base for a subdirectory
build.rs                      compiles src/routes into Rust
src/lib.rs                    AppState and the app
src/main.rs                   `serve [addr]` and `build [dir]`
src/sources.rs                data-source resolvers, run when the site is built
src/routes/*.perk             one page per file; layout.perk wraps the folder
src/lib/*.perk                components, imported from "$lib/Name.perk"
public/                       copied into dist/ (the favicon lives here)
.github/workflows/pages.yml   publishes dist/ to GitHub Pages
tests/pages.rs                requests against the real router
```

`perk build` writes root paths (`/about`, `/_perk/assets/…`). That is what
`perk dev` serves. For a folder uploaded to a host:

- `[build] base = "/my-repo"` prefixes those URLs, for a GitHub project site.
- `[build] base = ""` writes relative URLs, so one `dist/` works at `/` and
  under a repository name.

Add pages with `perk add page blog/[slug]` and `perk add component Button`.
