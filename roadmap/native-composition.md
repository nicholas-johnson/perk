# Native composition for Perk 0.17

[Roadmap](README.md) · Fictionite migration · [Native apps](native-apps.md) · [0.16 refresh behaviour](p28-native-data-refresh.md)

A reader can suggest a change from a bookmark or a discussion. Each editor should own its draft, original text, loading status and save result. **The caller should only need to pass the record and handle completion.** In 0.16 the caller also coordinates the editors’ internal state.

Perk 0.17 implements P33–P37 and the agent commands. See the [upgrade guide](../site/src/routes/docs/perk-0-17.md), [two-editor release test](../examples/native-controls/README.md#independent-editors) and [CLI reference](../site/src/routes/docs/cli.md#inspect-and-replay-native-screens). The notes below record the original problems, design choices and checks. Device services remain separate follow-ups.

## P33 · Resolve native references once

Two small 0.16 examples expose problems even before introducing new syntax.

- Use a component twice with `status="phase"` and `result="save"`. The second copy reads `__phase_1` and `__save_1`, but both writes still target `phase` and `save`. The [component expander](../crates/perk-compiler/src/component.rs) renames expressions while these targets remain strings.
- Move a read of `data.author.display_name` from a text node to a click handler. The [projection pass](../crates/perk-compiler/src/codegen.rs) stops at `author` in the handler. Projecting the whole author [converts its keys](../crates/perk/src/data.rs) to camelCase, includes unrelated fields and leaves the handler looking for a missing key.

Resolve writable targets to declarations while component scopes are known. Keep today's syntax. Parse [native assignments](../crates/perk-compiler/src/native.rs) once and use the same resolved expressions for checking, field selection and the screen document. Include source arguments, command fields, conditional expressions and loop aliases. Keep general browser JavaScript analysis separate.

Verify that the second editor receives its own result. Assert exact response JSON and the value after a tap, including a nested list, an optional field and an unused sibling that must stay absent. Preserve field spelling for selected paths and the existing camelCase contract for explicit whole records. Diagnose conflicting spellings when a whole record and a path overlap.

## P34 · Give each mounted editor its own state

A keyed row already has a widget identity. In 0.16 typing into the second of two keyed rows still updates both copies of a component's local draft. Renaming a variable once per template call site cannot distinguish those rows.

Keep a component boundary in the compiled document wherever local state needs it. Identify an instance by its screen session, component call path and enclosing row keys. Use the record key to request a reset. A refresh, temporary loading placeholder or row move must preserve the draft. Removing a row disposes its state and cancels its reads. Reusing its key creates a fresh instance. An old save may still complete on the server, so discard its UI update and retain the existing receipt rules.

Keep the current one-submission-per-screen rule in [Swift](../crates/perk-cli/native/ios/Sources/PerkCore/Session.swift) and [Kotlin](../crates/perk-cli/native/android/core/src/main/kotlin/dev/perk/core/Session.kt) for this change. Saving B should update only B's result. Decide separately whether two commands can safely run together.

Edit B, prepend a row, reorder, refresh, remove B and reinsert it. A stays untouched. The reinserted B starts clean. Test an old response arriving after reinsertion. Report missing or duplicate keys for stateful rows. Version incompatible changes to the bundled document separately from the server API.

## P35 · Separate the resolver from each use

| Identity | What it controls |
| --- | --- |
| Resolver name | Rust function, existing `__only` selector and response name |
| Source instance | Owning component and source declaration, status, errors, cursor, refresh and polling |
| Request | Effective site, profile/session generation, route, resolver, arguments and projection. Only equivalent reads can share work. |

The 0.16 [compiler](../crates/perk-compiler/src/codegen.rs) emits one argument builder per resolver. The 0.16 [Rust](../crates/perk/src/native_eval.rs), [Swift](../crates/perk-cli/native/ios/Sources/PerkCore/Screen.swift) and [Kotlin](../crates/perk-cli/native/android/core/src/main/kotlin/dev/perk/core/Screen.kt) evaluators each drop subsequent requests by name. Update both ends together.

Start with native `load="client"` and one request per distinct read. Keep the current initial server batch. Verify different literal defaults reach the resolver, since the generated server argument builder can override a query value. Preserve existing unambiguous names. Resolve refresh, retry, pagination and invalidation to the local instance. Require an explicit target when ambiguous and show both declarations in the diagnostic.

Return A and B out of order. Refresh A and page B independently. Share an identical in-flight read without losing either status binding. Detaching one reader must leave the other working. Switch profiles A → B → A and ignore all old replies.

## P36 · Pass a parent result into a child read

Allow a nested client source to read an enclosing source's bound fields. Nesting gives an evaluation order. Use the existing conditional block to guard optional IDs. Keep independent loads parallel and leave server joins in Rust.

```perk
<DataSource source={book} load="server" let:story>
  {#if story.featuredChapterId}
    <DataSource source={chapter} load="client"
      args={{ id: story.featuredChapterId }} let:item>
      <Text>{item.title}</Text>
    </DataSource>
  {/if}
</DataSource>
```

Test the guarded case above and a required ID read only by the child argument. Both must include the ID in the parent projection. In the guarded case, no ID means no request. Change the ID mid-flight, hide the obsolete child and ignore its late reply. A parent refresh with the same ID should avoid a second child load. Flag sources that can issue a request per row in inspection output.

## P37 · Schedule polling per source instance

Keep literal seconds and automatic suspension when covered or backgrounded. Allow an expression to choose an interval or pause. Evaluate it against local state and the last accepted result for the current arguments. Include fields used only for scheduling in the projection. The initial load must work before any result exists. Changing the interval replaces one timer without changing the request arguments.

```perk
<DataSource source={room} load="client" let:current
  poll={muted || sending ? null : current.closed ? 30 : current.live ? 3 : 8}>
  <Text>{current.title}</Text>
</DataSource>
```

Here `null` pauses polling. Retain the existing 1–86400 second bounds. Test all three intervals with a fake clock. Resume with one refresh, never overlap requests and cancel when removed. Fictionite also renews a host role every 9 seconds. That operation writes to the server and needs its own permission, expiry and failure handling. Keep it separate from polling.

## Make mistakes visible to a coding agent

1. **Inspect the compiled route.** Build on [compiler diagnostics](../crates/perk-compiler/src/tooling.rs). Expose supported attributes and events from the compiler's own widget catalogue. Have `perk native inspect <route> --json` show the source file and line, component path, writable targets, arguments, dependencies, timers and the reason for every projected field. Show expressions and synthetic examples only. Keep the existing `perk check --json` format stable.
2. **Compare with a released build.** Diff the native projection and argument contracts. Highlight removed fields, key changes and newly included whole objects. Test the 0.16 app against the new server. A tighter projection can break installed apps. Keep required legacy fields explicitly or version the endpoint. Follow the [rollback policy](../site/src/routes/docs/compatibility.md#installed-clients-and-rollback).
3. **Replay an interaction without a device.** Extend the [shared vectors](../crates/perk-native-spec/tests/vectors.rs) with fixture responses, delayed replies and clock steps. Show the changed state and requested loads after each event. Start with the two-editor test. Keep [Maestro runs](../crates/perk-test/README.md#running-shared-scenarios) for real focus, scrolling, permissions and lifecycle.

## Platform code and follow-ups

Keep SwiftUI and Compose in charge of rendering, navigation and device services. Inline Swift would leave Android behaviour unspecified and make source diagnostics harder. Keep Swift and Kotlin in normal source files. Extend the existing [typed native contracts](../crates/perk-cli/src/native/extensions.rs) to declare an action once and generate both platform stubs. Check missing implementations before a platform build. A template should be able to invoke a system action without mounting an invisible view.

Start with share and copy, then keyed scrolling and date handling. Give subscriptions, durable storage and recording their own lifecycle tests before moving them into Perk.

| Follow-up | First proof |
| --- | --- |
| Share and copy | Share a URL or copy text from a button. Handle dismissal and unavailable capabilities. |
| Scroll position | Prepend replies while keeping the visible row and offset. Jump to a requested item by key. |
| Dates and calendars | Distinguish a local date, a zoned appointment and an instant. Test ambiguous and skipped local times before opening the calendar editor. |
| Live updates | Start with notifications that invalidate an existing read. Revalidate after reconnect and stop on profile change. Keep ordered message delivery separate. |
| Durable documents | Recover an atomic draft after process death. Test account isolation, revocation and conflicting revisions. Keep retention and merge rules in the app. |
| Audio | Extend existing seek and playback events. Test microphone denial, interruptions and unsaved takes before sharing a recording API. |

**Rust on the phone is a separate experiment.** Extract a small pure request planner that takes events and returns fetch, cancel and timer decisions. Run the same traces in Rust and both clients first. If maintaining three implementations proves expensive, try [UniFFI](https://mozilla.github.io/uniffi-rs/latest/) on both platforms. The [reference crate](../crates/perk-native-spec/Cargo.toml) currently depends on the server runtime. Isolate the portable code first. Compare build time, app size, update latency and debugging effort before adopting a mobile Rust dependency.
