//! Data sources. A page imports one with `import { name } from "$sources";`
//! and loads it with `<DataSource source={name} load="server">`.
//!
//! On a static site the resolver runs when the site is built. It can read
//! application state. It cannot read the session.
