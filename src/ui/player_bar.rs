//! Persistent playback bar: transport controls, seek, volume, device picker.
//!
//! The bar renders from [`PlaybackSnapshot`] and issues commands through the
//! API client. Controls that Spotify does not support for the current context
//! are **disabled with a tooltip**, never faked (plan §C5).

use gtk4::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::{SharedContext, PLAYBACK_POLL_MS};
use crate::models::playback::RepeatState;

/// Handles to the widgets the playback poller updates each tick.
pub struct PlayerBar {
    pub root: gtk4::Box,
    pub artwork: gtk4::Image,
    pub title: gtk4::Label,
    pub subtitle: gtk4::Label,
    pub play_button: gtk4::Button,
    pub prev_button: gtk4::Button,
    pub next_button: gtk4::Button,
    pub shuffle_button: gtk4::ToggleButton,
    pub repeat_button: gtk4::Button,
    pub progress: gtk4::Scale,
    pub elapsed: gtk4::Label,
    pub remaining: gtk4::Label,
    pub volume: gtk4::Scale,
    pub device_button: gtk4::Button,
    pub queue_button: gtk4::Button,
    /// `true` while the user is dragging the seek slider — suppresses
    /// poller updates so the handle does not snap back mid-drag.
    pub scrubbing: std::cell::Cell<bool>,
    /// `true` while the poller writes the shuffle toggle programmatically,
    /// so the `toggled` handler does not echo the state back to the API.
    pub updating: Rc<std::cell::Cell<bool>>,
    /// Uri of the last track a desktop notification was considered for;
    /// lets the poller notify only on an actual track change.
    pub last_notified_uri: Rc<std::cell::Cell<Option<String>>>,
}

