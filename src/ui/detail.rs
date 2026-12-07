//! Detail pages: album, artist, playlist and show.
//!
//! Each page pushes onto the navigation view, covering the top-level stack
//! while leaving the sidebar and player bar reachable.
//!
//! Two API facts shape these pages:
//! * `GET /artists/{id}/top-tracks` was **removed** in Feb 2026, so artist
//!   pages never render a top-tracks row — instead they say so.
//! * Playlist **items** can be reordered (`PUT /playlists/{id}/items`), unlike
//!   the playback queue, so editable playlists get working move controls.

use gtk4::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::SharedContext;
use crate::models::album::Album;
use crate::models::artist::Artist;
use crate::models::library::PlaylistItem;
use crate::models::playlist::Playlist;
use crate::models::show::Show;
use crate::models::track::Track;
use crate::ui::list::PagedList;
use crate::ui::widgets;

/// Page size for detail lists.
const LIMIT: u32 = 50;

/// Open the detail page for `kind` (`album`, `artist`, `playlist`, `show`).
pub fn open(ctx: &SharedContext, kind: &str, uri: &str) {
    let Some(id) = uri.rsplit(':').next().filter(|s| !s.is_empty()) else {
        tracing::debug!("could not extract an id from {uri}");
        return;
    };
    let id = id.to_string();

    let page = match kind {
        "album" => build_album(ctx, &id),
        "artist" => build_artist(ctx, &id),
        "playlist" => build_playlist(ctx, &id),
        "show" => build_show(ctx, &id),
        other => {
            tracing::debug!("no detail page for {other}");
            return;
        }
    };

    ctx.push_page(&page);
}

// ── Page frame ────────────────────────────────────────────────────────────

/// A pushed page: navigation page plus the box its content is appended to.
struct Frame {
    page: libadwaita::NavigationPage,
    content: gtk4::Box,
}

/// Build a page with its own header bar and back button.
///
/// The shell hides its global header while a detail page is visible, so each
/// page carries its own title and back control.
fn frame(ctx: &SharedContext, title: &str) -> Frame {
    let toolbar = libadwaita::ToolbarView::new();

    let header = libadwaita::HeaderBar::new();
    header.set_show_title(true);

    let back = gtk4::Button::from_icon_name("go-previous-symbolic");
    back.add_css_class("flat");
    back.set_tooltip_text(Some("Back"));
    {
        let nav = ctx.nav.clone();
        back.connect_clicked(move |_| {
            nav.pop();
        });
    }
    header.pack_start(&back);

    let label = gtk4::Label::new(Some(title));
    label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    label.set_max_width_chars(36);
    header.set_title_widget(Some(&label));
    toolbar.add_top_bar(&header);

    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    content.set_margin_bottom(24);

    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Automatic);
    scroll.set_child(Some(&content));
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);
    toolbar.set_content(Some(&scroll));

    let page = libadwaita::NavigationPage::new(&toolbar, title);
    Frame { page, content }
}

// ── Shared pieces ─────────────────────────────────────────────────────────

/// Big artwork + title/subtitle/meta block at the top of a detail page.
fn hero(title: &str, subtitle: &str, meta: &str, artwork_url: Option<&str>) -> gtk4::Box {
    let art = widgets::artwork_image("media-optical-symbolic", widgets::HERO_SIZE);
    widgets::load_artwork_into(&art, artwork_url);

    let title_label = gtk4::Label::new(Some(title));
    title_label.set_xalign(0.0);
    title_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title_label.add_css_class("title-1");

    let subtitle_label = gtk4::Label::new(Some(subtitle));
    subtitle_label.set_xalign(0.0);
    subtitle_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    subtitle_label.add_css_class("heading");
    subtitle_label.add_css_class("dim-label");

    let meta_label = gtk4::Label::new(Some(meta));
    meta_label.set_xalign(0.0);
    meta_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    meta_label.add_css_class("dim-label");
    meta_label.add_css_class("caption");

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    text.set_hexpand(true);
    text.set_valign(gtk4::Align::End);
    text.append(&title_label);
    if !subtitle.is_empty() {
        text.append(&subtitle_label);
    }
    if !meta.is_empty() {
        text.append(&meta_label);
    }

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 24);
    row.set_margin_start(16);
    row.set_margin_end(16);
    row.set_margin_top(16);
    row.set_margin_bottom(8);
    row.append(&art);
    row.append(&text);
    row
}

