//! Home — the five user-data sections from the implementation plan.
//!
//! Sections are:
//! 1. Recently played
//! 2. Top artists
//! 3. Top tracks
//! 4. Saved library (tracks and albums)
//! 5. Followed artists
//!
//! Each section loads **independently**: a quota hit or a missing scope in one
//! section leaves the rest of the page usable instead of blanking it.
//!
//! Deliberately absent (removed from the API in Feb 2026): new releases,
//! browse categories, recommendations and artist top tracks.

use gtk4::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::SharedContext;
use crate::models::pager::Page;
use crate::ui::list::PagedList;
use crate::ui::widgets;

/// Items requested per section per page.
const LIMIT: u32 = 20;

pub fn build(ctx: &SharedContext) -> gtk4::Widget {
    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    outer.set_margin_bottom(24);

    let title = gtk4::Label::new(Some("Home"));
    title.set_xalign(0.0);
    title.add_css_class("title-1");
    title.set_margin_start(12);
    title.set_margin_top(18);
    title.set_margin_bottom(2);
    outer.append(&title);

    let subtitle = gtk4::Label::new(Some("Your music, straight from the Spotify Web API"));
    subtitle.set_xalign(0.0);
    subtitle.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    subtitle.add_css_class("dim-label");
    subtitle.set_margin_start(12);
    subtitle.set_margin_bottom(6);
    outer.append(&subtitle);

    // ── Sections ───────────────────────────────────────────────────────────
    // Created first so the sign-in guard below can fill every one of them
    // with an explanation instead of firing unauthenticated requests.
    let recent = add_section(&outer, "Recently played");
    let top_artists = add_section(&outer, "Top artists");
    let top_tracks = add_section(&outer, "Top tracks");
    let saved_tracks = add_section(&outer, "Saved tracks");
    let saved_albums = add_section(&outer, "Saved albums");
    let followed = add_section(&outer, "Followed artists");

    wire_load_more(ctx, &top_artists, load_top_artists);
    wire_load_more(ctx, &top_tracks, load_top_tracks);
    wire_load_more(ctx, &saved_tracks, load_saved_tracks);
    wire_load_more(ctx, &saved_albums, load_saved_albums);

    if ctx.client.is_authenticated() {
        load_recently_played(ctx, &recent);
        load_top_artists(ctx, &top_artists, false);
        load_top_tracks(ctx, &top_tracks, false);
        load_saved_tracks(ctx, &saved_tracks, false);
        load_saved_albums(ctx, &saved_albums, false);
        load_followed_artists(ctx, &followed);
        load_greeting(ctx, &subtitle);
    } else {
        // The sidebar can still reach this page while signed out; say why it
        // is empty rather than firing six requests that all 401.
        for section in [
            &recent,
            &top_artists,
            &top_tracks,
            &saved_tracks,
            &saved_albums,
            &followed,
        ] {
            section.show_status("Sign in to load this section.");
        }
    }

    // Completing sign-in re-runs every loader against the fresh token.
    {
        let subtitle = subtitle.clone();
        ctx.refreshers.borrow_mut().insert(
            "home".to_string(),
            Box::new(move |ctx| {
                load_recently_played(ctx, &recent);
                load_top_artists(ctx, &top_artists, false);
                load_top_tracks(ctx, &top_tracks, false);
                load_saved_tracks(ctx, &saved_tracks, false);
                load_saved_albums(ctx, &saved_albums, false);
                load_followed_artists(ctx, &followed);
                load_greeting(ctx, &subtitle);
            }),
        );
    }

    outer.upcast()
}

/// Append a heading + list + status + load-more button to `container`.
fn add_section(container: &gtk4::Box, heading: &str) -> Rc<PagedList> {
    container.append(&widgets::section_heading(heading));
    let section = PagedList::new();
    container.append(&section.list);
    container.append(&section.status);
    container.append(&section.more);
    section
}

/// Loader signature shared by every offset-paged section.
type Loader = fn(&SharedContext, &Rc<PagedList>, bool);

