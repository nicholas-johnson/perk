---
title: What’s new in Perk 0.12
description: Upgrade from 0.11, load browser modules when their HTML appears and build locally signed macOS apps.
section: Start here
order: 104
---

## Upgrade from 0.11

Install the matching CLI.

```sh
cargo install perk-cli --version 0.12.0 --locked
```

Set both `perk` and `perk-compiler` to `"0.12"` in Cargo.toml. Keep your existing features. Run `cargo check`, `perk check` and `cargo test`, then regenerate and rebuild native projects. The independent `perk-test` crate stays at 0.1.0.

## Load a module when its HTML appears

A shared layout can serve chapters with and without a discussion. Put this call in the layout script to load the comments code only when a thread appears.

```js
useModule("./reader-comments.js", { when: "[data-comments]" });
```

Save the module in `public/reader-comments.js`. Perk resolves the path from the application root. The [navigation example](https://github.com/nicholas-johnson/perk/tree/v0.12.0/examples/navigation) shows how to add a replies button to a thread.

## Clean up on navigation

Export a `mount` function from the module. Its `root` is the matching element. Pass the supplied signal to event listeners or fetch requests.

```js
export function mount({ root, signal }) {
  const button = root.querySelector("button");
  const replies = root.querySelector("#replies");
  button.hidden = false;
  button.addEventListener("click", () => {
    replies.hidden = !replies.hidden;
    button.textContent = replies.hidden ? "Show replies" : "Hide replies";
    button.setAttribute("aria-expanded", String(!replies.hidden));
  }, { signal });
  return () => { button.hidden = true; };
}
```

When the thread disappears, Perk aborts the signal and runs any cleanup function returned by `mount`. Restoring the page from the browser’s back-forward cache starts a fresh mount. See [browser modules](/docs/state-and-events/#browser-modules) for async cleanup and navigation.

## Build a Mac app

On macOS 14 or newer with Apple developer tools installed, set an app ID and HTTPS server in [native configuration](/docs/configuration/#native). Run `perk native build macos` and open the resulting app in Finder. Perk uses your 1024 × 1024 PNG icon or the Perk logo. The ad hoc signature is for local use. Public distribution requires separate signing and notarisation.

Tab and Shift-Tab move between controls. Space or Return activates the focused control. Press ⌘[ to go back or ⌘R to reload while keeping local state. Debug builds keep sessions in memory, so quitting ends the session. See the [native CLI guide](/docs/cli/#perk-native) for a self-contained example.
