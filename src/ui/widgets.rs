//! Shared GTK widget builders.
//!
//! Every list in Songify is built from these helpers so rows look and behave
//! identically across Home, Search, Library and detail pages.

use gtk4::prelude::*;

use crate::models::album::Album;
use crate::models::artist::Artist;
use crate::models::queue::QueueItem;
use crate::models::show::Show;
use crate::models::track::Track;

/// Size of a square artwork thumbnail in a list row.
pub const THUMB_SIZE: i32 = 48;
/// Size of artwork on a detail page header.
pub const HERO_SIZE: i32 = 200;

/// Load artwork into a `gtk::Image` from a URL, off the UI thread.
///
/// Failures are silent: a missing cover must never break a row. The image
/// keeps its placeholder icon until (unless) the texture arrives.
///
/// Threading note: `gdk::Texture` and `gtk::Image` are `!Send`, so they cannot
/// cross the worker thread. The worker sends only `Vec<u8>` (which is `Send`)
/// over a oneshot channel; the GLib main context awaits it and performs the
/// `!Send` texture creation and widget mutation on the UI thread.
pub fn load_artwork_into(image: &gtk4::Image, url: Option<&str>) {
    let Some(url) = url.map(str::to_string) else {
        return;
    };
    let image = image.clone();
    let (tx, rx) = futures_channel::oneshot::channel();

    // Worker thread: pure I/O, no GTK types involved.
    std::thread::spawn(move || {
        let bytes = fetch_artwork(&url);
        let _ = tx.send(bytes);
    });

    // UI thread: decode and attach once the bytes arrive.
    glib::spawn_future_local(async move {
        let Ok(Some(bytes)) = rx.await else {
            return; // fetch failed or the sender was dropped
        };
        let Ok(texture) = gtk4::gdk::Texture::from_bytes(&glib::Bytes::from(&bytes)) else {
            return;
        };
        image.set_paintable(Some(&texture));
    });
}

/// Download raw image bytes, returning `None` on any failure.
///
/// Reads through a disk cache first and writes successful fetches back, so a
/// scroll back through a list never re-downloads covers it already showed.
/// Runs on an artwork worker thread, so blocking I/O is fine here.
fn fetch_artwork(url: &str) -> Option<Vec<u8>> {
    if let Some(bytes) = cache_read(url) {
        return Some(bytes);
    }

    let response = artwork_agent().get(url).call().ok()?;
    let bytes = response.into_body().read_to_vec().ok()?;
    if bytes.is_empty() {
        return None;
    }
    cache_write(url, &bytes);
    Some(bytes)
}

/// Cache file for a URL: a hash of the URL inside the artwork cache dir.
///
/// `DefaultHasher`'s algorithm is not stable across Rust releases; a changed
/// hash simply misses the cache once and re-downloads.
fn cache_path(url: &str) -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    let dir = crate::settings::cache_dir().ok()?.join("artwork");
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut hasher);
    Some(dir.join(format!("{:016x}.img", hasher.finish())))
}

/// Cached bytes for `url`, or `None` on any miss/error.
fn cache_read(url: &str) -> Option<Vec<u8>> {
    let path = cache_path(url)?;
    std::fs::read(path).ok().filter(|b| !b.is_empty())
}

/// Store `bytes` for `url`; failures are silent (a full disk must not break
/// the row that triggered the fetch).
fn cache_write(url: &str, bytes: &[u8]) {
    let Some(path) = cache_path(url) else {
        return;
    };
    let Some(dir) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let _ = std::fs::write(&path, bytes);
    evict_stale_artwork(dir);
}

/// Drop artwork not fetched in the last 90 days, once per process.
///
/// Runs on a worker thread and ignores errors: eviction is best-effort
/// housekeeping, never a precondition for the fetch that triggered it.
fn evict_stale_artwork(dir: &std::path::Path) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::Relaxed) {
        return;
    }

    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = std::time::SystemTime::now();
    let max_age = std::time::Duration::from_secs(90 * 24 * 60 * 60);
    for entry in entries.flatten() {
        let stale = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > max_age);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Shared agent for artwork fetches, with a bounded timeout.
