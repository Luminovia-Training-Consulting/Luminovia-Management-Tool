//! Academy exchange, export, public-ingress verification, and xAPI delivery library.

#[cfg(target_os = "linux")]
pub mod academy_exchange;
pub mod academy_export;
pub mod academy_public;
#[cfg(unix)]
pub mod xapi;
