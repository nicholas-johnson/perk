---
title: What’s new in Perk 0.18
description: Build a shared iOS and Android checklist that works offline, catches up after reconnecting and keeps conflicting edits for review.
section: Start here
order: 104
---

## Upgrade together

Install the CLI with `cargo install perk-cli --version 0.18.0 --locked`. Use `0.18` for all Perk dependencies. Update the lockfile, run `perk check`, regenerate both native projects and deploy the matching server and assets. This minor release allows breaking changes. See the [upgrade guide](/docs/compatibility/).

- A form redirect preserves drafts by default. Add `reset="draft"` to the submitting `Button action` to reset just that state variable after success. If its value or editor changed during the request, the new edit survives.
- Native component styles apply inside that component. Move any intentional screen-wide rules to the screen. Closed sheets, dialogs and disclosures defer their sources until opened.
- A preference restores the type of its initial string, boolean or number. Form posts still use text. Check the values already stored by your app.
- Returning to a paginated screen keeps loaded pages and the visible row. Pull to refresh for a new first page. Use stable keys in `{#each}`. Add `debounce="250"` to a client `DataSource` for search. The delay is in milliseconds.
- Use `confirmLeave={dirty}` on `Screen` for navigation and on `Sheet` or `Dialog` for dismissal. In a guarded iOS sheet use Close to request dismissal. Set the bound open state to false after an intentional save.

## Build a checklist

