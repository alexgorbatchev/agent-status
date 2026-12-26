//! Shared contracts and explicit usage evidence for the agent-status pipeline.
pub mod focus;
#[cfg(feature = "local-focus")]
pub mod herdr;
#[cfg(feature = "local-focus")]
pub mod local_focus;
pub mod logging;
#[cfg(feature = "local-focus")]
pub mod machine;
pub mod models;
pub mod payload;
pub mod types;
pub mod usage;
