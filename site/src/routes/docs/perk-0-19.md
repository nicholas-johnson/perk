---
title: What’s new in Perk 0.19
description: Capture inspection photos offline, review concurrent edits and build local iOS and Android apps without a backend.
section: Start here
order: 103
---

A field worker saves a report with three photos. Reception drops during the last upload. The report stays on the device, and the teammate still sees the previous version. On reconnect, the server checks the files, access and record revision before publishing. The app can also show incomplete reports to teammates.

## Patch 0.19.2

Android now reloads the screen when signing out or replacing expired credentials on the same route. SwiftUI keeps the latest draft during rapid typing. Rebuild installed native apps to pick up these fixes. Existing 0.19 dependency requirements accept the patch.

Try the [five example apps](/examples/) in order. The [test guide](https://github.com/nicholas-johnson/perk/tree/v0.19.2/examples/tests) shows how to pair a browser with an Android emulator or iPhone simulator. Race two readers for the last copy in Lending Library, then restart Offline Checklist during an outage and resolve conflicting edits.

## Upgrade together

Install `cargo install perk-cli --version '=0.19.2' --locked`. Set every Perk dependency to `0.19`, update the lockfile and run `perk check`. Regenerate both native projects and deploy the matching server. See [compatibility and upgrades](/docs/compatibility/).

This release changes the native action and sync contracts. Finish or explicitly reconcile pending 0.18 operations before the rollout. Back up the server files, including receipts and attachments. Preserve the original collection name as the stable ID, the endpoint and the verified owner if keeping an existing store. A different ID or path opens another store. A changed partition layout needs an application migration. Never assign pending private data to a new identity. The phone writes format 19 on its next collection commit.

## Build a checklist

From the [0.19 source tree](https://github.com/nicholas-johnson/perk/tree/v0.19.2/examples/checklist), run `perk dev -p checklist` in one terminal and `perk native run ios -p checklist` or `perk native run android -p checklist` in another. Pick the same public demo team on two devices. Use test data.

Open Rename on device A. Rename the same task on device B, then save on A. The list can refresh while A is editing. Its save still carries the revision captured when Rename opened. In the conflict view, review the server value. Have B change it again before choosing **Apply my edit**. A must review the new revision.

| Intent | Template operation |
| --- | --- |
| Create a record | `await $put("tasks", { title, done: false, starred: false })` |
| Edit from the captured version | `await $put("tasks", { id, revision, title })` |
| Delete from the captured version | `await $delete("tasks", id, revision)` |
| Discard just the reviewed change | `await $resolve("tasks", op, "server")` |
| Apply against the reviewed revision | `await $resolve("tasks", op, "retry")` |
| Preserve an edit as a new record after deletion | `await $resolve("tasks", op, "new")` |
| Mark received activity as read | `await $read("tasks")` |

Omitting a revision means create at revision zero. A queued row exposes `pending` and `pendingOp`. To depend on a prior edit, pass its `pendingOp` to the next put along with the captured revision. For a delete, pass that operation ID as the optional fourth argument. An unrelated refresh never authorizes an overwrite. Use the operation ID from `sync.conflicts`, even if multiple operations affect one record.

The server can declare `.independent(&["done", "starred"])`. Both sides must touch only declared fields and their field sets must be disjoint. Deletes, reviewed retries and overlaps require an exact revision. Always validate the merged record on the server.

## Local storage and queries

A collection belongs to the app. A stable ID lets screens name their local bindings differently. For example, the activity screen uses `collection="records" collectionId="tasks" syncState="feed" sync="/sync" live`. The list uses `collection="tasks"` with the same endpoint. The owner store contains the rows, pending changes, cursor and read position. Screens in the same app share a writer and sync worker. Keep the same publication and subscription settings across screens for a given store.

Omit `sync` for device-only data. A release with only local features can omit `[native] server` and opens without sign-in. A command, synced collection, authenticated download, server source or other Perk endpoint still needs an HTTPS server. Debug runs can use the local development server.

```text
<script>
  let notes = $state([])
  let status = $state({})
  let tags = $state([])
  let info = $state({})
  let draft = $state("")
  async function save() {
    const text = trim(draft)
    if (text === "") return
    const result = await $put("notes", { text })
    if (result.status === "success") draft = ""
  }
</script>
<Screen title="Pocket" collections="notes:status:journal tags:info:tags">
  <TextField label="Note" bind:value={draft} onsubmit={save} />
  <Button onclick={save}>Save</Button>
  <List>{#each notes as note (note.id)}<Text>{note.text}</Text>{/each}</List>
</Screen>
```

Each space-separated entry in `collections` names the list, status object, stable ID and optional sync path, as in `tasks:sync:tasks:/sync`. For a screen with one collection, set `query="page"` to subscribe to the options in a state object. For example, use `let page = $state({ field: "room", equals: "red", sort: "revision", descending: true, limit: "count" })` and `let count = $state(20)`. Increasing `count` extends the window. Use `offset` for a fixed page and `equalsState` to name a changing filter value. A one-time `await $query("tasks", { sort: "title", limit: 10 })` returns its rows in `data`.

The [conversation screen](https://github.com/nicholas-johnson/perk/blob/v0.19.2/examples/checklist/src/routes/conversation.native.perk) keeps stable message keys, a saved text draft and an expanding newest-first window. Pending sends remain visible until acknowledged. A rejected send appears in conflict review. Filtering, sorting and paging run locally over the collection in memory. Limit the collection itself on the server for a large archive.

## Attachments

Use `collection="reports"` on a `Camera`, `PhotoPicker` or `FilePicker` with a label and name. The alternative `action` uploads directly. Capture copies up to 16 MiB per file to private app storage before emitting `onfile`. Use `sync.files` for unsubmitted handles. Show an offline preview with `<Image collection="reports" src={handle} alt="Inspection photo" />`. Save a report with `await $put("reports", { title, attachments: sync.files })` and any other required fields. Bind the title to a `Preference` to recover it before submission.

- The default policy stages every file before committing the record. The server must enable attachments, for example `.attachments(16 * 1024 * 1024, false)`. A repeated chunk verifies the existing bytes and resumes at the server offset.
- To expose incomplete reports, enable the second argument on the server and set `publication="early"` on the screen. Other devices can see `fileStatus` as `pending`, `failed` or `ready`. A reported upload error identifies `failedFile`. Disconnected devices cannot report failures until they reconnect. Completion checks the reservation and file handles. It preserves newer text and cannot restore removed files.
- Display `sync.transfer` and `sync.progress`. Use `$cancelTransfer("reports", id)` to pause a record and `$retryTransfer("reports", id)` to resume. Remove an unused draft handle with `$discardFile("reports", handle)`. Queue state survives restart. iOS grants limited background time. Android uses a foreground data-sync service. The OS can interrupt either transfer. Reopening the app resumes eligible work.
- Serve authorized bytes with `App::download_bytes` and `Collection::attachment`. Bind a local path such as `src={"/attachments/" + handle}` to `Download`. The client can resume byte ranges and preview supported images or text. Downloads pause when the screen leaves. Authorize each request against current membership.
- Set storage quotas and call `clean_attachments(owner, age)` on the server with a grace period long enough for interrupted uploads. It skips referenced files. Back up the attachment directory with the records.

## Ordered activity and access

Use one shared `Collection::open` per small file in a single process. `Collection::partitioned` puts each owner in a separate file with its own lock. A transaction still rewrites that owner's snapshot. Choose a stable tenant and profile key from the authenticated server context. See the [checklist handlers](https://github.com/nicholas-johnson/perk/blob/v0.19.2/examples/checklist/src/main.rs) for validation and rechecking the current user after a wait.

A live poll wakes on writes to its owner. The client requests ordered events since its cursor. Initial sync, a retention gap or a changed replay epoch brings a snapshot. The history length controls retained activity. The server rotates receipts and compacts deletion markers after exceeding the larger of 256 and twice that length. An old unrecognized operation goes to review. Retrying it blindly could otherwise restore deleted data.

Set the lifetime to `None` for continuing offline access, a duration for an expiring grant or `Some(Duration::ZERO)` for online-only access. An online-only session verifies on launch and resume, renews while active and locks on loss of connectivity or its 30-second verification deadline. Its writes need server acknowledgement. Other offline-enabled writes return success after the local commit. A local sign-out with `$lock()` removes the active credential. End the server session separately. Access expiry locks the private store and leaves the original owner's pending work available after verification.

## Reusable actions

Use one validator for Return and a button. Declare the return type and capture the submitted value before a suspension. A later acknowledgement should leave newer input in place.

```text
function clean(value: string): string {
  return trim(value)
}
async function save() {
  const submitted = draft
  const title = clean(submitted)
  message = title === "" ? "Enter a title." : ""
  if (title === "") return
  const result = await $put("notes", { title })
  if (result.status === "success" && draft === submitted) draft = ""
}
```

Functions accept scalar, record and list values. Bind helper results to a local `const`. Component instances have separate state. The compiler checks literal operation targets, known event types, declared response fields and picker label counts. Use `busy="saving"` on an action button with a boolean initialized to false. A button's explicit `key` groups duplicate submissions, including commands. Use distinct keys for independent rows. Opening another screen or switching tabs preserves the draft. A native leave prompt applies when the editor would be discarded. Dismissing a mounted editor invalidates its callbacks. A committed operation can still finish.

## Maps and directions

The optional `Map` widget uses an HTTPS XYZ raster tile base URL and visible `attribution`. Provide `latitude`, `longitude`, a `label` and optionally `zoom` and a `markers` list. Each marker has an ID, label and coordinates. Handle `onselect` to get the selected ID. The provider must permit your traffic and client use. Configure credentials, attribution and caching to meet its terms. A pin at a known location needs no location permission.

Use `await $directions({ latitude, longitude })` independently to open an external app and handle an unavailable destination. See [specialised views](https://github.com/nicholas-johnson/perk/blob/v0.19.2/examples/native-controls/src/routes/views.native.perk).

## Device sessions

The [device sessions example](https://github.com/nicholas-johnson/perk/blob/v0.19.2/examples/native-controls/src/routes/sessions.native.perk) exercises the platform APIs. Test on devices with the permissions and interruption behavior your app depends on.

| Action | Behavior |
| --- | --- |
| `$biometric()` | Request local biometric verification. Handle denial, cancellation and unavailable hardware. Keep server authorization separate. |
| `$notify({ id, title, seconds, route })` | Schedule or replace a local reminder. Use a route declared by the app. Cancel with `$cancelNotification(id)`. |
| `$startLocation({ distance: 25 })` | Begin a location session. Read the latest sample with `$locationStatus()` and end with `$stopLocation()`. |
| `$playAudio({ src })` | Start HTTPS playback. Use `$audioControl({ action: "pause" })` with pause, resume, stop or status. |

## Template coverage

Of the 31 example native route files, 27 use only built-in widgets and shared template components, up from 23 of 27 in 0.18. This measures example screens. It does not measure the percentage of application logic. The server still owns authentication, authorization, validation and sync policy.

Reader's chapter and editor use bundled HTML. Document formats, annotations, formatting tools and layout remain app features. Native Controls uses custom platform views in its shared and specialised views screens. A custom `NativeView` remains available for app-specific controls. See [native screens](/docs/native-screens/) for the wider widget reference.
