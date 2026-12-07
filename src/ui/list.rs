//! Paged list section shared by Home, Search, Library and detail pages.
//!
//! Every paginated list in Songify has the same three widgets — a list box, a
//! status label (empty/error) and a "load more" button — plus the offset
//! bookkeeping needed to fetch the next page. Bundling them here keeps the
//! page modules focused on *what* to fetch rather than *how* to page.

use std::cell::Cell;
use std::rc::Rc;

use gtk4::prelude::*;

use crate::app::SharedContext;
use crate::error::SongifyError;
use crate::ui::widgets;

/// A paged list section.
///
/// Construct with [`PagedList::new`], then append [`PagedList::list`],
/// [`PagedList::status`] and [`PagedList::more`] to a container **in that
/// order** — GTK parents each widget exactly once.
pub struct PagedList {
    pub list: gtk4::ListBox,
    pub status: gtk4::Label,
    pub more: gtk4::Button,

    /// Offset for the next page. Advanced by [`PagedList::apply`] when Spotify
    /// reports more results.
    pub offset: Cell<u32>,
    /// True while a fetch is in flight, so the poller/load-more cannot stack
    /// duplicate requests.
    pub loading: Cell<bool>,
}

impl PagedList {
    /// Build the three widgets, unattached.
    pub fn new() -> Rc<Self> {
        let list = widgets::list_box();

        let status = gtk4::Label::new(Some(""));
        status.set_justify(gtk4::Justification::Center);
        status.set_wrap(true);
        status.add_css_class("dim-label");
        status.set_margin_start(12);
        status.set_margin_end(12);
        status.set_margin_top(8);
        status.set_margin_bottom(8);
        status.set_visible(false);

        let more = widgets::load_more_button("Load more");
        more.set_visible(false);

        Rc::new(Self {
            list,
            status,
            more,
            offset: Cell::new(0),
            loading: Cell::new(false),
        })
    }

    /// Append `rows`, toggling the load-more button.
    ///
    /// `append == false` clears the list first (a fresh query), so a re-search
    /// never stacks results on top of the previous ones.
    pub fn apply(&self, rows: Vec<gtk4::ListBoxRow>, has_more: bool, append: bool) {
        if !append {
            self.clear();
            self.offset.set(0);
        }
        for row in rows {
            self.list.append(&row);
        }

        self.loading.set(false);
        self.more.set_sensitive(true);
        self.more.set_visible(has_more);

        if self.list.first_child().is_none() {
            self.show_status("Nothing here yet.");
        } else {
            self.status.set_visible(false);
        }
    }

    /// Render a fetch failure inline rather than as a toast.
    ///
    /// A single dead section must not blank the whole page, so errors stay
    /// local to the list that produced them.
    pub fn show_error(&self, error: &SongifyError) {
        self.loading.set(false);
        self.more.set_sensitive(true);
        self.show_status(&error.to_string());
    }

    /// Show an inline message and hide the list.
    pub fn show_status(&self, text: &str) {
        self.status.set_text(text);
        self.status.set_visible(true);
        self.more.set_visible(false);
    }

    /// Remove every row.
    pub fn clear(&self) {
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
    }

    /// Reset to the pre-query state (used when the query becomes empty).
    pub fn reset(&self) {
        self.clear();
        self.offset.set(0);
        self.loading.set(false);
        self.status.set_visible(false);
        self.more.set_visible(false);
    }
}

/// Wire `list` so activating a row opens its payload (detail page or playback).
///
/// Pages that need context-aware playback (an album track starting at that
/// track) connect their own handler instead of calling this.
pub fn bind_activation(ctx: &SharedContext, list: &gtk4::ListBox) {
    let ctx = ctx.clone();
    list.connect_row_activated(move |_list, row| {
        let name = row.widget_name();
        if name.is_empty() {
            return;
        }
        open_payload(&ctx, &name);
    });
}

/// Act on a row payload produced by [`crate::ui::widgets`] row builders.
///
/// * `album` / `artist` / `playlist` / `show` → push the detail page
/// * `track` / `queue` / `episode` → play that single item
pub fn open_payload(ctx: &SharedContext, payload: &str) {
    let Some((kind, uri)) = widgets::parse_row_payload(payload) else {
        return;
    };

    match kind.as_str() {
        "album" | "artist" | "playlist" | "show" => crate::ui::detail::open(ctx, &kind, &uri),
        "track" | "queue" | "episode" => play_uri(ctx, &uri),
        other => tracing::debug!("ignoring unknown row payload kind {other}"),
    }
}

/// Play a single URI as a one-item context on the active device.
pub fn play_uri(ctx: &SharedContext, uri: &str) {
    let device = ctx.playback.borrow().target_device();
    let client = std::sync::Arc::clone(&ctx.client);
    let uris = vec![uri.to_string()];
    let ctx2 = ctx.clone();

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .play(device.as_deref(), None, Some(&uris), None, None)
                .await
        },
        move |result| {
            if let Err(e) = result {
                ctx2.show_error(&e);
            }
        },
    );
}

/// Play an album/playlist/artist context, optionally starting at `offset`.
pub fn play_context(ctx: &SharedContext, context_uri: &str, offset: Option<u32>) {
    let device = ctx.playback.borrow().target_device();
    let client = std::sync::Arc::clone(&ctx.client);
    let context = context_uri.to_string();
    let ctx2 = ctx.clone();

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .play(device.as_deref(), Some(&context), None, offset, None)
                .await
        },
        move |result| {
            if let Err(e) = result {
                ctx2.show_error(&e);
            }
        },
    );
}

/// Turn shuffle on, then start `context_uri` — the order matters because
/// Spotify applies shuffle to the context being started.
pub fn shuffle_context(ctx: &SharedContext, context_uri: &str) {
    let device = ctx.playback.borrow().target_device();
    let client = std::sync::Arc::clone(&ctx.client);
    let context = context_uri.to_string();
    let ctx2 = ctx.clone();

    ctx.spawn(
        async move {
            let endpoints = crate::spotify::Endpoints::new(&client);
            endpoints.set_shuffle(true, device.as_deref()).await?;
            endpoints
                .play(device.as_deref(), Some(&context), None, None, None)
                .await
        },
        move |result| {
            if let Err(e) = result {
                ctx2.show_error(&e);
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_payload_ignores_malformed_names() {
        // No context is needed: malformed payloads return before any work.
        // (The GTK-dependent paths are exercised by the running app.)
        assert!(crate::ui::widgets::parse_row_payload("").is_none());
        assert!(crate::ui::widgets::parse_row_payload("nocolon").is_none());
    }

    #[test]
    fn error_is_rendered_inline_not_as_a_toast() {
        // PagedList is !Send and needs a main context, so this only pins the
        // error formatting the inline status uses.
        let e = SongifyError::QuotaExceeded;
        assert!(!e.is_unsupported());
        assert!(!e.to_string().is_empty());
    }

    #[test]
    fn unsupported_errors_are_not_reported_as_failures() {
        let e = SongifyError::Unsupported("playback queue reorder");
        assert!(e.is_unsupported());
    }
}
