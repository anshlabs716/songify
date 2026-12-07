//! Desktop notifications for track changes.
//!
//! Sent through `gio::Notification`, which the session renders via the
//! desktop portal — no custom daemon integration and nothing outside the
//! GLib stack. The player bar calls this only when the track actually
//! changes and the `notifications_enabled` setting is on.

use crate::app::PlaybackSnapshot;
use gtk4::gio::prelude::ApplicationExt;

/// Show a "now playing" notification for the snapshot's current track.
///
/// No-op when nothing is playing or no `GApplication` is registered —
/// both unreachable from the player bar, but cheap to guard against.
pub fn notify_track_change(snapshot: &PlaybackSnapshot) {
    let Some(item) = snapshot.state.as_ref().and_then(|s| s.item.as_ref()) else {
        return;
    };
    let Some(app) = gtk4::gio::Application::default() else {
        tracing::debug!("no registered GApplication; skipping track notification");
        return;
    };

    let notification = gtk4::gio::Notification::new(item.name());
    notification.set_body(Some(&item.subtitle()));
    app.send_notification(None, &notification);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_playing_sends_nothing() {
        // Must return before touching GApplication — safe headless.
        notify_track_change(&PlaybackSnapshot::default());
    }
}
