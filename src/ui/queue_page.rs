//! Queue — view the playback queue, re-queue items, and save it as a playlist.
//!
//! Two different "reorders" exist and this page keeps them apart (plan §3):
//!
//! * **Playlist item reorder** — supported via `PUT /playlists/{id}/items`.
//! * **Playback queue reorder/clear** — *no endpoint exists*. Those controls
//!   are rendered disabled with an explanation, never silently faked.

use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::SharedContext;
use crate::models::queue::{Queue, QueueCapability, QueueItem};
use crate::ui::list::PagedList;
use crate::ui::widgets;

pub fn build(ctx: &SharedContext) -> gtk4::Widget {
    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);

    let title = gtk4::Label::new(Some("Queue"));
    title.set_xalign(0.0);
    title.add_css_class("title-1");
    title.set_margin_start(12);
    title.set_margin_top(18);
    title.set_margin_bottom(6);
    outer.append(&title);

    // ── Honest limitation banner ──────────────────────────────────────────
    let banner = libadwaita::Banner::new(
        "Reordering and clearing the playback queue aren't available: the \
         Spotify Web API exposes no endpoint for them. You can still play \
         items, re-queue them, and save the queue as a playlist.",
    );
    banner.set_margin_start(12);
    banner.set_margin_end(12);
    banner.set_margin_bottom(4);
    outer.append(&banner);

    // ── Actions ───────────────────────────────────────────────────────────
    let refresh = gtk4::Button::with_label("Refresh");
    refresh.add_css_class("pill");

    let save = gtk4::Button::with_label("Save as playlist");
    save.add_css_class("pill");
    save.add_css_class("suggested-action");

    // Playback-queue reorder: no API exists, so the control is present but
    // disabled with the reason attached — visible, never pretended. The
    // reason comes from the capability model so UI and tests agree.
    let reorder_cap = QueueCapability::playback_queue_reorder();
    let reorder = gtk4::Button::with_label("Reorder");
    reorder.add_css_class("pill");
    reorder.set_sensitive(reorder_cap.is_supported());
    reorder.set_tooltip_text(Some(&format!(
        "Not supported: {}. Playlist items can be reordered instead.",
        reorder_cap.reason().unwrap_or("unsupported by the API")
    )));

    let clear_cap = QueueCapability::playback_queue_clear();
    let clear = gtk4::Button::with_label("Clear");
    clear.add_css_class("pill");
    clear.set_sensitive(clear_cap.is_supported());
    clear.set_tooltip_text(Some(&format!(
        "Not supported: {}.",
        clear_cap.reason().unwrap_or("unsupported by the API")
    )));

    let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    actions.set_margin_start(12);
    actions.set_margin_end(12);
    actions.set_margin_bottom(8);
    actions.append(&refresh);
    actions.append(&save);
    actions.append(&reorder);
    actions.append(&clear);
    outer.append(&actions);

    // ── Queue list ────────────────────────────────────────────────────────
    let paged = PagedList::new();
    outer.append(&paged.list);
    outer.append(&paged.status);
    outer.append(&paged.more);
    // Load-more never applies: `GET /me/player/queue` returns the whole
    // queue in one response.
    paged.more.set_visible(false);

    // ── Fetch ─────────────────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let paged = Rc::clone(&paged);
        refresh.connect_clicked(move |_| reload(&ctx, &paged));
    }

    if ctx.client.is_authenticated() {
        paged.show_status("Loading the queue…");
        reload(ctx, &paged);
    } else {
        // The sidebar reaches this page before sign-in; explain instead of
        // firing a request that can only 401.
        paged.show_status("Sign in to see your queue.");
    }

    // ── Save as playlist ──────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let paged = Rc::clone(&paged);
        save.connect_clicked(move |button| {
            prompt_save(&ctx, button, &paged);
        });
    }

    // Signing in later re-fetches the queue.
    {
        let paged_for_refresh = Rc::clone(&paged);
        ctx.refreshers.borrow_mut().insert(
            "queue".to_string(),
            Box::new(move |ctx| {
                paged_for_refresh.show_status("Loading the queue…");
                reload(ctx, &paged_for_refresh);
            }),
        );
    }

    outer.upcast()
}

/// Fetch the queue and render it.
fn reload(ctx: &SharedContext, paged: &Rc<PagedList>) {
    if paged.loading.get() {
        return;
    }
    paged.loading.set(true);

    let client = Arc::clone(&ctx.client);
    let paged = Rc::clone(paged);
    let ctx2 = ctx.clone();

    ctx.spawn(
        async move { crate::spotify::Endpoints::new(&client).queue().await },
        move |result| match result {
            Ok(queue) => {
                let rows = build_rows(&ctx2, &queue);
                let is_empty = queue.is_empty() && queue.currently_playing.is_none();
                paged.apply(rows, false, false);
                if is_empty {
                    paged.show_status("The queue is empty. Play something first.");
                }
            }
            Err(e) => paged.show_error(&e),
        },
    );
}

