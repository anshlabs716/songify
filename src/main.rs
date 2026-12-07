//! Songify — a native, open-source Spotify desktop client for Linux.
//!
//! Entry point. Phase 1 boots the GTK application shell only; navigation,
//! playback and the Spotify client arrive in later phases.

// Phase 1 lays down the full model/error surface ahead of the phases that
// consume it, so nothing outside `models` references it yet. This allow
// keeps `clippy` output meaningful instead of drowning in dead-code noise.
#![allow(dead_code)]

mod app;
mod auth;
mod error;
mod models;
mod runtime;
mod settings;
mod spotify;
mod ui;

use gtk4::prelude::*;

/// Application id — reverse-DNS, stable across releases.
const APP_ID: &str = "dev.anshlabs.Songify";

fn main() {
    init_logging();

    let app = libadwaita::Application::builder()
        .application_id(APP_ID)
        .build();

    app.connect_activate(build_ui);
    app.run();
}

/// Configure `tracing` from `RUST_LOG`, defaulting to `songify=info`.
fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("songify=info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

/// Build the application window and its shared context.
///
/// `ui::shell::build_window` is the composition root: it loads settings and
/// tokens, constructs every long-lived widget, populates the page stack, and
/// presents the window.
fn build_ui(app: &libadwaita::Application) {
    ui::install_css();
    let _ctx = ui::shell::build_window(app);
    tracing::info!("application shell built");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_id_is_stable_reverse_dns() {
        assert_eq!(APP_ID, "dev.anshlabs.Songify");
        assert!(APP_ID.contains('.'));
    }
}
