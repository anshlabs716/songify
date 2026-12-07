//! Spotify Web API client.
//!
//! Headless: this module never imports GTK. It is driven from the UI layer
//! through a [`crate::runtime::TaskRunner`] that marshals results back onto
//! the GLib main context.

pub mod client;
pub mod endpoints;

pub use client::{SharedClient, SpotifyClient};
pub use endpoints::Endpoints;
