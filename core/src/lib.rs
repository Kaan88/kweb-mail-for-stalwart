//! kweb-core: everything that talks to the Stalwart server or decides what the phone shows.
//! The Kotlin side calls [`ffi`] and renders what comes back; it never talks to the server.

pub mod actions;
#[cfg(target_os = "android")]
mod android;
pub mod assistant;
pub mod attention;
pub mod auth;
pub mod birthdays;
pub mod compose;
pub mod contacts;
pub mod crypto;
pub mod error;
pub mod ffi;
pub mod filters;
pub mod folders;
pub mod jmap;
pub mod labels;
pub mod model;
pub mod notices;
pub mod notify;
pub mod push;
pub mod reading;
pub mod secrets;
pub mod sender_check;
pub mod snippets;
pub mod store;
pub mod sync;
pub mod templates;
pub mod unsubscribe;
pub mod update;
pub mod webpush;

pub use error::{Error, Result};

uniffi::setup_scaffolding!();