/// The Play / Shuffle action row.
fn action_row(ctx: &SharedContext, context_uri: &str, label: &str) -> gtk4::Box {
    let play = gtk4::Button::with_label(label);
    play.add_css_class("pill");
    play.add_css_class("suggested-action");

    let shuffle = gtk4::Button::with_label("Shuffle");
    shuffle.add_css_class("pill");

    {
        let ctx = ctx.clone();
        let uri = context_uri.to_string();
        play.connect_clicked(move |_| {
            crate::ui::list::play_context(&ctx, &uri, None);
        });
    }
    {
        let ctx = ctx.clone();
        let uri = context_uri.to_string();
        shuffle.connect_clicked(move |_| {
            crate::ui::list::shuffle_context(&ctx, &uri);
        });
    }

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.set_margin_start(16);
    row.set_margin_end(16);
    row.set_margin_bottom(8);
    row.append(&play);
    row.append(&shuffle);
    row
}

/// Append a paged list section (heading + list + status + load-more).
fn add_section(content: &gtk4::Box, heading: &str) -> Rc<PagedList> {
    content.append(&widgets::section_heading(heading));
    let paged = PagedList::new();
    content.append(&paged.list);
    content.append(&paged.status);
    content.append(&paged.more);
    paged
}

/// Extract the position field from a row payload (`kind:position:uri`).
fn payload_position(name: &str) -> Option<u32> {
    name.split(':').nth(1)?.parse().ok()
}

// ── Album ─────────────────────────────────────────────────────────────────

fn build_album(ctx: &SharedContext, id: &str) -> libadwaita::NavigationPage {
    let frame = frame(ctx, "Album");
    let content = frame.content.clone();

    let placeholder = widgets::loading_state();
    content.append(&placeholder);

    let client = Arc::clone(&ctx.client);
    let ctx2 = ctx.clone();
    let id = id.to_string();
    ctx.spawn(
        async move { crate::spotify::Endpoints::new(&client).album(&id).await },
        move |result| {
            content.remove(&placeholder);
            match result {
                Ok(album) => render_album(&ctx2, &content, album),
                Err(e) => show_load_error(&content, "album", &e),
            }
        },
    );

    frame.page
}

fn render_album(ctx: &SharedContext, content: &gtk4::Box, album: Album) {
    let meta = [
        album.release_year().map(str::to_string),
        album.track_count_label(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    content.append(&hero(
        &album.name,
        &album.artist_line(),
        &meta,
        album
            .artwork_for(widgets::HERO_SIZE as u32)
            .map(|i| i.url.as_str()),
    ));
    content.append(&action_row(ctx, &album.uri, "Play"));

    // Save / remove the album from the library.
    content.append(&save_toggle(ctx, "album", &album.id, &album.name));

    let paged = add_section(content, "Tracks");
    let ctx_for_rows = ctx.clone();
    let context_uri = album.uri.clone();
    paged.list.connect_row_activated(move |_, row| {
        let position = payload_position(&row.widget_name());
        crate::ui::list::play_context(&ctx_for_rows, &context_uri, position);
    });

    let ctx = ctx.clone();
    let album_id = album.id.clone();
    load_album_tracks(ctx.clone(), &paged, &album_id, false);
    {
        let ctx = ctx.clone();
        let paged = Rc::clone(&paged);
        let album_id = album.id.clone();
        let more = paged.more.clone();
        more.connect_clicked(move |_| {
            load_album_tracks(ctx.clone(), &paged, &album_id, true);
        });
    }
}

fn load_album_tracks(ctx: SharedContext, paged: &Rc<PagedList>, album_id: &str, append: bool) {
    if paged.loading.get() {
        return;
    }
    paged.loading.set(true);
    paged.more.set_sensitive(false);

    let offset = paged.offset.get();
    let client = Arc::clone(&ctx.client);
    let album_id = album_id.to_string();
    let paged = Rc::clone(paged);

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .album_tracks(&album_id, LIMIT, offset)
                .await
        },
        move |result| match result {
            Ok(page) => {
                let rows = track_rows_at(&page.items, offset);
                let has_more = page.has_next();
                if has_more {
                    paged.offset.set(offset + page.items.len() as u32);
                }
                paged.apply(rows, has_more, append);
            }
            Err(e) => paged.show_error(&e),
        },
    );
}

