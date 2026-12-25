# Lending Library

Two demo readers can borrow the same titles, but each book has a single copy. A Rust server keeps the loans in memory until it stops.

Run `cargo run -p lending-library` at the workspace root and open [the library](http://127.0.0.1:3033). In another terminal run `cargo run -p perk-cli -- native run ios -p lending-library --no-dev` or substitute `android`.

1. Choose Alice in the browser and Bob on the phone. Both can see **Borrow The Tide Atlas**.
2. Borrow it as Alice. Without refreshing, try as Bob. Bob sees **Already borrowed** and can still borrow the other title.
3. Return it as Alice and use **Check availability** as Bob. Reverse the roles and repeat.

The [web form](src/routes/index.perk) and [native action](src/routes/index.native.perk) submit the revision the reader saw. The [server](src/lib.rs) checks the reader, revision and current loan in one locked operation. An old request cannot start a second loan after a return. The catalogue exposes availability without disclosing the other reader’s identity.

After [test setup](../tests), run `node examples/tests/run.cjs --app lending-library`. The [router test](tests/loans.rs) races a browser cookie against a mobile token and checks unauthorised returns and late retries. The [paired test](../tests/paired.cjs) drives both screens against one server.
