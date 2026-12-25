# Offline checklist

Run `perk dev -p checklist` from the repository root. In another terminal run `perk native run ios -p checklist` or `perk native run android -p checklist`.

Pick the same public demo team on two devices. Disconnect one device, edit some tasks, and reopen the app offline. Mark a task as done on one device and star it on the other. Those fields merge. Rename the same task on both to see conflict review. Use Activity to catch up and mark events as read.

The server stores small snapshots in `checklist.json`. Use one process per file. Replace the demo team selector with authenticated membership checks in a real application. The local sign-out button clears this device's credentials. The server also exposes `/leave` for online logout.

See the [0.18 guide](../../site/src/routes/docs/perk-0-18.md) for the protocol, offline access rules, durability and recovery limits.