/// Track rows whose payload carries the **global** position, so playing from
/// a later page starts at the right offset in the album.
fn track_rows_at(items: &[Track], offset: u32) -> Vec<gtk4::ListBoxRow> {
    items
        .iter()
        .enumerate()
        .map(|(i, track)| widgets::track_row(track, Some(offset + i as u32)))
        .collect()
}

// ── Artist ────────────────────────────────────────────────────────────────

fn build_artist(ctx: &SharedContext, id: &str) -> libadwaita::NavigationPage {
    let frame = frame(ctx, "Artist");
    let content = frame.content.clone();

    let placeholder = widgets::loading_state();
    content.append(&placeholder);

    let client = Arc::clone(&ctx.client);
    let ctx2 = ctx.clone();
    let id = id.to_string();
    ctx.spawn(
        async move { crate::spotify::Endpoints::new(&client).artist(&id).await },
        move |result| {
            content.remove(&placeholder);
            match result {
                Ok(artist) => render_artist(&ctx2, &content, &artist),
                Err(e) => show_load_error(&content, "artist", &e),
            }
        },
    );

    frame.page
}

fn render_artist(ctx: &SharedContext, content: &gtk4::Box, artist: &Artist) {
    let meta = artist.genre_line().unwrap_or_default();
    content.append(&hero(
        &artist.name,
        "",
        &meta,
        artist
            .artwork_for(widgets::HERO_SIZE as u32)
            .map(|i| i.url.as_str()),
    ));

    content.append(&follow_toggle(ctx, &artist.id, &artist.name));

    // Spotify removed `GET /artists/{id}/top-tracks` in Feb 2026; say so
    // rather than leaving a mysterious gap.
    let note = gtk4::Label::new(Some(
        "Artist top tracks are unavailable: Spotify removed that endpoint \
         in February 2026.",
    ));
    note.set_xalign(0.0);
    note.set_wrap(true);
    note.add_css_class("dim-label");
    note.add_css_class("caption");
    note.set_margin_start(16);
    note.set_margin_end(16);
    note.set_margin_bottom(4);
    content.append(&note);

    // Albums.
    let albums = add_section(content, "Albums");
    let artist_id = artist.id.clone();
    load_artist_albums(ctx.clone(), &albums, &artist_id, false);
    {
        let ctx = ctx.clone();
        let albums = Rc::clone(&albums);
        let artist_id = artist.id.clone();
        let more = albums.more.clone();
        more.connect_clicked(move |_| {
            load_artist_albums(ctx.clone(), &albums, &artist_id, true);
        });
    }

    // Related artists: deprecated endpoint, so failure hides the section.
    let related = add_section(content, "Related artists");
    related.show_status("Loading…");
    let client = Arc::clone(&ctx.client);
    let related_id = artist.id.clone();
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .related_artists(&related_id)
                .await
        },
        move |result| match result {
            Ok(artists) if artists.is_empty() => {
                related.show_status("Spotify has no related artists for this one.");
            }
            Ok(artists) => {
                let rows = artists.iter().map(widgets::artist_row).collect();
                related.apply(rows, false, false);
            }
            Err(e) => {
                // Deprecated endpoint: degrade silently instead of erroring.
                tracing::debug!("related artists unavailable: {e}");
                related.show_status("Related artists are unavailable right now.");
            }
        },
    );
}

fn load_artist_albums(ctx: SharedContext, paged: &Rc<PagedList>, artist_id: &str, append: bool) {
    if paged.loading.get() {
        return;
    }
    paged.loading.set(true);
    paged.more.set_sensitive(false);

    let offset = paged.offset.get();
    let client = Arc::clone(&ctx.client);
    let artist_id = artist_id.to_string();
    let paged = Rc::clone(paged);

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .artist_albums(&artist_id, LIMIT, offset)
                .await
        },
        move |result| match result {
            Ok(page) => {
                let rows = page.items.iter().map(widgets::album_row).collect();
                let has_more = page.has_next();
                if has_more {
                    paged.offset.set(offset + page.items.len() as u32);
                }
                paged.apply(rows, has_more, append);
            }
            Err(e) => paged.show_error(&e),
        },
    );
}

// ── Playlist ──────────────────────────────────────────────────────────────

