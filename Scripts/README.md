# Recording Perk

[Open the continuous read](Teleprompter.txt) for the spoken copy alone. A larger gap separates takes. The chapter files include numbered titles you can use as slates. Pause for a beat at each title and skip reading it aloud.

There are 10,153 spoken words, about 68 to 78 minutes at 130 to 150 words a minute before pauses and retakes. The estimates below use 140.

| Takes | Chapter | Words | Read time |
| --- | --- | ---: | ---: |
| 01–06 | [What is Perk?](01-What-is-Perk.md) | 1,136 | 8m 07s |
| 07–12 | [Inside the compiler](02-Inside-the-compiler.md) | 1,306 | 9m 20s |
| 13–18 | [Working with templates](03-Working-with-templates.md) | 1,284 | 9m 10s |
| 19–24 | [Data and the network](04-Data-and-the-network.md) | 1,310 | 9m 21s |
| 25–31 | [Perk and coding agents](05-Perk-and-coding-agents.md) | 1,468 | 10m 29s |
| 32–37 | [What the numbers mean](06-What-the-numbers-mean.md) | 1,272 | 9m 05s |
| 38–44 | [What Perk means](07-What-Perk-means.md) | 1,477 | 10m 33s |
| 45–56 | [Short takes](08-Short-takes.md) | 900 | 6m 26s |

## A first recording session

Try **01 → 04 → 10 → 20 → 29 → 38 → 56**. Start with Alice, ask which app needs JavaScript, look inside the HTML, follow the missing email address, catch a misleading screenshot and finish with the parent in the car park. Take 56 gives you a short closing definition.

For a developer audience, try **07 → 08 → 09 → 12 → 22 → 35**. For an AI audience, open with **54**, then read **25 through 31** as a single conversation about giving an agent a brief and checking its work.

Takes 45 through 56 are alternate short reads. Some revisit longer stories so you have a choice of openings and endings.

## Notes for demos and captions

- **01–12 and 19–24** follow the [account template](../examples/account-demo/src/routes/account.perk), [Rust resolvers](../examples/account-demo/src/sources.rs) and [compiler walkthrough](../site/src/routes/docs/how-it-works.md). Alice's full demo name is Alice Liddell. The [streaming example](../examples/streaming/src/routes) deliberately delays the list.
- **13–18** use the [starters](../crates/perk-cli/templates), [quantity editor](../examples/test-pages/src/routes/quantity.perk) and [keyed records](../examples/test-pages/src/routes/editor.perk). The opening commands are `cargo install perk-cli`, `perk new workshop`, `cd workshop` and `perk dev`.
- **25–31** describe a coding agent with project and tool access. The character counter is a proposed change. See [Perk Test and MCP](../crates/perk-test/README.md), the [Hello browser tests](../examples/hello/tests/browser) and the [failed save test](../examples/account-demo/tests/browser/requests.spec.ts). For captions use `perk check --json`, `perk types`, `perk routes`, `cargo test`, `perk test mcp` and `perk test --coverage`.
- **32–37** draw on the [performance guide](../site/src/routes/docs/performance.md) and [parity tests](../examples/test-pages/tests/parity.rs). Take 32 uses the local account demo route report. For a fresh recording from the repository root, run `cargo run -p perk-cli -- routes -p account-demo`. The recorded account figure was 12,576 bytes of JavaScript with a gzip estimate of 5,349 bytes. Versions and build settings can change those figures.
- **38–44** use the [to-do list](../examples/todos/src/routes/index.perk), [native account screen](../examples/account-demo/src/routes/account.native.perk), [reader](../examples/reader/README.md), [original proposal](../site/src/routes/docs/design.md) and [acceptance tests](../examples/account-demo/tests/acceptance.rs).
