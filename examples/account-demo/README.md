# Account

Choose one of two public demo accounts. The Rust service holds synthetic profiles and activity in memory. Use sample names only.

From the repository root, run `cargo run -p account-demo` and open [the account page](http://127.0.0.1:3000/account). With the server running, use `cargo run -p perk-cli -- native run ios -p account-demo --no-dev` or substitute `android`.

1. Sign in as Alice and try a display name longer than 60 characters. The form should explain the limit and keep the saved name.
2. Change the name to Ada. Open recent activity to load Alice’s history on demand.
3. Sign out and choose Bob. Check that the previous name, draft and history are gone.

The [web page](src/routes/account.perk) and [native screen](src/routes/account.native.perk) share the [profile action](src/actions.rs). The native editor lets you discard the draft and clears it after a successful save.

Run `node examples/tests/run.cjs --app account-demo` after [test setup](../tests). The browser checks when activity is requested. Maestro exercises the native sign-in buttons and validation alert.
