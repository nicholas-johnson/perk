---
title: What’s new in Perk 0.20
description: Update one keyed row on the web, iOS and Android, and check how many rows Perk renders as a list grows.
section: Start here
order: 103
---

Edit a title in a list of 10,000 records and Perk can render just that row. The renderer builds an index when the list mounts. For an existing key and a fixed row template, looking up and updating the row takes O(1) expected time in the number of rows.

## Web

Use a direct `$state` array and a stable, unique field such as `row.id`.

```perk
<script>
  import { records } from "$sources";
  let rows = $state(records.items);
</script>
{#each rows as row (row.id)}
  <input aria-label="Title" bind:value={row.title} />
{/each}
```

The first edit after server rendering finds the live row by key. Editing a field or replacing an item at its index with the same key updates just that row. Multiple writes to that row in one microtask share a render. [Editing server records](/docs/blocks-and-updates/#editing-server-records) shows how to keep local changes across a refresh.

## iOS and Android

For a direct collection loop in a `<List>`, key each item by its ID and render one root widget per visible row. A local edit such as `await $put("tasks", { id, revision, title })` or a single-record sync event can update one row. SwiftUI and Compose observe the row independently. The [offline checklist](/docs/perk-0-19/#build-a-checklist) shows the editing pattern.

## What the benchmarks cover

At 10, 1,000 and 10,000 rows, the tests make 100 edits to the last item and check for exactly 100 row renders on each platform. The [benchmark instructions](/docs/performance/#measuring-keyed-row-updates) explain how to reproduce the checks.

Changing list membership, reordering items, replacing the entire list or changing inputs shared by rows can still require a full pass. Native queries, missed revisions and independently mounted content can also require a full pass. Building collection snapshots, writing to disk and laying out the screen have separate costs.

## Upgrade from 0.19

```sh
cargo install perk-cli --version '=0.20.0' --locked
```

Set your Perk dependencies to `0.20`, update the lockfile and run `perk check`. Rebuild the server and browser assets together. Regenerate and rebuild native apps to pick up the SwiftUI and Compose changes. Existing keyed templates use the optimization automatically when eligible. See [compatibility and upgrades](/docs/compatibility/) for earlier versions.
