# Offline checklist

Run `perk dev -p checklist` from the repository root. In another terminal run `perk native run ios -p checklist` or `perk native run android -p checklist`.

Pick the same public demo team on two devices. Disconnect one device, edit some tasks, and reopen the app offline. Mark a task as done on one device and star it on the other. Those fields merge. Rename the same task on both to see conflict review. Use Activity to catch up and mark events as read.

The server stores small snapshots in `checklist.json`. Use one process per file. Replace the demo team selector with authenticated membership checks in a real application. The local sign-out button clears this device's credentials. The server also exposes `/leave` for online logout.

Open Inspection to take or choose photos. Restart before attaching them, then save while offline. The draft file handles and the queued report persist. Reconnect with a second device on the same team. By default the server publishes a report only once all files have arrived. To try early publication, set publication="early" on all three task screens. The demo server allows either policy. Choose a staging cleanup schedule and storage quotas before deploying.

Messages uses its own partitioned collection. Send messages from both devices, load older pages, and restart with a draft. Each team is public. Use synthetic data.

See the [0.19 guide](../../site/src/routes/docs/perk-0-19.md) for revisions, sync, access expiry and migration.

## Pair the browser and phone

Open the [online editor](http://127.0.0.1:3032) and choose the same team as the phone. Add “Milk” in the browser. After the phone receives it, disconnect the phone, rename the task and reopen the app. Rename it differently in the browser. Reconnect and choose a title on the phone. Refresh the browser to check the result.

The [online editor](src/routes/index.perk) submits the revision shown to the user. The [Rust actions](src/sources.rs) share the phone’s collection and validation rules. A stale rename shows a warning. Independent Done and Star changes can merge automatically.

Run `node examples/tests/run.cjs --app checklist` after [test setup](../tests). The [paired test](../tests/paired.cjs) drops only the phone’s connection to a disposable server, restarts the app with its data intact and checks both conflict choices.