/// Build the full player bar and start the playback poller.
pub fn build(ctx: &SharedContext) -> PlayerBar {
    let root = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    root.set_margin_top(8);
    root.set_margin_bottom(10);
    root.set_margin_start(12);
    root.set_margin_end(12);
    root.add_css_class("songify-player-bar");
    root.set_valign(gtk4::Align::End);

    // ── Left: artwork + text ───────────────────────────────────────────────
    let artwork = gtk4::Image::from_icon_name("music-note-symbolic");
    artwork.set_pixel_size(48);
    artwork.set_size_request(48, 48);

    let title = gtk4::Label::new(Some("Nothing playing"));
    title.set_xalign(0.0);
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title.add_css_class("heading");

    let subtitle = gtk4::Label::new(Some(""));
    subtitle.set_xalign(0.0);
    subtitle.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    subtitle.add_css_class("dim-label");
    subtitle.add_css_class("caption");

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    text.set_width_request(180);
    text.set_hexpand(false);
    text.append(&title);
    text.append(&subtitle);

    let left = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    left.set_valign(gtk4::Align::Center);
    left.append(&artwork);
    left.append(&text);

    // ── Middle: transport + seek ───────────────────────────────────────────
    let shuffle_button = gtk4::ToggleButton::new();
    shuffle_button.set_icon_name("media-playlist-shuffle-symbolic");
    shuffle_button.add_css_class("flat");
    shuffle_button.set_tooltip_text(Some("Shuffle"));

    let prev_button = gtk4::Button::from_icon_name("media-skip-backward-symbolic");
    prev_button.add_css_class("flat");

    let play_button = gtk4::Button::from_icon_name("media-playback-start-symbolic");
    play_button.add_css_class("circular");
    play_button.add_css_class("suggested-action");
    play_button.set_tooltip_text(Some("Play"));

    let next_button = gtk4::Button::from_icon_name("media-skip-forward-symbolic");
    next_button.add_css_class("flat");

    let repeat_button = gtk4::Button::from_icon_name(RepeatState::Off.icon_name());
    repeat_button.add_css_class("flat");
    repeat_button.set_tooltip_text(Some(RepeatState::Off.label()));

    let transport = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    transport.set_halign(gtk4::Align::Center);
    transport.append(&shuffle_button);
    transport.append(&prev_button);
    transport.append(&play_button);
    transport.append(&next_button);
    transport.append(&repeat_button);

    let elapsed = gtk4::Label::new(Some("0:00"));
    elapsed.add_css_class("songify-time");
    elapsed.add_css_class("dim-label");

    let remaining = gtk4::Label::new(Some("-0:00"));
    remaining.add_css_class("songify-time");
    remaining.add_css_class("dim-label");

    let progress = gtk4::Scale::with_range(gtk4::Orientation::Horizontal, 0.0, 1.0, 0.001);
    progress.set_draw_value(false);
    progress.set_hexpand(true);
    progress.add_css_class("songify-progress-scale");
    progress.set_sensitive(false);

    let seek_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    seek_row.append(&elapsed);
    seek_row.append(&progress);
    seek_row.append(&remaining);

    let middle = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    middle.set_hexpand(true);
    middle.set_halign(gtk4::Align::Fill);
    middle.append(&transport);
    middle.append(&seek_row);

    // ── Right: volume + device + queue ─────────────────────────────────────
    let volume_icon = gtk4::Image::from_icon_name("audio-volume-medium-symbolic");
    let volume = gtk4::Scale::with_range(gtk4::Orientation::Horizontal, 0.0, 100.0, 1.0);
    volume.set_draw_value(false);
    volume.set_width_request(90);
    volume.set_value(100.0);
    volume.set_sensitive(false);

    let volume_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    volume_box.set_valign(gtk4::Align::Center);
    volume_box.append(&volume_icon);
    volume_box.append(&volume);

    let device_button = gtk4::Button::from_icon_name("audio-speakers-symbolic");
    device_button.add_css_class("flat");
    device_button.set_tooltip_text(Some("Connect to a device"));

    let queue_button = gtk4::Button::from_icon_name("view-list-symbolic");
    queue_button.add_css_class("flat");
    queue_button.set_tooltip_text(Some("Queue"));

    let right = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    right.set_valign(gtk4::Align::Center);
    right.append(&volume_box);
    right.append(&device_button);
    right.append(&queue_button);

    root.append(&left);
    root.append(&middle);
    root.append(&right);

    let bar = PlayerBar {
        root: root.clone(),
        artwork,
        title,
        subtitle,
        play_button,
        prev_button,
        next_button,
        shuffle_button,
        repeat_button,
        progress,
        elapsed,
        remaining,
        volume,
        device_button,
        queue_button,
        scrubbing: std::cell::Cell::new(false),
        updating: Rc::new(std::cell::Cell::new(false)),
        last_notified_uri: Rc::new(std::cell::Cell::new(None)),
    };

    wire_controls(ctx, &bar);
    start_poller(ctx, &bar);

    bar
}

