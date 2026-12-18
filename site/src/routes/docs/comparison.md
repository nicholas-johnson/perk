---
title: Comparing web frameworks
description: Compare Perk with Leptos, Dioxus, Yew, SvelteKit and Next.js by following an interactive page from source to browser.
section: Project
order: 703
---

Imagine a chapter with a button that changes the font size. All six frameworks can build it. Two decisions narrow the field quickly. What language should the team use for the button handler? What should the reader download to run it?

| Framework | Where you write the UI | How the button works |
| --- | --- | --- |
| [Perk](/playground/?sample=reader) | A `.perk` template with scoped CSS and a JS or TypeScript script | A Rust render function produces HTML. Generated JavaScript updates the paragraph when state changes. |
| [Leptos](https://book.leptos.dev/) | Rust with the `view!` macro and reactive signals | In a hydrated app, Rust compiled to WebAssembly connects the handler to the server-rendered HTML. |
| [Dioxus](https://dioxuslabs.com/learn/0.7/guides/platforms/web/) | Rust components using RSX | The web renderer runs Rust components in WebAssembly. Desktop and mobile targets can share component code. |
| [Yew](https://yew.rs/docs/) | Rust components using the `html!` macro | The browser runs the component and its callbacks in WebAssembly. Server rendering with hydration is also available. |
| [SvelteKit](https://svelte.dev/docs/kit/page-options) | Svelte components with JS or TypeScript | By default, compiled JavaScript hydrates the server-rendered page. A route can also disable client rendering. |
| [Next.js](https://nextjs.org/docs/app/getting-started/server-and-client-components) | React components in JSX or TSX | With the App Router, the chapter can stay in a Server Component. A Client Component handles the button in JavaScript. |

## When Perk fits

If your backend already uses Rust and your frontend team wants HTML-like templates, try the [reading mode example](/playground/?sample=reader). Change the font size, then inspect both generated modules. Compare it with the [static chapter](/playground/?sample=static), which generates no page JavaScript. The playground itself downloads WebAssembly to run the compiler. A deployed Perk page does not need that compiler.

## When to choose another framework

- Choose **Leptos** for fine-grained signals with Rust on both sides, or **Yew** for Rust components with a virtual DOM.
- Try **Dioxus** when you want to share Rust UI code across web, desktop and mobile. Perk uses [separate native screens](/docs/native-screens/) for SwiftUI and Jetpack Compose.
- Choose **SvelteKit** if you need existing Svelte components or the full Svelte language. Perk has its own [template expressions](/docs/expressions/) and cannot import a Svelte component directly.
- Choose **Next.js** if your application depends on React components or you want React Server Components and the App Router.

## What about performance?

The [benchmark](/benchmark/) describes the exact workloads and versions tested. It measures server throughput and resident memory. To compare reader experience, measure transferred bytes and time until the button responds on the same device.