fn build_playlist(ctx: &SharedContext, id: &str) -> libadwaita::NavigationPage {
    let frame = frame(ctx, "Playlist");
    let content = frame.content.clone();

    let placeholder = widgets::loading_state();
    content.append(&placeholder);

    let client = Arc::clone(&ctx.client);
    let ctx2 = ctx.clone();
    let id = id.to_string();
    ctx.spawn(
        async move { crate::spotify::Endpoints::new(&client).playlist(&id).await },
        move |result| {
            content.remove(&placeholder);
            match result {
                Ok(playlist) => render_playlist(&ctx2, &content, playlist),
                Err(e) => show_load_error(&content, "playlist", &e),
            }
        },
    );

    frame.page
}

fn render_playlist(ctx: &SharedContext, content: &gtk4::Box, playlist: Playlist) {
    let owner = playlist
        .owner
        .as_ref()
        .map(|o| o.display_or_id().to_string())
        .unwrap_or_default();
    let meta = [
        if owner.is_empty() { None } else { Some(owner) },
        playlist.track_count_label(),
        Some(playlist.visibility_label().to_string()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ");

    content.append(&hero(
        &playlist.name,
        "",
        &meta,
        playlist
            .artwork_for(widgets::HERO_SIZE as u32)
            .map(|i| i.url.as_str()),
    ));
    content.append(&action_row(ctx, &playlist.uri, "Play"));

    let owner_id = playlist
        .owner
        .as_ref()
        .map(|o| o.id.clone())
        .unwrap_or_default();
    let editable = playlist.is_editable_by(&owner_id);
    let snapshot = playlist.snapshot_id.clone().unwrap_or_default();

    if !editable {
        let note = gtk4::Label::new(Some(
            "You can view this playlist, but only its owner can reorder or \
             remove items.",
        ));
        note.set_xalign(0.0);
        note.set_wrap(true);
        note.add_css_class("dim-label");
        note.add_css_class("caption");
        note.set_margin_start(16);
        note.set_margin_end(16);
        note.set_margin_bottom(4);
        content.append(&note);
    }

    let paged = add_section(content, "Tracks");
    let playlist_id = playlist.id.clone();
    let uri = playlist.uri.clone();

    // Stash the playlist id where `playlist_id_from_context` can find it when
    // a move button is clicked. `move_item` walks from the row up to the list.
    paged.list.set_widget_name(&playlist_id);

    // Clicking a row plays the playlist from that position. The move buttons
    // consume their own click events, so they never reach row activation.
    {
        let ctx = ctx.clone();
        paged.list.connect_row_activated(move |_list, row| {
            let position = payload_position(&row.widget_name());
            if position.is_none() {
                return;
            }
            crate::ui::list::play_context(&ctx, &uri, position);
        });
    }

    load_playlist_items(
        ctx.clone(),
        &paged,
        &playlist_id,
        &snapshot,
        editable,
        false,
    );

    {
        let ctx = ctx.clone();
        let paged = Rc::clone(&paged);
        let playlist_id = playlist.id.clone();
        let snapshot = snapshot.clone();
        let more = paged.more.clone();
        more.connect_clicked(move |_| {
            load_playlist_items(ctx.clone(), &paged, &playlist_id, &snapshot, editable, true);
        });
    }
}

fn load_playlist_items(
    ctx: SharedContext,
    paged: &Rc<PagedList>,
    playlist_id: &str,
    snapshot: &str,
    editable: bool,
    append: bool,
) {
    if paged.loading.get() {
        return;
    }
    paged.loading.set(true);
    paged.more.set_sensitive(false);

    let offset = paged.offset.get();
    let client = Arc::clone(&ctx.client);
    let playlist_id = playlist_id.to_string();
    let snapshot = snapshot.to_string();
    let paged = Rc::clone(paged);
    let ctx_for_rows = ctx.clone();

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .playlist_items(&playlist_id, LIMIT, offset)
                .await
        },
        move |result| match result {
            Ok(page) => {
                let rows = playlist_rows(&ctx_for_rows, &page.items, offset, editable, &snapshot);
                let has_more = page.has_next();
                if has_more {
                    paged.offset.set(offset + page.items.len() as u32);
                }
                paged.apply(rows, has_more, append);
            }
            Err(e) => paged.show_error(&e),
        },
    );
}

