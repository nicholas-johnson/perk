# P5. Add advanced capabilities on demand

[Roadmap](README.md) · [Previous milestone](p4-routing-and-navigation.md)

| Priority within P5 | Approach | Condition for shipping |
| --- | --- | --- |
| 1. Streaming | Flush ordered HTML from Rust first. Treat out-of-order replacement as a separate opt-in feature with a small browser helper. | Measure time to first useful content through a real proxy. Resolve authentication, redirects and status before sending headers. Keep essential content accessible without JS. |
| 2. Richer expressions | Add selected pure helpers and collection operations with defined semantics across targets. Keep locale-sensitive formatting in Rust resolvers until parity is demonstrated. | Verify results and field projections. A helper must never cause a whole server object to be sent implicitly. |
| 3. Component features | Add context, shared client state, `$bindable`, dynamic components from a known set, DOM actions and transitions. Prefer CSS where possible. | Scope server state to a request and measure the cost per feature. |
| 4. Typed remote operations | Generate typed clients for Rust commands and queries. Consider batching, optimistic updates and rollback after targeted invalidation works. | Demonstrate fewer requests on a real page and correct recovery from failed writes. |

## First experiment

Use a page with a fast heading and a deliberately slow, nonessential activity list. Compare the current concurrent render, a client-loaded list and ordered Rust streaming. Record time to visible heading, time to complete list, request count, transferred HTML and JS, and behaviour with scripts disabled.

Test a buffering intermediary, a disconnected reader and a resolver failure after headers have been sent. Decide what inline fallback the reader sees before enabling streaming for that route. Keep existing buffered rendering available.

## Decisions to defer

- Which pure helper functions justify maintaining matching Rust, browser and native behaviour?
- Which component patterns still require shared state after P2 introduces scoped props and snippets?
- Which command sequences need batching after P3 introduces targeted refreshes?

Use application examples to answer each question. Keep Rust commands authoritative and preserve explicit data projections when generating a client.
