---
title: Quickstart
description: Create a Perk app, run it locally, and add a reset button to the starter counter.
section: Start here
order: 100
---

You'll need [Rust and Cargo](https://rustup.rs/) and a browser. The default starter works without Node.js or npm. To try Perk without installing anything, open the [playground](/playground/).

## Create and run the app

Run these commands in the directory where you want to create `my-app`. The `--yes` flag accepts the starter defaults.

```bash
cargo install perk-cli --version "0.10"
perk new my-app --yes
cd my-app
perk dev
```

The first build can take a few minutes while Cargo downloads and compiles dependencies. Leave the terminal running and open the address printed by `perk dev`, usually [http://127.0.0.1:3000/](http://127.0.0.1:3000/).

## Add a reset button

Follow the **Counter** link to `/counter` and click **+** a few times. Perk maps that URL to `src/routes/counter.perk`.

Add the **Reset** button just after the **+** button. Here's the counter with the new button in place.

```perk title=src/routes/counter.perk
<script>
  let count = $state(0);
</script>

<title>Counter · my-app</title>

<h1>Counter</h1>
<p>
  <button id="dec" disabled={count <= 0} onclick={() => count = count - 1}>−</button>
  <output id="count">{count}</output>
  <button id="inc" onclick={() => count = count + 1}>+</button>
  <button onclick={() => count = 0} disabled={count === 0}>Reset</button>
</p>
{#if count >= 5}<p>That's {count} clicks.</p>{/if}

<style>
  output { display: inline-block; min-width: 2ch; text-align: center; font-variant-numeric: tabular-nums; }
</style>
```

Save the file. Once Perk updates the page, click **+** twice, then **Reset**. The count should return to zero and the reset button should become disabled.

The starter declares `let count = $state(0)`. Rust renders the initial zero as HTML. When you click **Reset**, the browser updates both the count and the button without a round trip to the server.

## Explore the starter

- Open `src/routes/index.perk` to see how Perk [prerenders the home page](/docs/prerendering/).
- Visit `/hello` and open `src/sources.rs` to see how a [Rust resolver supplies data](/docs/server-loading/) on each request.

Press **Ctrl+C** in the terminal to stop the server.