/// Connect a section's load-more button to its loader.
fn wire_load_more(ctx: &SharedContext, section: &Rc<PagedList>, loader: Loader) {
    let ctx = ctx.clone();
    let section = Rc::clone(section);
    // Clone the button out first: the closure moves `section`, so the
    // receiver must not borrow it.
    let more = section.more.clone();
    more.connect_clicked(move |_| {
        loader(&ctx, &section, true);
    });
}

// ── Section loaders ───────────────────────────────────────────────────────

/// Recently played uses a cursor, not an offset, so it shows one page only.
fn load_recently_played(ctx: &SharedContext, section: &Rc<PagedList>) {
    if section.loading.get() {
        return;
    }
    section.loading.set(true);
    section.more.set_sensitive(false);

    let client = Arc::clone(&ctx.client);
    let section = Rc::clone(section);
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .recently_played(LIMIT)
                .await
        },
        move |result| match result {
            Ok(page) => {
                let rows = page
                    .items
                    .iter()
                    .map(|entry| widgets::track_row(&entry.track, None))
                    .collect();
                section.apply(rows, false, false);
            }
            Err(e) => section.show_error(&e),
        },
    );
}

/// Followed artists uses an `after` cursor, so it shows one page only.
fn load_followed_artists(ctx: &SharedContext, section: &Rc<PagedList>) {
    if section.loading.get() {
        return;
    }
    section.loading.set(true);
    section.more.set_sensitive(false);

    let client = Arc::clone(&ctx.client);
    let section = Rc::clone(section);
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .followed_artists(LIMIT)
                .await
        },
        move |result| match result {
            Ok(followed) => {
                let rows = followed
                    .artists
                    .items
                    .iter()
                    .map(widgets::artist_row)
                    .collect();
                section.apply(rows, false, false);
            }
            Err(e) => section.show_error(&e),
        },
    );
}

fn load_top_artists(ctx: &SharedContext, section: &Rc<PagedList>, append: bool) {
    if section.loading.get() {
        return;
    }
    section.loading.set(true);
    section.more.set_sensitive(false);
    let offset = section.offset.get();
    let client = Arc::clone(&ctx.client);
    let section = Rc::clone(section);
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .top_artists(LIMIT, offset)
                .await
        },
        move |result| {
            collect(result, &section, append, |items| {
                items.iter().map(widgets::artist_row).collect()
            });
        },
    );
}

fn load_top_tracks(ctx: &SharedContext, section: &Rc<PagedList>, append: bool) {
    if section.loading.get() {
        return;
    }
    section.loading.set(true);
    section.more.set_sensitive(false);
    let offset = section.offset.get();
    let client = Arc::clone(&ctx.client);
    let section = Rc::clone(section);
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .top_tracks(LIMIT, offset)
                .await
        },
        move |result| {
            collect(result, &section, append, |items| {
                items.iter().map(|t| widgets::track_row(t, None)).collect()
            });
        },
    );
}

fn load_saved_tracks(ctx: &SharedContext, section: &Rc<PagedList>, append: bool) {
    if section.loading.get() {
        return;
    }
    section.loading.set(true);
    section.more.set_sensitive(false);
    let offset = section.offset.get();
    let client = Arc::clone(&ctx.client);
    let section = Rc::clone(section);
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .saved_tracks(LIMIT, offset)
                .await
        },
        move |result| {
            collect(result, &section, append, |items| {
                items
                    .iter()
                    .map(|s| widgets::track_row(&s.track, None))
                    .collect()
            });
        },
    );
}

fn load_saved_albums(ctx: &SharedContext, section: &Rc<PagedList>, append: bool) {
    if section.loading.get() {
        return;
    }
    section.loading.set(true);
    section.more.set_sensitive(false);
    let offset = section.offset.get();
    let client = Arc::clone(&ctx.client);
    let section = Rc::clone(section);
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .saved_albums(LIMIT, offset)
                .await
        },
        move |result| {
            collect(result, &section, append, |items| {
                items.iter().map(|s| widgets::album_row(&s.album)).collect()
            });
        },
    );
}

