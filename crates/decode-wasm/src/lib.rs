//! tickwave's protocol decoding for the browser: the decode worker's module. A session binds a
//! sidecar's `[[decode]]` tables over a recording whose bytes the worker reads as a view needs
//! them, and answers what a view and its side panel ask (`session`). The worker fetches each
//! window's bytes ahead where it can (`Session::plan`), and holds what it read (`bytes`). A
//! persistence view's fold runs beside the sessions (`persist`).

pub mod bytes;
#[cfg(target_arch = "wasm32")]
mod external;
pub mod persist;
pub mod session;
#[cfg(target_arch = "wasm32")]
mod web;