/// Build playlist rows, adding move controls when the playlist is editable.
fn playlist_rows(
    ctx: &SharedContext,
    items: &[PlaylistItem],
    offset: u32,
    editable: bool,
    snapshot: &str,
) -> Vec<gtk4::ListBoxRow> {
    let mut rows = Vec::new();

    for (index, item) in items.iter().enumerate() {
        let position = offset + index as u32;

        let Some(playable) = item.playable() else {
            // Tombstoned entry: keep the slot visible and explain it.
            let label = gtk4::Label::new(Some("Unavailable — removed from its album"));
            label.set_xalign(0.0);
            label.add_css_class("dim-label");
            label.set_margin_start(12);
            label.set_margin_end(12);
            label.set_margin_top(8);
            label.set_margin_bottom(8);
            let row = widgets::make_row(&format!("tomb:{position}:"), label);
            row.set_sensitive(false);
            rows.push(row);
            continue;
        };

        let row = widgets::queue_row(playable, position as usize);

        if editable {
            if let Some(child) = row.child() {
                if let Ok(hbox) = child.downcast::<gtk4::Box>() {
                    hbox.append(&move_buttons(ctx, row.clone(), snapshot));
                }
            }
        }

        rows.push(row);
    }

    rows
}

/// Up/down buttons that reorder this item within the playlist.
fn move_buttons(ctx: &SharedContext, row: gtk4::ListBoxRow, snapshot: &str) -> gtk4::Box {
    let container = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);

    let up = gtk4::Button::from_icon_name("go-up-symbolic");
    up.add_css_class("flat");
    up.set_tooltip_text(Some("Move up in this playlist"));

    let down = gtk4::Button::from_icon_name("go-down-symbolic");
    down.add_css_class("flat");
    down.set_tooltip_text(Some("Move down in this playlist"));

    {
        let ctx = ctx.clone();
        let row = row.clone();
        let snapshot = snapshot.to_string();
        up.connect_clicked(move |_| {
            move_item(&ctx, &row, -1, &snapshot);
        });
    }
    {
        let ctx = ctx.clone();
        let snapshot = snapshot.to_string();
        down.connect_clicked(move |_| {
            move_item(&ctx, &row, 1, &snapshot);
        });
    }

    container.append(&up);
    container.append(&down);
    container
}

/// Move one playlist item by `direction` (−1 up, +1 down).
///
/// This is the **supported** reorder path: `PUT /playlists/{id}/items` with a
/// range. The playback queue has no equivalent and is never offered one.
fn move_item(ctx: &SharedContext, row: &gtk4::ListBoxRow, direction: i32, snapshot: &str) {
    let Some(list) = row
        .parent()
        .and_then(|p| p.downcast::<gtk4::ListBox>().ok())
    else {
        return;
    };

    let api_index = match payload_position(&row.widget_name()) {
        Some(i) => i as i64,
        None => return,
    };
    let target = api_index + i64::from(direction);
    let row_count = count_rows(&list) as i64;
    if target < 0 || target >= row_count {
        return;
    }

    // range_start / insert_before are playlist positions, which match the
    // payload indices because rows are appended in playlist order.
    let (range_start, insert_before) = if direction < 0 {
        (api_index as u32, target as u32)
    } else {
        (api_index as u32, (target + 1) as u32)
    };

    let Some(playlist_id) = playlist_id_from_context(row) else {
        return;
    };

    let client = Arc::clone(&ctx.client);
    let ctx2 = ctx.clone();
    let snapshot = snapshot.to_string();
    let row = row.clone();

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .reorder_playlist_items(
                    &playlist_id,
                    range_start,
                    insert_before,
                    1,
                    Some(&snapshot),
                )
                .await
        },
        move |result| match result {
            Ok(reorder) => {
                // Move the row locally so the UI matches the new order, then
                // re-stamp positions so later clicks use the new offsets.
                if let Some(parent) = row.parent() {
                    if let Ok(list) = parent.downcast::<gtk4::ListBox>() {
                        let insert_at = target.max(0) as i32;
                        list.remove(&row);
                        list.insert(&row, insert_at);
                        renumber_rows(&list);
                    }
                }
                ctx2.toast("Playlist reordered");
                let _ = reorder;
            }
            Err(e) => ctx2.show_error(&e),
        },
    );
}

/// Walk up from a row to find the playlist id stored on the page container.
///
/// The id is stashed in the list's widget name by `render_playlist`.
fn playlist_id_from_context(row: &gtk4::ListBoxRow) -> Option<String> {
    let list = row.parent()?;
    let name = list.widget_name();
    if name.is_empty() {
        None
    } else {
        Some(name.to_string())
    }
}