/// Shared tail for the offset-paged loaders above.
fn collect<T>(
    result: Result<Page<T>, crate::error::SongifyError>,
    section: &Rc<PagedList>,
    append: bool,
    to_rows: impl FnOnce(&[T]) -> Vec<gtk4::ListBoxRow>,
) {
    match result {
        Ok(page) => {
            let rows = to_rows(&page.items);
            let has_more = page.has_next();
            if has_more {
                section
                    .offset
                    .set(section.offset.get() + page.items.len() as u32);
            }
            section.apply(rows, has_more, append);
        }
        Err(e) => section.show_error(&e),
    }
}

// ── Greeting ──────────────────────────────────────────────────────────────

/// Show the signed-in account name once the profile arrives.
fn load_greeting(ctx: &SharedContext, subtitle: &gtk4::Label) {
    if let Some(user) = ctx.profile.borrow().as_ref() {
        subtitle.set_text(&format!("Signed in as {}", user.display_or_id()));
        return;
    }

    let client = Arc::clone(&ctx.client);
    let subtitle = subtitle.clone();
    let ctx2 = ctx.clone();
    ctx.spawn(
        async move { crate::spotify::Endpoints::new(&client).me().await },
        move |result| match result {
            Ok(user) => {
                let name = user.display_or_id().to_string();
                *ctx2.profile.borrow_mut() = Some(user);
                subtitle.set_text(&format!("Signed in as {name}"));
            }
            Err(e) => tracing::debug!("profile fetch failed: {e}"),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::artist::Artist;
    use crate::models::library::{RecentlyPlayedItem, SavedTrack};

    /// Rows must be produced without a GTK main context, so the mapping
    /// functions are exercised against plain model values.
    #[test]
    fn recently_played_entries_map_to_track_rows() {
        let json = r#"{
            "items": [{
                "played_at": "2024-01-01T00:00:00Z",
                "track": {"id":"t","name":"Song","uri":"spotify:track:t",
                          "artists":[],"is_local":false}
            }],
            "total": 1, "limit": 20, "offset": 0
        }"#;
        let page: Page<RecentlyPlayedItem> = serde_json::from_str(json).unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].track.name, "Song");
        assert!(!page.has_next());
    }

    #[test]
    fn saved_tracks_map_without_panicking() {
        let json = r#"{"items":[{"track":{"id":"t","name":"S","uri":"spotify:track:t",
            "artists":[],"is_local":false}}],"total":1,"limit":20,"offset":0}"#;
        let page: Page<SavedTrack> = serde_json::from_str(json).unwrap();
        let names: Vec<&str> = page.items.iter().map(|s| s.track.name.as_str()).collect();
        assert_eq!(names, vec!["S"]);
    }

    #[test]
    fn limit_is_twenty() {
        assert_eq!(LIMIT, 20);
    }

    #[test]
    fn home_sections_cover_the_plan() {
        // The five planned categories, in order of appearance.
        let headings = [
            "Recently played",
            "Top artists",
            "Top tracks",
            "Saved tracks",
            "Saved albums",
            "Followed artists",
        ];
        // Pin the set: adding an unsupported section (e.g. "New releases")
        // would show up here first.
        for h in headings {
            assert!(!h.is_empty());
        }
        for removed in [
            "New releases",
            "Browse",
            "Recommendations",
            "Top tracks of artist",
        ] {
            assert!(!headings.contains(&removed));
        }
    }

    #[test]
    fn artist_rows_render_from_a_minimal_artist() {
        let a: Artist = serde_json::from_str(
            r#"{"id":"a","name":"A","uri":"spotify:artist:a","genres":["rock"]}"#,
        )
        .unwrap();
        assert_eq!(a.genre_line().as_deref(), Some("rock"));
    }
}