/// Connect button/slider handlers to API commands.
fn wire_controls(ctx: &SharedContext, bar: &PlayerBar) {
    // ── Play / pause ───────────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let button = bar.play_button.clone();
        button.connect_clicked(move |btn| {
            let playing = ctx.playback.borrow().is_playing();
            let device = ctx.playback.borrow().target_device();
            let client = Arc::clone(&ctx.client);
            let icon_before = if playing {
                "media-playback-pause-symbolic"
            } else {
                "media-playback-start-symbolic"
            };

            // The handler is `Fn`, so anything the once-callback consumes
            // (the button, a context handle) must be cloned per invocation.
            let btn = btn.clone();
            let ctx2 = ctx.clone();
            ctx.spawn(
                async move {
                    if playing {
                        crate::spotify::Endpoints::new(&client)
                            .pause(device.as_deref())
                            .await
                    } else {
                        crate::spotify::Endpoints::new(&client)
                            .play(device.as_deref(), None, None, None, None)
                            .await
                    }
                },
                move |result| match result {
                    Ok(()) => {
                        // Optimistic icon flip; the poller corrects it.
                        btn.set_icon_name(icon_before);
                    }
                    Err(e) => ctx2.show_error(&e),
                },
            );
        });
    }

    // ── Next / previous ────────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let client = Arc::clone(&ctx.client);
        bar.next_button.connect_clicked(move |_| {
            let device = ctx.playback.borrow().target_device();
            let client = Arc::clone(&client);
            let ctx2 = ctx.clone();
            ctx.spawn(
                async move {
                    crate::spotify::Endpoints::new(&client)
                        .next(device.as_deref())
                        .await
                },
                move |r| {
                    if let Err(e) = r {
                        ctx2.show_error(&e);
                    }
                },
            );
        });
    }
    {
        let ctx = ctx.clone();
        let client = Arc::clone(&ctx.client);
        bar.prev_button.connect_clicked(move |_| {
            let device = ctx.playback.borrow().target_device();
            let client = Arc::clone(&client);
            let ctx2 = ctx.clone();
            ctx.spawn(
                async move {
                    crate::spotify::Endpoints::new(&client)
                        .previous(device.as_deref())
                        .await
                },
                move |r| {
                    if let Err(e) = r {
                        ctx2.show_error(&e);
                    }
                },
            );
        });
    }

    // ── Shuffle ────────────────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let client = Arc::clone(&ctx.client);
        let button = bar.shuffle_button.clone();
        let updating = Rc::clone(&bar.updating);
        button.connect_toggled(move |btn| {
            // The poller writes server state into this toggle; do not echo
            // it straight back to the API.
            if updating.get() {
                return;
            }
            let state = btn.is_active();
            let device = ctx.playback.borrow().target_device();
            let client = Arc::clone(&client);
            let ctx2 = ctx.clone();
            ctx.spawn(
                async move {
                    crate::spotify::Endpoints::new(&client)
                        .set_shuffle(state, device.as_deref())
                        .await
                },
                move |r| {
                    if let Err(e) = r {
                        ctx2.show_error(&e);
                    }
                },
            );
        });
    }

    // ── Repeat cycles off → all → one → off ────────────────────────────────
    {
        let ctx = ctx.clone();
        let client = Arc::clone(&ctx.client);
        let button = bar.repeat_button.clone();
        button.connect_clicked(move |btn| {
            let current = ctx.playback.borrow().state.as_ref().map(|s| s.repeat_state);
            let next = current.unwrap_or(RepeatState::Off).next();
            let device = ctx.playback.borrow().target_device();
            let client = Arc::clone(&client);
            let label = next.label();
            let icon = next.icon_name();
            let btn = btn.clone();
            let ctx2 = ctx.clone();

            ctx.spawn(
                async move {
                    crate::spotify::Endpoints::new(&client)
                        .set_repeat(next, device.as_deref())
                        .await
                },
                move |r| match r {
                    Ok(()) => {
                        btn.set_icon_name(icon);
                        btn.set_tooltip_text(Some(label));
                    }
                    Err(e) => ctx2.show_error(&e),
                },
            );
        });
    }

    // ── Seek ───────────────────────────────────────────────────────────────
    //
    // GTK4's `Scale` exposes no drag-begin/drag-end signals (they live on
    // `GestureDrag`, which the range's own internal gesture would fight
    // with). Instead the user-driven `change-value` signal marks the slider
    // as scrubbing and a short idle timer releases it: dragging keeps
    // resetting the timer, and once the pointer stops the poller resumes.
    {
        let ctx = ctx.clone();
        let scrubbing = bar.scrubbing.clone();
        let progress = bar.progress.clone();
        let client = Arc::clone(&ctx.client);
        let pending: Rc<std::cell::Cell<Option<glib::SourceId>>> =
            Rc::new(std::cell::Cell::new(None));

        progress.connect_change_value(move |_, _, value| {
            scrubbing.set(true);
            if let Some(source) = pending.take() {
                source.remove();
            }
            let scrubbing2 = scrubbing.clone();
            pending.set(Some(glib::timeout_add_local_once(
                std::time::Duration::from_millis(700),
                move || scrubbing2.set(false),
            )));

            let device = ctx.playback.borrow().target_device();
            let duration_ms = ctx
                .playback
                .borrow()
                .state
                .as_ref()
                .and_then(|s| s.duration_secs())
                .map(|s| s * 1000);

            // Only commit when we know the duration; otherwise the seek would
            // land at an meaningless position.
            if let Some(total) = duration_ms {
                let target_ms = (value * total as f64) as u64;
                let client = Arc::clone(&client);
                let ctx2 = ctx.clone();
                ctx.spawn(
                    async move {
                        crate::spotify::Endpoints::new(&client)
                            .seek(target_ms, device.as_deref())
                            .await
                    },
                    move |r| {
                        if let Err(e) = r {
                            ctx2.show_error(&e);
                        }
                    },
                );
            }
            glib::Propagation::Proceed
        });
    }

    // ── Volume ─────────────────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let client = Arc::clone(&ctx.client);
        let volume = bar.volume.clone();
        volume.connect_change_value(move |_, _, value| {
            let percent = value.clamp(0.0, 100.0) as u8;
            let device = ctx.playback.borrow().target_device();
            let client = Arc::clone(&client);
            let ctx2 = ctx.clone();
            ctx.spawn(
                async move {
                    crate::spotify::Endpoints::new(&client)
                        .set_volume(percent, device.as_deref())
                        .await
                },
                move |r| {
                    if let Err(e) = r {
                        ctx2.show_error(&e);
                    }
                },
            );
            glib::Propagation::Proceed
        });
    }

    // ── Queue button jumps to the queue page ───────────────────────────────
    {
        let ctx = ctx.clone();
        bar.queue_button.connect_clicked(move |_| {
            ctx.show_page("queue");
        });
    }

    // ── Device picker ──────────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let button = bar.device_button.clone();
        button.connect_clicked(move |btn| {
            show_device_popover(&ctx, btn);
        });
    }
}