///
/// Without a global timeout a stalled CDN would leak a thread per thumbnail.
fn artwork_agent() -> &'static ureq::Agent {
    use std::sync::OnceLock;
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(std::time::Duration::from_secs(10)))
            .build();
        ureq::Agent::new_with_config(config)
    })
}

/// Build a square artwork placeholder image.
pub fn artwork_image(icon: &str, size: i32) -> gtk4::Image {
    let image = gtk4::Image::from_icon_name(icon);
    image.set_pixel_size(size);
    image.add_css_class("icon-size");
    image.set_size_request(size, size);
    image
}

/// A two-line label pair (title / subtitle) for list rows.
fn text_pair(title: &str, subtitle: &str) -> gtk4::Box {
    let vbox = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    vbox.set_hexpand(true);

    let title_label = gtk4::Label::new(Some(title));
    title_label.set_xalign(0.0);
    title_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title_label.add_css_class("heading");

    let sub_label = gtk4::Label::new(Some(subtitle));
    sub_label.set_xalign(0.0);
    sub_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    sub_label.add_css_class("dim-label");
    sub_label.add_css_class("caption");

    if subtitle.is_empty() {
        sub_label.set_visible(false);
    }

    vbox.append(&title_label);
    vbox.append(&sub_label);
    vbox
}

/// Assemble a horizontal row: artwork, text, optional trailing widget.
pub fn row_content(
    artwork: gtk4::Widget,
    title: &str,
    subtitle: &str,
    trailing: Option<&gtk4::Widget>,
) -> gtk4::Box {
    let hbox = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    hbox.set_margin_top(6);
    hbox.set_margin_bottom(6);
    hbox.set_margin_start(8);
    hbox.set_margin_end(8);
    hbox.set_valign(gtk4::Align::Center);

    hbox.append(&artwork);
    hbox.append(&text_pair(title, subtitle));
    if let Some(t) = trailing {
        hbox.append(t);
    }
    hbox
}

/// A clickable list row carrying an opaque payload in its widget name.
///
/// Using the widget name for the payload avoids threading a parallel data
/// structure through every page; activation handlers read it back.
pub fn make_row(name: &str, content: impl IsA<gtk4::Widget>) -> gtk4::ListBoxRow {
    let row = gtk4::ListBoxRow::new();
    row.set_widget_name(name);
    row.set_child(Some(&content));
    row
}

/// Standard list box for content rows.
pub fn list_box() -> gtk4::ListBox {
    let list = gtk4::ListBox::new();
    list.set_selection_mode(gtk4::SelectionMode::None);
    list.add_css_class("boxed-list");
    list.set_margin_start(12);
    list.set_margin_end(12);
    list.set_margin_top(6);
    list.set_margin_bottom(12);
    list
}

/// Wrap a widget in a scrolled window that expands to fill its parent.
pub fn scrolled(widget: &impl IsA<gtk4::Widget>) -> gtk4::ScrolledWindow {
    let scroll = gtk4::ScrolledWindow::new();
    scroll.set_policy(gtk4::PolicyType::Automatic, gtk4::PolicyType::Automatic);
    scroll.set_child(Some(widget));
    scroll.set_hexpand(true);
    scroll.set_vexpand(true);
    scroll
}

/// Section heading used above a block of rows.
pub fn section_heading(text: &str) -> gtk4::Label {
    let label = gtk4::Label::new(Some(text));
    label.set_xalign(0.0);
    label.add_css_class("title-1");
    label.set_margin_start(12);
    label.set_margin_end(12);
    label.set_margin_top(18);
    label.set_margin_bottom(6);
    label
}