/// Build one row per queue entry.
///
/// The first entry is the now-playing item; the rest are "next up". Each row
/// carries a re-queue button (supported: `POST /me/player/queue`).
fn build_rows(ctx: &SharedContext, queue: &Queue) -> Vec<gtk4::ListBoxRow> {
    let mut rows = Vec::new();

    // Now playing, when Spotify reports one.
    if let Some(current) = queue.currently_playing.as_ref() {
        rows.push(make_row(ctx, current, 0, true));
    }

    for (index, item) in queue.queue.iter().enumerate() {
        // Positions are the index into `queue`, offset by the now-playing
        // entry so payloads stay stable across refreshes.
        let position = index + usize::from(queue.currently_playing.is_some());
        rows.push(make_row(ctx, item, position, false));
    }

    rows
}

/// Assemble a queue row with a trailing re-queue button.
fn make_row(
    ctx: &SharedContext,
    item: &QueueItem,
    position: usize,
    is_current: bool,
) -> gtk4::ListBoxRow {
    let artwork = widgets::artwork_image("music-note-symbolic", widgets::THUMB_SIZE);
    widgets::load_artwork_into(&artwork, item.artwork_url());

    let title = if is_current {
        format!("▶ {}", item.name())
    } else {
        item.name().to_string()
    };

    let trailing = gtk4::Button::from_icon_name("list-add-symbolic");
    trailing.add_css_class("flat");
    trailing.set_tooltip_text(Some("Add to the end of the queue"));
    trailing.set_sensitive(!is_current);

    let content = widgets::row_content(
        artwork.upcast(),
        &title,
        &item.subtitle(),
        Some(&trailing.clone().upcast()),
    );

    let payload = format!("queue:{position}:{}", item.uri());
    let row = widgets::make_row(&payload, content);

    {
        let ctx = ctx.clone();
        let uri = item.uri().to_string();
        let name = item.name().to_string();
        trailing.connect_clicked(move |_| re_queue(ctx.clone(), &uri, &name));
    }

    row
}

/// Append one item to the end of the queue.
fn re_queue(ctx: SharedContext, uri: &str, name: &str) {
    let device = ctx.playback.borrow().target_device();
    let client = Arc::clone(&ctx.client);
    let uri = uri.to_string();
    let name = name.to_string();
    let ctx2 = ctx.clone();

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .add_to_queue(&uri, device.as_deref())
                .await
        },
        move |result| match result {
            Ok(()) => ctx2.toast(format!("Added “{name}” to the queue")),
            Err(e) => ctx2.show_error(&e),
        },
    );
}

/// Ask for a playlist name, then compose the queue into a playlist.
///
/// There is no single endpoint for this, so it runs
/// `GET /me/player/queue` → `POST /users/{id}/playlists` →
/// `POST /playlists/{id}/items` (see `save_queue_as_playlist`).
fn prompt_save(ctx: &SharedContext, parent: &gtk4::Button, paged: &Rc<PagedList>) {
    let dialog = libadwaita::AlertDialog::new(
        Some("Save queue as playlist"),
        Some("Local files will be skipped — Spotify cannot store them in a playlist."),
    );

    let entry = libadwaita::EntryRow::new();
    entry.set_title("Playlist name");
    entry.set_text("Songify queue");
    dialog.set_extra_child(Some(&entry));
    dialog.set_close_response("cancel");
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("save", "Create");
    dialog.set_default_response(Some("save"));

    let ctx = ctx.clone();
    let paged = Rc::clone(paged);
    let dialog_ctx = ctx.clone();
    dialog.connect_response(None, move |dialog, response| {
        if response != "save" {
            dialog.close();
            return;
        }
        let name = entry.text().to_string();
        let name = name.trim().to_string();
        if name.is_empty() {
            dialog.close();
            return;
        }
        perform_save(&dialog_ctx, &name, &paged);
        dialog.close();
    });

    dialog.present(Some(parent));
}

/// Run the three-step queue → playlist composition.
fn perform_save(ctx: &SharedContext, name: &str, _paged: &Rc<PagedList>) {
    let client = Arc::clone(&ctx.client);
    let name = name.to_string();
    let ctx2 = ctx.clone();

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .save_queue_as_playlist(&name, Some("Saved from Songify"), false)
                .await
        },
        move |result| match result {
            Ok(report) => {
                let message = if report.skipped_local > 0 {
                    format!(
                        "Created “{}” with {} tracks ({} local files skipped)",
                        report.playlist_name, report.added, report.skipped_local
                    )
                } else {
                    format!(
                        "Created “{}” with {} tracks",
                        report.playlist_name, report.added
                    )
                };
                ctx2.toast(message);
            }
            Err(e) => ctx2.show_error(&e),
        },
    );
}

/// Shared state slot kept for future use (e.g. snapshot caching).
#[allow(dead_code)]
type QueueState = Rc<RefCell<Option<Queue>>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_reorder_is_reported_as_unsupported() {
        // The banner's claim must match the model's capability flag.
        assert!(!crate::models::queue::QueueCapability::playback_queue_reorder().is_supported());
        assert!(!crate::models::queue::QueueCapability::playback_queue_clear().is_supported());
        assert!(crate::models::queue::QueueCapability::playlist_item_reorder().is_supported());
    }

    #[test]
    fn unsupported_capability_carries_a_reason() {
        let capability = crate::models::queue::QueueCapability::playback_queue_reorder();
        assert!(
            capability.reason().is_some(),
            "must explain why it is disabled"
        );
    }

    #[test]
    fn queue_state_slot_defaults_to_empty() {
        let state: QueueState = Rc::new(RefCell::new(None));
        assert!(state.borrow().is_none());
    }
}
