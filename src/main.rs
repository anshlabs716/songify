//! Songify — a native, open-source Spotify desktop client for Linux.
//!
//! Entry point. Phase 1 boots the GTK application shell only; navigation,
//! playback and the Spotify client arrive in later phases.

// Phase 1 lays down the full model/error surface ahead of the phases that
// consume it, so nothing outside `models` references it yet. This allow
// keeps `clippy` output meaningful instead of drowning in dead-code noise.
#![allow(dead_code)]

mod error;
mod models;

use gtk4::prelude::*;
use libadwaita::prelude::*;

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

/// Build the Phase 1 application shell.
///
/// Phase 1 deliberately stops at a working window: this proves the
/// GTK4 + Libadwaita toolchain links and runs before any UI is layered on.
fn build_ui(app: &libadwaita::Application) {
    let window = libadwaita::ApplicationWindow::builder()
        .application(app)
        .title("Songify")
        .default_width(1100)
        .default_height(720)
        .build();

    // AdwToolbarView: header + content, the standard Libadwaita page frame.
    let toolbar_view = libadwaita::ToolbarView::new();

    let header = libadwaita::HeaderBar::new();
    header.set_title_widget(Some(&gtk4::Label::new(Some("Songify"))));
    toolbar_view.add_top_bar(&header);

    // Phase 1 content: an empty-state page confirming the shell booted.
    // Phase 2 replaces this with the sidebar + Home navigation.
    let status = gtk4::Label::new(Some(
        "Songify\n\nPhase 1: application shell ready.\n\
         Spotify sign-in, Home and playback arrive in later phases.",
    ));
    status.set_justify(gtk4::Justification::Center);
    status.add_css_class("dim-label");

    let clamp = libadwaita::Clamp::new();
    clamp.set_child(Some(&status));

    let page = gtk4::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&clamp)
        .build();
    toolbar_view.set_content(Some(&page));

    window.set_content(Some(&toolbar_view));
    window.present();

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