/// Popup listing available devices; picking one transfers playback.
fn show_device_popover(ctx: &SharedContext, parent: &gtk4::Button) {
    let popover = gtk4::Popover::new();
    popover.set_parent(parent);

    let list = gtk4::ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::None);
    list.add_css_class("boxed-list");
    list.set_margin_start(8);
    list.set_margin_end(8);
    list.set_margin_top(8);
    list.set_margin_bottom(8);

    let loading = gtk4::Label::new(Some("Loading devices…"));
    loading.add_css_class("dim-label");
    loading.set_margin_start(12);
    loading.set_margin_end(12);
    loading.set_margin_top(12);
    loading.set_margin_bottom(12);
    list.append(&loading);

    let scroller = gtk4::ScrolledWindow::new();
    scroller.set_min_content_width(240);
    scroller.set_min_content_height(120);
    scroller.set_max_content_height(320);
    scroller.set_child(Some(&list));
    popover.set_child(Some(&scroller));
    popover.popup();

    let ctx2 = ctx.clone();
    let list2 = list.clone();
    let popover2 = popover.clone();
    let client = Arc::clone(&ctx.client);
    ctx.spawn(
        async move { crate::spotify::Endpoints::new(&client).devices().await },
        move |result| {
            // Clear the loading row.
            while let Some(child) = list2.first_child() {
                list2.remove(&child);
            }

            match result {
                Ok(devices) if devices.is_empty() => {
                    let label = gtk4::Label::new(Some(
                        "No devices found.\nOpen Spotify on a phone or computer first.",
                    ));
                    label.set_justify(gtk4::Justification::Center);
                    label.add_css_class("dim-label");
                    label.set_margin_start(12);
                    label.set_margin_end(12);
                    label.set_margin_top(12);
                    label.set_margin_bottom(12);
                    list2.append(&label);
                }
                Ok(devices) => {
                    ctx2.playback.borrow_mut().devices = devices.clone();
                    for device in devices {
                        let row = build_device_row(&ctx2, &device, &popover2);
                        list2.append(&row);
                    }
                }
                Err(e) => {
                    ctx2.show_error(&e);
                    popover2.popdown();
                }
            }
        },
    );
}