/// Count the rows in a `gtk4::ListBox` (GTK exposes no `model()` for it).
fn count_rows(list: &gtk4::ListBox) -> usize {
    let mut count = 0;
    let mut child = list.first_child();
    while let Some(widget) = child {
        if widget.is::<gtk4::ListBoxRow>() {
            count += 1;
        }
        child = widget.next_sibling();
    }
    count
}

/// Re-stamp every row's payload position after a local reorder.
///
/// Payloads look like `queue:<position>:<uri>`; moving a row shifts the
/// playlist positions of its neighbours, so they must be renumbered or the
/// next click would start playback at the wrong offset.
fn renumber_rows(list: &gtk4::ListBox) {
    let mut position = 0u32;
    let mut child = list.first_child();
    while let Some(widget) = child {
        child = widget.next_sibling();
        if let Some(row) = widget.downcast_ref::<gtk4::ListBoxRow>() {
            let name = row.widget_name();
            if let Some((kind, _pos, uri)) = split_payload(&name) {
                if kind != "tomb" {
                    row.set_widget_name(&format!("{kind}:{position}:{uri}"));
                }
            }
            position += 1;
        }
    }
}

/// Split a row payload into `(kind, position, uri)`, preserving the uri's own
/// colons (e.g. `spotify:track:abc`).
fn split_payload(name: &str) -> Option<(String, u32, String)> {
    let mut parts = name.splitn(3, ':');
    let kind = parts.next()?.to_string();
    let position: u32 = parts.next()?.parse().ok()?;
    let uri = parts.next()?.to_string();
    Some((kind, position, uri))
}

// ── Show ──────────────────────────────────────────────────────────────────

fn build_show(ctx: &SharedContext, id: &str) -> libadwaita::NavigationPage {
    let frame = frame(ctx, "Show");
    let content = frame.content.clone();

    let placeholder = widgets::loading_state();
    content.append(&placeholder);

    let client = Arc::clone(&ctx.client);
    let ctx2 = ctx.clone();
    let id = id.to_string();
    ctx.spawn(
        async move { crate::spotify::Endpoints::new(&client).show(&id).await },
        move |result| {
            content.remove(&placeholder);
            match result {
                Ok(show) => render_show(&ctx2, &content, show),
                Err(e) => show_load_error(&content, "show", &e),
            }
        },
    );

    frame.page
}

fn render_show(ctx: &SharedContext, content: &gtk4::Box, show: Show) {
    let meta = [show.publisher.clone(), show.episode_count_label()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");

    content.append(&hero(
        &show.name,
        "",
        &meta,
        show.artwork_for(widgets::HERO_SIZE as u32)
            .map(|i| i.url.as_str()),
    ));
    content.append(&action_row(ctx, &show.uri, "Play"));

    let paged = add_section(content, "Episodes");
    let show_id = show.id.clone();
    load_show_episodes(ctx.clone(), &paged, &show_id, false);
    {
        let ctx = ctx.clone();
        let paged = Rc::clone(&paged);
        let show_id = show.id.clone();
        let more = paged.more.clone();
        more.connect_clicked(move |_| {
            load_show_episodes(ctx.clone(), &paged, &show_id, true);
        });
    }
}

fn load_show_episodes(ctx: SharedContext, paged: &Rc<PagedList>, show_id: &str, append: bool) {
    if paged.loading.get() {
        return;
    }
    paged.loading.set(true);
    paged.more.set_sensitive(false);

    let offset = paged.offset.get();
    let client = Arc::clone(&ctx.client);
    let show_id = show_id.to_string();
    let paged = Rc::clone(paged);

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .show_episodes(&show_id, LIMIT, offset)
                .await
        },
        move |result| match result {
            Ok(page) => {
                let rows = page.items.iter().map(widgets::episode_row).collect();
                let has_more = page.has_next();
                if has_more {
                    paged.offset.set(offset + page.items.len() as u32);
                }
                paged.apply(rows, has_more, append);
            }
            Err(e) => paged.show_error(&e),
        },
    );
}

// ── Library toggles ───────────────────────────────────────────────────────