/// A track row, with artist subtitle and duration.
pub fn track_row(track: &Track, position: Option<u32>) -> gtk4::ListBoxRow {
    let artwork = artwork_image("music-note-symbolic", THUMB_SIZE);
    load_artwork_into(&artwork, track.artwork().map(|i| i.url.as_str()));

    let trailing = gtk4::Label::new(track.duration_display().as_deref());
    trailing.add_css_class("dim-label");
    trailing.add_css_class("caption");
    trailing.set_margin_start(8);

    let title = if track.is_local {
        format!("{} (local)", track.name)
    } else {
        track.name.clone()
    };

    let payload = format!(
        "track:{}:{}",
        position.map(|p| p.to_string()).unwrap_or_default(),
        track.uri
    );
    make_row(
        &payload,
        row_content(
            artwork.upcast(),
            &title,
            &track.artist_line(),
            Some(&trailing.upcast()),
        ),
    )
}

/// A queue row: same as a track row but may be an episode.
pub fn queue_row(item: &QueueItem, position: usize) -> gtk4::ListBoxRow {
    let artwork = artwork_image("music-note-symbolic", THUMB_SIZE);
    load_artwork_into(&artwork, item.artwork_url());

    let trailing = gtk4::Label::new(
        item.duration_ms()
            .map(crate::models::track::format_millis)
            .as_deref(),
    );
    trailing.add_css_class("dim-label");
    trailing.add_css_class("caption");

    let payload = format!("queue:{position}:{}", item.uri());
    make_row(
        &payload,
        row_content(
            artwork.upcast(),
            item.name(),
            &item.subtitle(),
            Some(&trailing.upcast()),
        ),
    )
}

/// An album card/row.
pub fn album_row(album: &Album) -> gtk4::ListBoxRow {
    let artwork = artwork_image("media-optical-symbolic", THUMB_SIZE);
    load_artwork_into(
        &artwork,
        album.artwork_for(THUMB_SIZE as u32).map(|i| i.url.as_str()),
    );

    let mut subtitle = album.artist_line();
    if let Some(year) = album.release_year() {
        if subtitle.is_empty() {
            subtitle = year.to_string();
        } else {
            subtitle = format!("{subtitle} · {year}");
        }
    }

    make_row(
        &format!("album:{}", album.uri),
        row_content(artwork.upcast(), &album.name, &subtitle, None),
    )
}

/// An artist row.
pub fn artist_row(artist: &Artist) -> gtk4::ListBoxRow {
    let artwork = artwork_image("avatar-default-symbolic", THUMB_SIZE);
    load_artwork_into(
        &artwork,
        artist
            .artwork_for(THUMB_SIZE as u32)
            .map(|i| i.url.as_str()),
    );

    let subtitle = artist.genre_line().unwrap_or_default();
    make_row(
        &format!("artist:{}", artist.uri),
        row_content(artwork.upcast(), &artist.name, &subtitle, None),
    )
}

/// A playlist row.
pub fn playlist_row(playlist: &crate::models::playlist::Playlist) -> gtk4::ListBoxRow {
    let artwork = artwork_image("view-list-symbolic", THUMB_SIZE);
    load_artwork_into(
        &artwork,
        playlist
            .artwork_for(THUMB_SIZE as u32)
            .map(|i| i.url.as_str()),
    );

    let subtitle = playlist
        .owner
        .as_ref()
        .map(|o| o.display_or_id().to_string())
        .unwrap_or_default();

    make_row(
        &format!("playlist:{}", playlist.uri),
        row_content(artwork.upcast(), &playlist.name, &subtitle, None),
    )
}

/// A show (podcast) row.
pub fn show_row(show: &Show) -> gtk4::ListBoxRow {
    let artwork = artwork_image("microphone-symbolic", THUMB_SIZE);
    load_artwork_into(
        &artwork,
        show.artwork_for(THUMB_SIZE as u32).map(|i| i.url.as_str()),
    );

    let subtitle = show.publisher.clone().unwrap_or_default();
    make_row(
        &format!("show:{}", show.uri),
        row_content(artwork.upcast(), &show.name, &subtitle, None),
    )
}