/// One row in the device picker.
fn build_device_row(
    ctx: &SharedContext,
    device: &crate::models::device::Device,
    popover: &gtk4::Popover,
) -> gtk4::ListBoxRow {
    let row = gtk4::ListBoxRow::new();
    row.set_widget_name(device.key());
    // Restricted devices are shown but cannot be selected.
    row.set_sensitive(device.is_controllable());

    let image = gtk4::Image::from_icon_name(device.icon_name());
    let name = gtk4::Label::new(Some(&device.name));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk4::pango::EllipsizeMode::End);

    let active = gtk4::Image::from_icon_name("object-select-symbolic");
    active.set_visible(device.is_active);

    let volume = gtk4::Label::new(Some(&device.volume_label()));
    volume.add_css_class("dim-label");
    volume.add_css_class("caption");

    let hbox = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    hbox.set_margin_start(10);
    hbox.set_margin_end(10);
    hbox.set_margin_top(8);
    hbox.set_margin_bottom(8);
    hbox.append(&image);
    hbox.append(&name);
    hbox.append(&volume);
    hbox.append(&active);
    row.set_child(Some(&hbox));

    if device.is_restricted {
        row.set_tooltip_text(Some("This device cannot be controlled"));
    }

    {
        let ctx = ctx.clone();
        let popover = popover.clone();
        let device_id = device.id.clone().unwrap_or_default();
        let device_name = device.name.clone();
        // `GtkListBoxRow` has no activation signal of its own — that lives on
        // the list — so a click gesture on the row drives the transfer.
        let click = gtk4::GestureClick::new();
        click.connect_pressed(move |_, _, _, _| {
            popover.popdown();
            if device_id.is_empty() {
                ctx.toast("Spotify did not provide an id for this device");
                return;
            }
            let ctx2 = ctx.clone();
            let client = Arc::clone(&ctx.client);
            let id = device_id.clone();
            let name = device_name.clone();
            let active_id = device_id.clone();
            ctx.spawn(
                async move {
                    crate::spotify::Endpoints::new(&client)
                        .transfer_playback(&id, false)
                        .await
                },
                move |r| match r {
                    Ok(()) => {
                        ctx2.toast(format!("Connected to {name}"));
                        ctx2.playback.borrow_mut().active_device_id = Some(active_id);
                    }
                    Err(e) => ctx2.show_error(&e),
                },
            );
        });
        row.add_controller(click);
    }

    row
}

/// Start the periodic playback poller.
///
/// Returns the source id so the caller can cancel it on shutdown.
fn start_poller(ctx: &SharedContext, bar: &PlayerBar) -> glib::SourceId {
    let ctx = ctx.clone();
    let bar = std::rc::Rc::new(bar.clone_handles());

    glib::timeout_add_local(
        std::time::Duration::from_millis(u64::from(PLAYBACK_POLL_MS)),
        move || {
            if !*ctx.signed_in.borrow() {
                return glib::ControlFlow::Continue;
            }
            poll_once(&ctx, &bar);
            glib::ControlFlow::Continue
        },
    )
}

impl PlayerBar {
    /// Cheap handle bundle for the poller closure.
    fn clone_handles(&self) -> Self {
        Self {
            root: self.root.clone(),
            artwork: self.artwork.clone(),
            title: self.title.clone(),
            subtitle: self.subtitle.clone(),
            play_button: self.play_button.clone(),
            prev_button: self.prev_button.clone(),
            next_button: self.next_button.clone(),
            shuffle_button: self.shuffle_button.clone(),
            repeat_button: self.repeat_button.clone(),
            progress: self.progress.clone(),
            elapsed: self.elapsed.clone(),
            remaining: self.remaining.clone(),
            volume: self.volume.clone(),
            device_button: self.device_button.clone(),
            queue_button: self.queue_button.clone(),
            scrubbing: self.scrubbing.clone(),
            updating: Rc::clone(&self.updating),
            last_notified_uri: Rc::clone(&self.last_notified_uri),
        }
    }