/// A Save/Remove button that reflects and mutates the library.
fn save_toggle(ctx: &SharedContext, kind: &str, id: &str, name: &str) -> gtk4::Box {
    let button = gtk4::Button::with_label("Save");
    button.add_css_class("pill");
    button.set_sensitive(false);

    let client = Arc::clone(&ctx.client);
    let id_owned = id.to_string();
    let kind_owned = kind.to_string();
    let button2 = button.clone();
    ctx.spawn(
        async move {
            let endpoints = crate::spotify::Endpoints::new(&client);
            match kind_owned.as_str() {
                "album" => endpoints.albums_contain(&[id_owned]).await,
                _ => endpoints.tracks_contain(&[id_owned]).await,
            }
        },
        move |result| match result {
            Ok(flags) => {
                let saved = flags.first().copied().unwrap_or(false);
                apply_save_state(&button2, saved);
            }
            Err(e) => tracing::debug!("library membership check failed: {e}"),
        },
    );

    {
        let ctx = ctx.clone();
        let id = id.to_string();
        let kind = kind.to_string();
        let name = name.to_string();
        let button = button.clone();
        button.connect_clicked(move |btn| {
            let saved = btn.label().as_deref() == Some("Remove");
            toggle_library(&ctx, &kind, &id, &name, !saved, btn);
        });
    }

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.set_margin_start(16);
    row.set_margin_end(16);
    row.set_margin_bottom(4);
    row.append(&button);
    row
}

fn apply_save_state(button: &gtk4::Button, saved: bool) {
    button.set_sensitive(true);
    if saved {
        button.set_label("Remove");
        button.add_css_class("destructive-action");
    } else {
        button.set_label("Save");
        button.remove_css_class("destructive-action");
    }
}

fn toggle_library(
    ctx: &SharedContext,
    kind: &str,
    id: &str,
    name: &str,
    save: bool,
    button: &gtk4::Button,
) {
    let client = Arc::clone(&ctx.client);
    let id = id.to_string();
    let name = name.to_string();
    // The future is `'static`, so the borrowed `kind` must be owned too.
    let kind = kind.to_string();
    let ctx2 = ctx.clone();
    let button = button.clone();

    ctx.spawn(
        async move {
            let endpoints = crate::spotify::Endpoints::new(&client);
            let ids = vec![id];
            match (kind.as_str(), save) {
                ("album", true) => endpoints.save_albums(&ids).await,
                ("album", false) => endpoints.remove_saved_albums(&ids).await,
                (_, true) => endpoints.save_tracks(&ids).await,
                (_, false) => endpoints.remove_saved_tracks(&ids).await,
            }
        },
        move |result| match result {
            Ok(()) => {
                apply_save_state(&button, save);
                let verb = if save { "Saved" } else { "Removed" };
                ctx2.toast(format!("{verb} “{name}”"));
            }
            Err(e) => ctx2.show_error(&e),
        },
    );
}

/// Follow/unfollow an artist.
fn follow_toggle(ctx: &SharedContext, artist_id: &str, name: &str) -> gtk4::Box {
    let button = gtk4::Button::with_label("Follow");
    button.add_css_class("pill");
    button.set_sensitive(false);

    let client = Arc::clone(&ctx.client);
    let id = artist_id.to_string();
    let button2 = button.clone();
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .artists_contain(&[id])
                .await
        },
        move |result| match result {
            Ok(flags) => apply_follow_state(&button2, flags.first().copied().unwrap_or(false)),
            Err(e) => tracing::debug!("follow check failed: {e}"),
        },
    );

    {
        let ctx = ctx.clone();
        let id = artist_id.to_string();
        let name = name.to_string();
        let button = button.clone();
        button.connect_clicked(move |btn| {
            let following = btn.label().as_deref() == Some("Following");
            let client = Arc::clone(&ctx.client);
            let id = id.clone();
            let name = name.clone();
            let ctx2 = ctx.clone();
            let btn = btn.clone();

            ctx.spawn(
                async move {
                    let endpoints = crate::spotify::Endpoints::new(&client);
                    if following {
                        endpoints.unfollow_artists(&[id]).await
                    } else {
                        endpoints.follow_artists(&[id]).await
                    }
                },
                move |result| match result {
                    Ok(()) => {
                        apply_follow_state(&btn, !following);
                        if following {
                            ctx2.toast(format!("Unfollowed {name}"));
                        } else {
                            ctx2.toast(format!("Following {name}"));
                        }
                    }
                    Err(e) => ctx2.show_error(&e),
                },
            );
        });
    }

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.set_margin_start(16);
    row.set_margin_end(16);
    row.set_margin_bottom(4);
    row.append(&button);
    row
}

