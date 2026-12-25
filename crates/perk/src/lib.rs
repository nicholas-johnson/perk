//! Perk runtime.
//!
//! The compiler (`perk-compiler`) turns page files into Rust render
//! functions and browser modules. This crate supplies what that generated code
//! runs against: the request context, sessions, CSRF checks, the HTTP router,
//! and the JavaScript value semantics the server renderer evaluates with.

mod app;
pub use app::guards::{Guard, MatchedRoute, RouteKind};
mod mobile;
pub use mobile::{PurchaseEvidence, PurchaseOperation, Store};
mod context;
mod socket;
mod data;
pub mod dev;
mod error;
pub mod embed;
mod head;
mod host;
pub mod js;
#[cfg(feature = "native-eval")]
pub mod native_eval;
pub mod collection;
#[cfg(feature = "markdown")]
pub mod markdown;
mod session;
mod site;
mod stream;
pub use stream::HtmlStream;
/// A colocated endpoint receives the same shared state as Perk resolvers.
pub type Endpoint<S> = axum::routing::MethodRouter<std::sync::Arc<S>>;
#[doc(hidden)]
pub use app::document_parts;

pub use app::{ActionReply, App, Asset, BoxFut, BuildReport, DataFn, FileContext, Form, Invalid, Manifest, NativeData, Outcome, Page, Prerendered, PublicFile, Redirect, RenderFn, Route, RouteParams, Screen, Upload, by_host, data_path, document, document_with};
pub use socket::{LiveSocket, SocketHub};
pub use host::{compose, html as host_html, swiftui};
pub use head::Head;
pub use data::{Args, Client, Data, ONLY, Resolver, RouteInput, Shape, structured, arg_value, defaults as data_defaults, project, resolve};
pub use context::{RequestContext, User};
pub use error::Error;
pub use session::{BackendError, CookiePolicy, DEFAULT_IDLE_TIMEOUT, SessionBackend, SessionData, SessionStore, check_values, constant_time_eq, random_token};
#[cfg(feature = "redis")]
pub use session::RedisSessions;

/// The `perk.toml` schema: [`Config`], its sections, and errors.
pub use perk_config as config;
pub use perk_config::{Config, ConfigError};

/// The app's `perk.toml`, as it was when the app was built, with
/// `PERK_<SECTION>_<KEY>` environment variables applied (for example
/// `PERK_SERVER_ADDR`). `$PERK_CONFIG` names a file to read instead.
/// Evaluates to `Result<perk::Config, perk::ConfigError>`.
///
/// The copy is written by `perk_compiler::Build::run` (and
/// `build_script`) into `$OUT_DIR`, so the built binary does not need the
/// file next to it.
///
/// ```ignore
/// let config = perk::config!().unwrap_or_else(|e| {
///     eprintln!("{e}");
///     std::process::exit(2);
/// });
/// let app = my_app::app().configure(&config);
/// ```
#[macro_export]
macro_rules! config {
    () => {
        $crate::Config::runtime(
            ::core::include_str!(::core::concat!(::core::env!("OUT_DIR"), "/perk.toml")),
            ::core::concat!(::core::env!("CARGO_MANIFEST_DIR"), "/perk.toml"),
        )
    };
}

/// Re-exports used by generated code, so applications need not depend on them.
#[doc(hidden)]
pub mod __private {
    pub use serde;
    pub use serde_json;
    pub use tokio::try_join;
}