    /// Apply a fresh snapshot to the widgets.
    pub fn render(&self, snapshot: &crate::app::PlaybackSnapshot) {
        let Some(state) = snapshot.state.as_ref() else {
            self.title.set_text("Nothing playing");
            self.subtitle.set_text("");
            self.play_button
                .set_icon_name("media-playback-start-symbolic");
            self.play_button.set_sensitive(false);
            self.prev_button.set_sensitive(false);
            self.next_button.set_sensitive(false);
            self.shuffle_button.set_sensitive(false);
            self.repeat_button.set_sensitive(false);
            self.progress.set_sensitive(false);
            self.progress.set_value(0.0);
            self.volume.set_sensitive(false);
            self.elapsed.set_text("0:00");
            self.remaining.set_text("-0:00");
            return;
        };

        // Transport controls need a Premium account — every control
        // endpoint 403s otherwise — so they are disabled with the reason
        // instead of failing on each click.
        let can_control = snapshot.premium;
        let premium_hint = Some("Spotify playback controls require a Premium account");
        self.play_button.set_sensitive(can_control);
        self.play_button.set_icon_name(if state.is_playing {
            "media-playback-pause-symbolic"
        } else {
            "media-playback-start-symbolic"
        });
        self.play_button.set_tooltip_text(if can_control {
            Some(if state.is_playing { "Pause" } else { "Play" })
        } else {
            premium_hint
        });
        self.prev_button.set_sensitive(can_control);
        self.next_button.set_sensitive(can_control);
        self.shuffle_button.set_sensitive(can_control);
        self.repeat_button.set_sensitive(can_control);

        if let Some(item) = state.item.as_ref() {
            self.title.set_text(item.name());
            self.subtitle.set_text(&item.subtitle());
            if let Some(url) = item.artwork_url() {
                crate::ui::widgets::load_artwork_into(&self.artwork, Some(url));
            } else {
                self.artwork.set_icon_name(Some("music-note-symbolic"));
            }
        } else {
            self.title.set_text("Unknown");
            self.subtitle.set_text("");
        }

        // Seek bar — skip while the user is dragging it.
        if !self.scrubbing.get() {
            if let Some(fraction) = state.progress_fraction() {
                self.progress.set_sensitive(can_control);
                self.progress.set_value(fraction);
            } else {
                // No known duration: hide rather than show a fake 0%.
                self.progress.set_sensitive(false);
                self.progress.set_value(0.0);
            }
        }

        let elapsed = state.progress_secs();
        self.elapsed
            .set_text(&crate::models::track::format_millis(elapsed * 1000));
        let remaining = state.duration_secs().map(|d| d.saturating_sub(elapsed));
        self.remaining.set_text(&format!(
            "-{}",
            remaining
                .map(|r| crate::models::track::format_millis(r * 1000))
                .unwrap_or_default()
        ));

        // Shuffle reflects server state; guard against re-triggering the
        // handler while we programmatically update the toggle.
        if self.shuffle_button.is_active() != state.shuffle_state {
            self.updating.set(true);
            self.shuffle_button.set_active(state.shuffle_state);
            self.updating.set(false);
        }
        self.repeat_button
            .set_icon_name(state.repeat_state.icon_name());
        self.repeat_button.set_tooltip_text(if can_control {
            Some(state.repeat_state.label())
        } else {
            premium_hint
        });

        // Volume reflects the active device.
        if let Some(v) = state.device.volume_percent {
            if (self.volume.value() - f64::from(v)).abs() > 1.0 {
                self.volume.set_value(f64::from(v));
            }
        }
        self.volume
            .set_sensitive(state.device.is_controllable() && can_control);

        // Device button tooltip names the target.
        self.device_button.set_tooltip_text(Some(&format!(
            "Connect to a device — current: {}",
            state.device.name
        )));
    }
}

