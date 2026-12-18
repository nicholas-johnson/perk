# P8 · Assets and rendering performance

[Roadmap](README.md) · Released in Perk 0.9, parallel streaming experimental

Implemented [build-time imports](platform.md) for web views. SHA-256 URLs deduplicate identical outputs by extension. Responsive PNG, JPEG and WebP inputs produce AVIF, WebP and PNG candidates with intrinsic dimensions. The [example](../examples/test-pages/src/routes/static.perk) ships zero JavaScript. Tests cover clean builds, changed inputs, shared files, immutable responses and prefixed and relative static exports.

## DOM updates

The [browser benchmark](../examples/test-pages/tests/patch-benchmark.cjs) compares the production runtime’s reconciliation path and direct patch callbacks on identical HTML. Both update a text node and the title of an edited input using the same reactive store. Five alternating runs in local Chromium, 100 warm-up changes and 2,000 measured changes per run gave these medians.

| Path | Browser task time | Sampled JS allocation | Gzip with shared runtime |
| --- | ---: | ---: | ---: |
| Reconcile | 32 ms | 4,453,788 B | 2,782 B |
| Direct | 5 ms | 1,612,488 B | 2,809 B |

Both kept the original input, focus, edit and selection. CDP TaskDuration measures main-thread work including instrumentation. Heap sampling includes collected objects and estimates allocation volume, excluding native DOM memory. These figures describe this fixture only. Direct patches cost 27 B extra compressed here. Keep the existing binding fast path and use this benchmark before expanding automatic code generation. These numbers describe the original hand-written callbacks in 0.9. [P11](p11-performance.md) measures the generated implementation.

## Parallel streaming prototype

For the subsequent stabilisation work and updated measurements, see [P11](p11-performance.md#parallel-streaming).

Use [`load="parallel"`](../examples/streaming/src/routes/parallel.perk) for independent blocks of body content. The Rust server sends the shell with placeholders, polls the sections together and writes complete fragments in readiness order. A hashed async script moves each fragment to its slot. When scripts are disabled or blocked, every result appears after the shell in arrival order. Choose ordered `load="stream"` for strict reading order without scripts. A page cannot mix modes. Parallel streaming needs a request-rendered full document.

Resolve access control, redirects and status before sending the shell. A late error renders the required failure template and leaves the status intact. Dropping the HTTP body drops unfinished futures. The [tests](../examples/streaming/tests/ordered.rs) check a disconnect with two pending resolvers and check late failure redaction.

Three local Chromium runs through Apache with a 500 ms resolver gave these medians. The parallel fixture adds an 80 ms resolver and an independent failing resolver. Times are relative to navigation start.

| Mode | Heading paint | Quick section | Slow list | JS transferred uncompressed |
| --- | ---: | ---: | ---: | ---: |
| Ordered | 40 ms | — | 514 ms | 0 B |
| Ordered with proxy buffering | 536 ms | — | 530 ms | 0 B |
| Parallel | 56 ms | 92 ms | 513 ms | 307 B |
| Parallel with scripts off | 44 ms | 93 ms | 510 ms | 0 B |

A buffering proxy removes the early paint benefit. Disable response buffering for streamed routes and verify on the deployed host. The [stream benchmark](../examples/streaming/tests/benchmark.cjs) checks script-enabled order, script-disabled visibility, request counts and the buffering control.

Run both scripts from the repository root with `playwright-core` available and `CHROME_BIN` pointing to Chrome after `cargo build -p streaming-demo -p test-pages`.
