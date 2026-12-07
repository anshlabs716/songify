//! Songify UI modules.

pub mod login;
pub mod player_bar;
pub mod settings_page;
pub mod shell;
pub mod widgets;

pub mod detail;
pub mod devices;
pub mod home;
pub mod library;
pub mod list;
pub mod notifications;
pub mod queue_page;
pub mod search;

/// Application-wide stylesheet.
///
/// Deliberately small: Libadwaita supplies the design system, this only adds
/// the few Songify-specific touches (card grid, player bar separators).
pub const CSS: &str = r#"
.songify-hero {
    padding: 24px;
}

.songify-card {
    border-radius: 12px;
    background-color: alpha(@window_fg_color, 0.06);
    padding: 12px;
}

.songify-card:hover {
    background-color: alpha(@window_fg_color, 0.10);
}

.songify-player-bar {
    border-top: 1px solid alpha(@window_fg_color, 0.12);
    padding: 8px 12px;
}

.songify-progress-scale trough {
    min-height: 6px;
}

.songify-time {
    font-variant-numeric: tabular-nums;
    min-width: 44px;
}

.songify-queue-note {
    padding: 8px 12px;
}
"#;

/// Install the stylesheet on the default display.
///
/// Called once during startup, before any window is realized.
pub fn install_css() {
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(CSS);

    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    } else {
        tracing::warn!("no default display; stylesheet not installed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_declares_the_expected_classes() {
        for class in [
            ".songify-hero",
            ".songify-card",
            ".songify-player-bar",
            ".songify-progress-scale",
            ".songify-time",
        ] {
            assert!(CSS.contains(class), "missing CSS class {class}");
        }
    }

    #[test]
    fn css_is_valid_utf8_and_nonempty() {
        assert!(!CSS.trim().is_empty());
        assert!(CSS.contains('{') && CSS.contains('}'));
    }

    #[test]
    fn css_does_not_hardcode_colors() {
        // Design system colours must come from Libadwaita named colours so
        // light/dark themes both work.
        assert!(
            !CSS.contains("#fff") && !CSS.contains("#000"),
            "use @named colours, not literals"
        );
    }
}