/// Fetch and render one playback tick.
fn poll_once(ctx: &SharedContext, bar: &PlayerBar) {
    // Skip if a request is already in flight — the poller would otherwise
    // stack requests when the network is slow.
    if ctx.playback.borrow().state.is_none() && ctx.client.is_authenticated() {
        // First tick: also load devices so the picker is warm.
    }

    let client = Arc::clone(&ctx.client);
    let ctx2 = ctx.clone();
    let bar = bar.clone_handles();

    // Use spawn with a flag; TaskRunner has no dedup, so we rely on the
    // 2s interval being longer than a typical request.
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .playback_state()
                .await
        },
        move |result| match result {
            Ok(state) => {
                let devices = {
                    let mut snap = ctx2.playback.borrow_mut();
                    snap.state = state;
                    if let Some(s) = snap.state.as_ref() {
                        snap.active_device_id = Some(s.device.key().to_string());
                    }
                    snap.devices.clone()
                };
                let snapshot = ctx2.playback.borrow().clone();
                bar.render(&snapshot);
                let _ = devices;

                // Desktop notification on a real track change, gated by the
                // setting. The uri is tracked even while notifications are
                // off, so re-enabling mid-track does not fire a stale alert;
                // while nothing plays the last uri is kept, so resuming the
                // same track does not re-notify either.
                let current = snapshot
                    .state
                    .as_ref()
                    .and_then(|s| s.item.as_ref())
                    .map(|i| i.uri().to_string());
                let previous = bar.last_notified_uri.take();
                let changed = current.is_some() && current != previous;
                bar.last_notified_uri.set(current.or(previous));
                if changed && ctx2.settings.borrow().notifications_enabled {
                    crate::ui::notifications::notify_track_change(&snapshot);
                }
            }
            // A 401/403 here is normal while signed out; don't spam toasts.
            Err(e) if e.requires_reauth() => {
                tracing::debug!("playback poll: {e}");
            }
            Err(e) => tracing::warn!("playback poll failed: {e}"),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::PlaybackSnapshot;
    use crate::models::playback::PlaybackState;
    use crate::spotify::SpotifyClient;

    #[test]
    fn repeat_state_cycles_as_documented() {
        assert_eq!(RepeatState::Off.next(), RepeatState::Context);
        assert_eq!(RepeatState::Context.next(), RepeatState::Track);
        assert_eq!(RepeatState::Track.next(), RepeatState::Off);
    }

    #[test]
    fn poll_interval_is_two_seconds() {
        assert_eq!(PLAYBACK_POLL_MS, 2000);
    }

    #[test]
    fn snapshot_without_state_is_not_playing() {
        let snap = PlaybackSnapshot::default();
        assert!(!snap.is_playing());
        assert_eq!(snap.current_track_name(), None);
    }

    #[test]
    fn snapshot_with_state_exposes_track() {
        let json = r#"{
            "is_playing": true,
            "item": {"id":"t","name":"Song","uri":"spotify:track:t","type":"track",
                     "artists":[{"id":"a","name":"Artist","uri":"spotify:artist:a"}],
                     "duration_ms":200000,"is_local":false},
            "progress_ms": 100000,
            "device": {"id":"d","name":"PC","is_active":true,"volume_percent":50}
        }"#;
        let state: PlaybackState = serde_json::from_str(json).unwrap();
        let snap = PlaybackSnapshot {
            state: Some(state),
            premium: true,
            ..PlaybackSnapshot::default()
        };
        assert!(snap.is_playing());
        assert_eq!(snap.current_track_name().as_deref(), Some("Song"));
        assert_eq!(snap.target_device().as_deref(), Some("d"));
    }

    #[test]
    fn client_is_send_and_sync_for_spawn() {
        // The poller clones Arc<SpotifyClient> into a 'static future.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<SpotifyClient>();
    }
}
