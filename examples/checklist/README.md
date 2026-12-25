# Offline checklist

Run `perk dev -p checklist` from the repository root. In another terminal run `perk native run ios -p checklist` or `perk native run android -p checklist`.

Pick the same public demo team on two devices. Disconnect one device, edit some tasks, and reopen the app offline. Mark a task as done on one device and star it on the other. Those fields merge. Rename the same task on both to see conflict review. Use Activity to catch up and mark events as read.

The server stores small snapshots in `checklist.json`. Use one process per file. Replace the demo team selector with authenticated membership checks in a real application. The local sign-out button clears this device's credentials. The server also exposes `/leave` for online logout.

Open Inspection to take or choose photos. Restart before attaching them, then save while offline. The draft file handles and the queued report persist. Reconnect with a second device on the same team. By default the server publishes a report only once all files have arrived. To try early publication, set publication="early" on all three task screens. The demo server allows either policy. Choose a staging cleanup schedule and storage quotas before deploying.

Messages uses its own partitioned collection. Send messages from both devices, load older pages, and restart with a draft. Each team is public. Use synthetic data.

See the [0.19 guide](../../site/src/routes/docs/perk-0-19.md) for revisions, sync, access expiry and migration.