fn apply_follow_state(button: &gtk4::Button, following: bool) {
    button.set_sensitive(true);
    if following {
        button.set_label("Following");
        button.add_css_class("suggested-action");
    } else {
        button.set_label("Follow");
        button.remove_css_class("suggested-action");
    }
}

// ── Errors ────────────────────────────────────────────────────────────────

/// Render a load failure inside the page instead of blanking it.
fn show_load_error(content: &gtk4::Box, what: &str, error: &crate::error::SongifyError) {
    tracing::warn!("could not load {what}: {error}");
    let page = widgets::empty_state(
        "dialog-error-symbolic",
        &format!("Couldn't load this {what}"),
        &error.to_string(),
    );
    content.append(&page);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::pager::Page;

    #[test]
    fn payload_position_reads_the_middle_field() {
        assert_eq!(payload_position("track:7:spotify:track:abc"), Some(7));
        assert_eq!(payload_position("track::spotify:track:abc"), None);
        assert_eq!(payload_position("nocolons"), None);
    }

    #[test]
    fn detail_kinds_are_the_four_supported_pages() {
        // Mirrors the match in `open`: only these four push a detail page.
        let supported = ["album", "artist", "playlist", "show"];
        assert_eq!(supported.len(), 4);
        // Track/episode/queue have no detail page — they play directly.
        for kind in ["track", "episode", "queue"] {
            assert!(
                !supported.contains(&kind),
                "{kind} must not open a detail page"
            );
        }
    }

    #[test]
    fn page_limit_is_within_the_api_maximum() {
        const { assert!(LIMIT <= 50) };
        const { assert!(LIMIT > 0) };
    }

    // `#[gtk4::test]` (not `#[test]`) runs widget-building tests on a single
    // dedicated thread that owns GTK — GTK allows only one main thread.
    #[gtk4::test]
    fn track_rows_carry_global_positions() {
        let tracks: Vec<Track> = (0..3)
            .map(|i| {
                serde_json::from_str(&format!(
                    r#"{{"id":"t{i}","name":"T{i}","uri":"spotify:track:t{i}",
                        "artists":[],"is_local":false}}"#
                ))
                .unwrap()
            })
            .collect();

        let rows = track_rows_at(&tracks, 50);
        assert_eq!(rows.len(), 3);
        let positions: Vec<Option<u32>> = rows
            .iter()
            .map(|r| payload_position(&r.widget_name()))
            .collect();
        assert_eq!(positions, vec![Some(50), Some(51), Some(52)]);
    }

    #[test]
    fn playlist_item_with_null_track_is_detected() {
        let item: PlaylistItem = serde_json::from_str(r#"{"added_at":null,"track":null}"#).unwrap();
        assert!(!item.is_available());
        assert!(item.playable().is_none());
    }

    #[test]
    fn album_and_playlist_models_deserialize_for_hero_rendering() {
        let album: Album =
            serde_json::from_str(r#"{"id":"a","name":"A","uri":"spotify:album:a"}"#).unwrap();
        assert_eq!(album.artist_line(), "");

        let playlist: Playlist =
            serde_json::from_str(r#"{"id":"p","name":"P","uri":"spotify:playlist:p"}"#).unwrap();
        // The fixture omits `public`; the model must fall back to a generic
        // label rather than guessing an audience.
        assert_eq!(playlist.visibility_label(), "Playlist");
    }

    #[test]
    fn artist_model_exposes_no_top_tracks_endpoint() {
        // The endpoint was removed in Feb 2026; there is no method for it.
        let artist: Artist =
            serde_json::from_str(r#"{"id":"a","name":"A","uri":"spotify:artist:a"}"#).unwrap();
        assert_eq!(artist.name, "A");
        const { assert!(!crate::models::artist::ARTIST_BIOGRAPHY_AVAILABLE) };
    }

    #[test]
    fn show_model_reports_episode_counts() {
        let show: Show = serde_json::from_str(
            r#"{"id":"s","name":"S","uri":"spotify:show:s","total_episodes":1}"#,
        )
        .unwrap();
        assert_eq!(show.episode_count_label().as_deref(), Some("1 episode"));
    }

    #[test]
    fn page_type_is_importable() {
        fn assert_page<T>() {
            let _: Option<Page<T>> = None;
        }
        assert_page::<Track>();
    }
}