/// An episode row.
pub fn episode_row(episode: &crate::models::episode::Episode) -> gtk4::ListBoxRow {
    let artwork = artwork_image("microphone-symbolic", THUMB_SIZE);
    load_artwork_into(&artwork, episode.artwork_url());

    let trailing = gtk4::Label::new(Some(&episode.duration_display()));
    trailing.add_css_class("dim-label");
    trailing.add_css_class("caption");

    make_row(
        &format!("episode:{}", episode.uri),
        row_content(
            artwork.upcast(),
            &episode.name,
            &episode.show_name(),
            Some(&trailing.upcast()),
        ),
    )
}

/// An empty-state page with an icon, title and description.
pub fn empty_state(icon: &str, title: &str, description: &str) -> libadwaita::StatusPage {
    let page = libadwaita::StatusPage::new();
    page.set_icon_name(Some(icon));
    page.set_title(title);
    page.set_description(Some(description));
    page
}

/// A spinner-centred loading state.
pub fn loading_state() -> gtk4::Widget {
    let spinner = gtk4::Spinner::new();
    spinner.set_size_request(32, 32);
    spinner.start();

    let vbox = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    vbox.set_valign(gtk4::Align::Center);
    vbox.set_halign(gtk4::Align::Center);
    vbox.append(&spinner);
    vbox.upcast()
}

/// A "load more" button row for paginated lists.
pub fn load_more_button(label: &str) -> gtk4::Button {
    let button = gtk4::Button::with_label(label);
    button.add_css_class("pill");
    button.set_halign(gtk4::Align::Center);
    button.set_margin_top(8);
    button.set_margin_bottom(16);
    button
}

/// Parse a row payload back into `(kind, uri)`.
pub fn parse_row_payload(name: &str) -> Option<(String, String)> {
    let mut parts = name.splitn(3, ':');
    let kind = parts.next()?;
    let _position = parts.next()?;
    let uri = parts.next()?;
    Some((kind.to_string(), uri.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_cache_paths_are_stable_and_distinct() {
        let a = cache_path("https://i.scdn.co/image/abc");
        let b = cache_path("https://i.scdn.co/image/abc");
        let c = cache_path("https://i.scdn.co/image/xyz");
        // `None` only when no cache directory can be resolved at all.
        if let (Some(a), Some(b), Some(c)) = (a, b, c) {
            assert_eq!(a, b, "same URL must map to the same cache file");
            assert_ne!(a, c, "different URLs must not collide");
            assert_eq!(a.extension().and_then(|e| e.to_str()), Some("img"));
        }
    }

    #[test]
    fn parse_row_payload_round_trips_track() {
        let payload = "track:3:spotify:track:abc123";
        let (kind, uri) = parse_row_payload(payload).expect("must parse");
        assert_eq!(kind, "track");
        assert_eq!(uri, "spotify:track:abc123");
    }

    #[test]
    fn parse_row_payload_handles_empty_position() {
        let (kind, uri) = parse_row_payload("album::spotify:album:xyz").expect("must parse");
        assert_eq!(kind, "album");
        assert_eq!(uri, "spotify:album:xyz");
    }

    #[test]
    fn parse_row_payload_keeps_colons_in_uri() {
        // spotify URIs never contain ':', but be defensive about the split.
        let (kind, uri) = parse_row_payload("queue:0:spotify:track:a:b:c").expect("must parse");
        assert_eq!(kind, "queue");
        assert_eq!(uri, "spotify:track:a:b:c");
    }

    #[test]
    fn parse_row_payload_rejects_malformed_input() {
        assert!(parse_row_payload("").is_none());
        assert!(parse_row_payload("nocolons").is_none());
        assert!(parse_row_payload("only:two").is_none());
    }

    #[test]
    fn thumb_and_hero_sizes_are_distinct() {
        const { assert!(THUMB_SIZE < HERO_SIZE) };
        assert_eq!(THUMB_SIZE, 48);
        assert_eq!(HERO_SIZE, 200);
    }
}