[Checklist](https://github.com/nicholas-johnson/perk/tree/main/examples/checklist) has one shared template and a Rust server. From a checkout, run `perk dev -p checklist` and `perk native run ios -p checklist` or `perk native run android -p checklist`. Use the same team on both devices. The teams are public demo accounts. Replace the join handler with real authentication before storing private data.

1. Create a task while connected. Disconnect the first device, rename that task and add another. Reopen the app offline and check the pending count.
2. Change the first task on the other device. Reconnect and choose which version to keep. A rejected record stays available for review while other records sync.
3. Turn a task on and off from the second device. Open Activity on the first device to see both changes in order. Select Mark as read. This advances only that device's read position.

The [template](https://github.com/nicholas-johnson/perk/blob/main/examples/checklist/src/routes/index.native.perk) declares an array for the rows and an object for synchronization state. Put the collection on the screen that needs it. Network reads on that screen start after it mounts.

```perk partial
<script>
  let tasks = $state([])
  let sync = $state({ locked: true })
  let draft = $state("")

  async function add() {
    const text = draft
    const result = await $put("tasks", { title: text, done: false, starred: false })
    if (result.status === "success" && text === draft) draft = ""
  }
</script>
<Screen title="Tasks" collection="tasks" sync="/sync" syncState="sync" live>
  {#if sync.locked}
    <Text>Connect and sign in to open your tasks.</Text>
  {:else}
    <TextField label="New task" bind:value={draft} onsubmit={add} />
    <Button onclick={add} disabled={draft === ""}>Add</Button>
    <Text>{tasks.length} tasks · {sync.pending} pending changes</Text>
  {/if}
</Screen>
```

A successful `$put` means the phone has saved the operation. The updated row is immediately visible to local expressions, including filters and counts. Check `sync.online` for the last connection result. `sync.pending` counts operations, including conflicts. Each pending row exposes `pending`. When `sync.locked` is true, the collection, activity and pending edits are hidden.

| Expression inside an async action | Effect |
| --- | --- |
| `await $put("tasks", { title, done: false, starred: false })` | Creates a record with a device-generated ID. The result contains `data.id`. |
| `await $put("tasks", { id, done: true })` | Patches only the given fields. |
| `await $delete("tasks", id)` | Removes the row locally and queues a deletion. |
| `await $resolve("tasks", id, "server")` | Discards pending edits for that record. |
| `await $resolve("tasks", id, "retry")` | Submits the local version against the latest revision. |
| `await $resolve("tasks", id, "new")` | Copies a locally edited record to a new ID after a remote deletion. |
| `await $read("tasks")` | Marks received events as read and acknowledges a history gap. |
| `await $sync("tasks")` | Requests another sync. |
| `await $lock()` | Drops the local token and closes private screens, including offline. Use a server logout action as well to revoke the remote session when connected. |

`sync.conflicts` contains the blocked operation, its `original` row, local `patch` and server `conflict`. A null patch means delete. Check `rejected` if the server declined the write. Keep the review screen usable when either version is missing.

## Server storage and access

Create one shared `perk::collection::Collection` per file. The [example command](https://github.com/nicholas-johnson/perk/blob/main/examples/checklist/src/main.rs) derives the owner from the authenticated request and validates the merged record before committing. For private applications use an unambiguous, stable combination of site, account and authorized profile. Never trust the owner supplied by the device as proof of access.

```rust
let tasks = perk::collection::Collection::open(
    "tasks.json",
    100,
    Some(std::time::Duration::from_secs(86_400)),
)?.independent(&["starred", "done"]);
```

The second argument sets the event history length per owner. The third controls private offline access. `Some(Duration::ZERO)` requires a live connection, a positive duration expires after that many seconds without renewal and `None` permits access until sign-out. Use integer seconds. A disconnected device learns about remote revocation on reconnect or local expiry. The app keeps queued edits for the same owner across sign-out. A new token needs online verification before it can recover them. Profile selection remains separate.

The store targets small collections in one server process. It persists complete snapshots, tombstones and operation receipts together. Budget disk space for receipts and deletions even after feed history expires. The app stores files in its private data directory and enforces offline access in the runtime. Disabling offline access still allows local storage. Keep credentials out of records and app state.

A retry with the same operation ID and payload returns its recorded acknowledgement. Two devices editing the same field, an edit against a deletion or an undeclared combination require review. Automatic merge requires disjoint fields and every changed field on both sides must be listed in `independent`. Here a star can merge with completion. A rename always needs review if someone else changed that task.

## Ordered activity

With `live`, the visible screen makes an authenticated long poll on the same command endpoint. Call `wait` before `sync` and check current access again after the wait. An edit wakes the poll. Reconnecting resumes at the saved sequence. Each event contains `sequence`, `op` and `record`. The phone saves the cursor with the snapshot and queue. Repeated events do not increment `sync.unread`.

If the saved cursor falls outside the retention window, the server sends the current records and remaining history. Show `sync.gap` to the reader. Pending edits survive the refresh. Access `sync.events` in sequence order and call `$read` only when the user has read them. Without `live`, opening the screen, editing or calling `$sync` refreshes the snapshot. Backgrounding the app stops live requests.

Back up the whole collection file with the application configuration and session store. To roll back, suspend writes, restore the matching server, assets and configuration together, and require a compatible app build. Keep device queues intact. A server snapshot older than the phone's cursor needs recovery before that phone can resume. Reconcile the missing receipts and records from backup before reopening writes.

## Reusable actions

Use named functions in a native screen's `<script>`. Parameters take `string`, `number` or `boolean`. Use local `const` values, expressions, state assignments, `if`, `else`, early `return` and `await` on built-in operations. A named function can handle Return and a button. Pass row values with `onclick={() => finish(item.id, true)}`. The runtime captures arguments at invocation and reads current state after an await. Store a submitted value in a local variable to detect later typing. An in-flight invocation suppresses duplicates with the same function, arguments and row identity.

```perk partial
<script>
  let draft = $state("")
  let status = $state("idle")

  async function save() {
    const text = draft
    const reply = await $command("/save", { text }, "id:string")
    status = reply.status
    if (status === "success" && text === draft) draft = ""
  }
</script>
```

`$command` posts JSON to a literal local path. The optional third string declares the fields of successful `data` using the [native property types](/docs/native-screens/#support-files-and-typed-values). A malformed result becomes `unknown`. Verify an uncertain write before retrying a command. Use `$refresh("sourceName")` or `$navigate("/done")` for follow-up actions. For local cross-screen state, declare the same `$state` names and initial types in each screen, then add `shared="sort filter"` to both screens. This state is held in memory and scoped to the active identity.

`perk native inspect` includes action instructions and storage declarations in its JSON report. For `perk native replay`, provide a synthetic `result` on a step or ordered `results` for multiple awaits. For example, `{"event":"click","label":"Check accuracy","result":{"status":"denied"}}` tests a denial without requesting a location.

## Device actions

| Call | Result |
| --- | --- |
| `await $copy(text)` | Copies text to the clipboard. |
| `await $share(text)` | Opens the system share sheet. Android reports presentation. iOS can also report completion or cancellation. |
| `await $haptic()` | Requests light feedback. |
| `await $location()` | Requests one foreground reading with `latitude`, `longitude` and `accuracy` in metres. Handle `denied` and `unavailable`. |
| `await $calendar({ title, start, end })` | Opens an event editor. `start` and `end` take Unix milliseconds. `presented` does not guarantee the user saved the event. [Perk 0.22](/docs/perk-0-22/#screen-sheet-and-list-events) also accepts ISO-8601 strings, a duration in `minutes` instead of `end`, and optional `url`, `notes` and `alarm` fields. Android offers a calendar export if no editor is available. |
| `await $native("scan", { label }, "code:string")` | Calls an app-supplied action and checks its returned data. |

For an app action, list `PerkActions.swift` under `native.ios_support` and `PerkActions.kt` under `native.android_support`. In the corresponding `native/ios` and `native/android` files, define `configurePerkActions` receiving the host `AppModel`. Register `app.nativeActions["scan"]` with an async Swift or suspending Kotlin function. Accept a JSON object, validate inputs, and return a JSON outcome with `status` and `data`. Use the platform APIs only during the request. Unregistered names report `unavailable`.

## Text and media

- `<Text format="rich" selectable>**Bold** and *italic*</Text>` supports inline emphasis and selection. Add `ontap` or `onlongpress` with an accessible button for the same action. `animate` opts into text transitions or size changes.
- Supply `value={amount}` with `format="number"` or `format="currency" currency="USD"`. Dates use `format="date"` and Unix milliseconds. `locale="fr-FR"` overrides the device locale.
- `<Text format="plural" value={count} one="# item" other="# items" />` inserts the formatted number. Optional forms include `zero`, `two`, `few` and `many`. Android uses ICU. The Swift runtime implements common integer forms and falls back to one or other for unrecognized languages. Check translations for the locales you ship.
- Set `messages="words"` on `Screen` and initialize `words` with a translation dictionary such as `{ en: { retry: "Retry" }, fr: { retry: "Réessayer" } }`. The runtime looks up the locale, language, then `default`. Keys include `loading`, `retry` and `error`. Use `<Text message="welcome">Welcome</Text>` for your own fallback.
- Use `labels={names}` with `options={ids}` on a picker. Keep both lists in the same order. Audio and video accept dynamic HTTPS sources.

## Shared screen coverage

Of the 27 native example routes, 23 use built-in controls alone. Checklist, Hello, Todos, Account Demo, Navigation and Test Pages have no custom host view on any route. Native Controls uses platform views on `/shared` and `/views`. Reader embeds web content for its chapter and editor. This counts routes, not engineering time. Server authentication, validation, app signing and store configuration remain separate from the templates.
