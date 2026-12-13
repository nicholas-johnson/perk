//! The home page. The showcase code, the byte counts and the diagnostic are
//! produced by the real compiler when the site is built.

use perk_compiler::{Options, compile_page, runtime_js};

use crate::esc;
use crate::highlight::{highlight, indent};
use crate::sources::{CardView, FeatureView, LandingView};

/// The account page from the design proposal, verbatim.
const SHOWCASE: &str = r#"<script>
  import { account, activity } from "$sources";
  let editing = $state(false);
  let showActivity = $state(false);
</script>

<DataSource source={account} load="server" let:data>
  <h1>Hello, {data.displayName}</h1>
  <button onclick={() => editing = !editing}>Edit profile</button>

  {#if editing}
    <form method="post" action="/account/profile">
      <label>Display name <input name="name" value={data.displayName} /></label>
      <button>Save</button>
    </form>
  {/if}
</DataSource>

<button onclick={() => showActivity = true}>Show recent activity</button>
{#if showActivity}
  <DataSource source={activity} load="client" let:data>
    {#each data.items as item}
      <p>{item.description}</p>
    {/each}
  </DataSource>
{/if}
"#;

const BROKEN: &str = r#"<script>
  import { account } from "$sources";
</script>
<DataSource source={account} load="server" let:data>
  <h1>Joined {formatDate(data.joined)}</h1>
</DataSource>
"#;

fn code(lang: &str, label: &str, src: &str) -> String {
    format!(
        "<figure class=\"code\"><figcaption><span class=\"lang\">{}</span><button class=\"copy\" type=\"button\">Copy</button></figcaption><pre><code>{}</code></pre></figure>",
        esc(label),
        highlight(lang, src.trim_end())
    )
}

fn flow_svg() -> &'static str {
    r##"<svg viewBox="0 0 1000 330" role="img" aria-labelledby="flow-title flow-desc">
<title id="flow-title">One request through Perk</title>
<desc id="flow-desc">The browser requests the account page. Rust checks the session, runs the account resolver and renders HTML, which the browser can read immediately. The page module then attaches handlers. Clicking Show recent activity makes one request to the generated activity endpoint, which runs the resolver and returns JSON that updates only that region.</desc>
<defs>
<marker id="ah-r" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0 10 5 0 10z" fill="#ff7a2f"/></marker>
<marker id="ah-t" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0 10 5 0 10z" fill="#2dd4bf"/></marker>
</defs>
<rect x="0" y="20" width="1000" height="110" rx="16" fill="#ff7a2f" fill-opacity=".07" stroke="#ff7a2f" stroke-opacity=".3"/>
<rect x="0" y="200" width="1000" height="110" rx="16" fill="#2dd4bf" fill-opacity=".07" stroke="#2dd4bf" stroke-opacity=".3"/>
<text x="20" y="48" class="lane-label" fill="#ff7a2f">Server · Rust</text>
<text x="20" y="228" class="lane-label" fill="#2dd4bf">Browser · JavaScript</text>

<g class="pulse"><rect x="40" y="240" width="130" height="50" rx="10" fill="var(--panel-2)" stroke="#2dd4bf"/></g>
<text x="105" y="262" text-anchor="middle" class="lbl">GET /account</text><text x="105" y="280" text-anchor="middle" class="sub">cookie: perk_session</text>

<rect x="200" y="62" width="140" height="50" rx="10" fill="var(--panel-2)" stroke="#ff7a2f"/>
<text x="270" y="84" text-anchor="middle" class="lbl">Session + context</text><text x="270" y="102" text-anchor="middle" class="sub">require_user()</text>
<rect x="360" y="62" width="150" height="50" rx="10" fill="var(--panel-2)" stroke="#ff7a2f"/>
<text x="435" y="84" text-anchor="middle" class="lbl">Resolvers in parallel</text><text x="435" y="102" text-anchor="middle" class="sub">account(ctx)</text>
<rect x="530" y="62" width="140" height="50" rx="10" fill="var(--panel-2)" stroke="#ff7a2f"/>
<text x="600" y="84" text-anchor="middle" class="lbl">Native render</text><text x="600" y="102" text-anchor="middle" class="sub">escaped HTML</text>

<rect x="360" y="240" width="150" height="50" rx="10" fill="var(--panel-2)" stroke="#2dd4bf"/>
<text x="435" y="262" text-anchor="middle" class="lbl">Readable page</text><text x="435" y="280" text-anchor="middle" class="sub">before any script</text>
<rect x="530" y="240" width="140" height="50" rx="10" fill="var(--panel-2)" stroke="#2dd4bf"/>
<text x="600" y="262" text-anchor="middle" class="lbl">Handlers attach</text><text x="600" y="280" text-anchor="middle" class="sub">no second read</text>
<rect x="700" y="240" width="130" height="50" rx="10" fill="var(--panel-2)" stroke="#2dd4bf"/>
<text x="765" y="262" text-anchor="middle" class="lbl">Show activity</text><text x="765" y="280" text-anchor="middle" class="sub">click</text>
<rect x="760" y="62" width="200" height="50" rx="10" fill="var(--panel-2)" stroke="#ff7a2f"/>
<text x="860" y="84" text-anchor="middle" class="lbl">/account/__data.json</text><text x="860" y="102" text-anchor="middle" class="sub">same resolver, same session</text>
<rect x="850" y="240" width="130" height="50" rx="10" fill="var(--panel-2)" stroke="#2dd4bf"/>
<text x="915" y="262" text-anchor="middle" class="lbl">Region updates</text><text x="915" y="280" text-anchor="middle" class="sub">only that block</text>

<path class="wire" d="M172 258 C205 240 222 170 238 116" stroke="#2dd4bf" marker-end="url(#ah-t)"/>
<path class="wire" d="M342 87 H356" stroke="#ff7a2f" marker-end="url(#ah-r)"/>
<path class="wire" d="M512 87 H526" stroke="#ff7a2f" marker-end="url(#ah-r)"/>
<path class="wire" d="M600 114 C600 170 450 180 438 236" stroke="#ff7a2f" marker-end="url(#ah-r)"/>
<path class="wire" d="M512 265 H526" stroke="#2dd4bf" marker-end="url(#ah-t)"/>
<path class="wire" d="M672 265 H696" stroke="#2dd4bf" marker-end="url(#ah-t)"/>
<path class="wire" d="M770 238 C780 170 820 160 840 114" stroke="#2dd4bf" marker-end="url(#ah-t)"/>
<path class="wire" d="M900 114 C920 170 920 200 915 236" stroke="#ff7a2f" marker-end="url(#ah-r)"/>
<text x="690" y="160" class="sub">HTML</text><text x="152" y="180" class="sub">request</text><text x="935" y="180" class="sub">JSON</text>
</svg>"##
}

const ICONS: [&str; 6] = [
    r#"<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 5h16M4 10h10M4 15h16M4 20h7"/></svg>"#,
    r#"<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="8"/><path d="M6.5 17.5 17.5 6.5"/></svg>"#,
    r#"<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h5m4 0h5M12 5v14"/><circle cx="12" cy="12" r="2.5"/></svg>"#,
    r#"<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3 4 7v5c0 4.5 3.4 8.3 8 9 4.6-.7 8-4.5 8-9V7z"/><path d="m9 12 2 2 4-4"/></svg>"#,
    r#"<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 4H5v16h4M15 4h4v16h-4"/><path d="M10 12h4"/></svg>"#,
    r#"<svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 20h18"/><path d="M6 16v-5M11 16V7M16 16v-8M21 16V4"/></svg>"#,
];

pub fn render() -> LandingView {
    let opts = Options { state_type: "crate::AppState", sources_module: "crate::sources" };
    let page = compile_page(SHOWCASE, &opts).expect("showcase compiles");
    let js = page.js.clone().expect("showcase is interactive").replace("__RUNTIME__", "runtime.js");
    let rust = indent(&page.rust);
    let fields = page.rust.matches("m.insert(").count();
    let runtime = runtime_js(false).len();
    let diag = compile_page(BROKEN, &opts).err().expect("broken sample fails").render("src/routes/account.perk", BROKEN);

    let features = [
        ("", "Readable before JavaScript", "Personalised pages arrive as finished HTML. A visitor on a slow phone reads their account before a single script is parsed.", "/docs/how-it-works/"),
        (" b", "Zero JavaScript by default", "A page with no state and no handlers compiles to HTML and CSS only. Interactivity costs bytes only where you use it.", "/docs/blocks-and-updates/"),
        ("", "One resolver, two paths", "Write a data source once in Rust. Server rendering calls it directly; client loading gets a generated endpoint that runs the same code with the same session.", "/docs/data-sources/"),
        ("", "Secure by default", "Opaque session cookies, rotation at sign-in, CSRF tokens injected into every POST form, origin checks, escaping everywhere, private caching.", "/docs/security/"),
        (" b", "A boundary you can trust", "Template expressions mean the same thing in Rust and JavaScript. Anything that can't is a build error that tells you what to do instead.", "/docs/expressions/"),
        (" b", "Measured, not claimed", "A one-core run compares a cached page and a 100-row catalog with Axum, Actix, Go, Node, Fastify, Express, SvelteKit and Next.js. Server-Timing still splits upstream time from render time on every page.", "/benchmark/"),
    ];
    LandingView {
        showcase: code("perk", "src/routes/account.perk", SHOWCASE),
        rust_lines: rust.lines().count(),
        rust: code("rust", "generated · render()", &rust),
        js_bytes: js.len(),
        js: code("js", "generated · account.js", &indent(&js)),
        runtime_kb: format!("{:.1}", runtime as f64 / 1024.0),
        fields,
        flow: flow_svg().to_owned(),
        diagnostic: terminal(&diag),
        features: features
            .iter()
            .enumerate()
            .map(|(i, (class, title, body, href))| FeatureView { class: format!("feature{class}"), icon: ICONS[i].to_owned(), title: (*title).to_owned(), body: (*body).to_owned(), href: (*href).to_owned() })
            .collect(),
        tutorials: tutorial_cards(),
    }
}

fn tutorial_cards() -> Vec<CardView> {
    crate::generated::MARKDOWN
        .iter()
        .filter(|p| p.url.starts_with("/tutorials/"))
        .take(6)
        .enumerate()
        .map(|(i, p)| {
            let meta = if p.level.is_empty() || p.duration.is_empty() { String::new() } else { format!("{} · {}", p.level, p.duration) };
            CardView { url: p.url.to_owned(), title: p.title.to_owned(), description: p.description.to_owned(), num: format!("{:02}", i + 1), meta }
        })
        .collect()
}

/// Colours a rendered diagnostic like a terminal.
fn terminal(diag: &str) -> String {
    let mut out = String::new();
    for line in diag.lines() {
        let e = esc(line);
        let styled = if let Some(rest) = e.strip_prefix("error:") {
            format!("<span class=\"er\">error:</span><b>{rest}</b>")
        } else if e.trim_start().starts_with("--&gt;") {
            format!("<span class=\"ar\">{e}</span>")
        } else if e.trim_start().starts_with("= help:") {
            let (a, b) = e.split_once("help:").unwrap();
            format!("<span class=\"ar\">{a}</span><span class=\"hp\">help:{b}</span>")
        } else if e.trim_end().ends_with('^') {
            format!("<span class=\"hl\">{e}</span>")
        } else {
            e
        };
        out.push_str(&styled);
        out.push('\n');
    }
    out
}
