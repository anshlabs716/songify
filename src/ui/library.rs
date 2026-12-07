//! Your Library — saved playlists, albums, tracks, shows, episodes and
//! followed artists.
//!
//! Every tab pages independently through [`PagedList`]; a quota hit on one
//! tab leaves the others usable.

use gtk4::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::SharedContext;
use crate::error::SongifyError;
use crate::models::artist::Artist;
use crate::models::library::{SavedAlbum, SavedEpisode, SavedTrack};
use crate::models::pager::Page;
use crate::models::playlist::Playlist;
use crate::models::show::SavedShow;
use crate::spotify::SharedClient;
use crate::ui::list::{bind_activation, PagedList};
use crate::ui::widgets;

/// Items requested per page. Spotify's list endpoints allow up to 50.
const LIMIT: u32 = 50;

/// Future returned by a tab request; boxed so every tab shares one code path.
type PagedFuture<T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<Page<T>, SongifyError>> + Send>>;

/// Signature of a page-to-rows mapper for element type `T`.
type RowMapper<T> = fn(&[T]) -> Vec<gtk4::ListBoxRow>;

/// The six library tabs, in display order.
const TABS: &[(&str, &str)] = &[
    ("playlists", "Playlists"),
    ("albums", "Albums"),
    ("tracks", "Tracks"),
    ("shows", "Shows"),
    ("episodes", "Episodes"),
    ("following", "Following"),
];

pub fn build(ctx: &SharedContext) -> gtk4::Widget {
    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);

    let title = gtk4::Label::new(Some("Your Library"));
    title.set_xalign(0.0);
    title.add_css_class("title-1");
    title.set_margin_start(12);
    title.set_margin_top(18);
    title.set_margin_bottom(6);
    outer.append(&title);

    let stack = libadwaita::ViewStack::new();
    let mut wired: Vec<(&str, Rc<PagedList>)> = Vec::new();

    for (name, label) in TABS {
        let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let paged = PagedList::new();
        container.append(&paged.list);
        container.append(&paged.status);
        container.append(&paged.more);
        bind_activation(ctx, &paged.list);

        paged.show_status("Loading…");
        stack.add_titled(&container, Some(name), label);
        wired.push((name, paged));
    }

    let switcher = libadwaita::ViewSwitcher::new();
    switcher.set_stack(Some(&stack));
    switcher.set_policy(libadwaita::ViewSwitcherPolicy::Wide);
    switcher.set_margin_top(4);
    switcher.set_margin_bottom(4);
    outer.append(&switcher);
    outer.append(&stack);

    stack.set_hexpand(true);
    stack.set_vexpand(true);

    // First page of every tab, plus load-more wiring.
    let signed_in = ctx.client.is_authenticated();
    for (name, paged) in &wired {
        if signed_in {
            load(ctx, paged, name, false);
        } else {
            // The sidebar reaches this page before sign-in; explain instead
            // of firing six requests that can only 401.
            paged.show_status("Sign in to load your library.");
        }
        let ctx = ctx.clone();
        let paged = Rc::clone(paged);
        let name = *name;
        // Clone the button so the handler can move the `Rc` freely.
        let more = paged.more.clone();
        more.connect_clicked(move |_| {
            load(&ctx, &paged, name, true);
        });
    }

    // Signing in later re-runs every tab's first page.
    ctx.refreshers.borrow_mut().insert(
        "library".to_string(),
        Box::new(move |ctx| {
            for (name, paged) in &wired {
                load(ctx, paged, name, false);
            }
        }),
    );

    outer.upcast()
}

/// Fetch one page of one tab, dispatching on the tab name.
fn load(ctx: &SharedContext, paged: &Rc<PagedList>, tab: &str, append: bool) {
    match tab {
        "playlists" => fetch(
            ctx,
            paged,
            append,
            |client, offset| {
                Box::pin(async move {
                    crate::spotify::Endpoints::new(&client)
                        .my_playlists(LIMIT, offset)
                        .await
                })
            },
            rows_playlists,
        ),
        "albums" => fetch(
            ctx,
            paged,
            append,
            |client, offset| {
                Box::pin(async move {
                    crate::spotify::Endpoints::new(&client)
                        .saved_albums(LIMIT, offset)
                        .await
                })
            },
            rows_albums,
        ),
        "tracks" => fetch(
            ctx,
            paged,
            append,
            |client, offset| {
                Box::pin(async move {
                    crate::spotify::Endpoints::new(&client)
                        .saved_tracks(LIMIT, offset)
                        .await
                })
            },
            rows_tracks,
        ),
        "shows" => fetch(
            ctx,
            paged,
            append,
            |client, offset| {
                Box::pin(async move {
                    crate::spotify::Endpoints::new(&client)
                        .saved_shows(LIMIT, offset)
                        .await
                })
            },
            rows_shows,
        ),
        "episodes" => fetch(
            ctx,
            paged,
            append,
            |client, offset| {
                Box::pin(async move {
                    crate::spotify::Endpoints::new(&client)
                        .saved_episodes(LIMIT, offset)
                        .await
                })
            },
            rows_episodes,
        ),
        // Followed artists uses an `after` cursor rather than an offset, so it
        // is fetched once and never offers "load more".
        "following" => fetch_following(ctx, paged),
        other => tracing::warn!("unknown library tab {other}"),
    }
}

/// Run one paged request and render it into `paged`.
fn fetch<T, F>(
    ctx: &SharedContext,
    paged: &Rc<PagedList>,
    append: bool,
    make_request: F,
    to_rows: RowMapper<T>,
) where
    T: Send + 'static,
    F: FnOnce(SharedClient, u32) -> PagedFuture<T>,
{
    if paged.loading.get() {
        return;
    }
    paged.loading.set(true);
    paged.more.set_sensitive(false);

    let offset = paged.offset.get();
    let client = Arc::clone(&ctx.client);
    let request = make_request(client, offset);
    let paged = Rc::clone(paged);

    ctx.spawn(request, move |result| match result {
        Ok(page) => {
            let rows = to_rows(&page.items);
            let has_more = page.has_next();
            if has_more {
                paged.offset.set(offset + page.items.len() as u32);
            }
            paged.apply(rows, has_more, append);
        }
        Err(e) => paged.show_error(&e),
    });
}

/// Fetch the single available page of followed artists.
fn fetch_following(ctx: &SharedContext, paged: &Rc<PagedList>) {
    if paged.loading.get() {
        return;
    }
    paged.loading.set(true);
    paged.more.set_sensitive(false);

    let client = Arc::clone(&ctx.client);
    let paged = Rc::clone(paged);
    let request: PagedFuture<Artist> = Box::pin(async move {
        let followed = crate::spotify::Endpoints::new(&client)
            .followed_artists(LIMIT)
            .await?;
        Ok(followed.artists)
    });

    ctx.spawn(request, move |result| match result {
        Ok(page) => {
            let rows = rows_artists(&page.items);
            paged.apply(rows, false, false);
        }
        Err(e) => paged.show_error(&e),
    });
}

// ── Row mappers, one per concrete element type ────────────────────────────

fn rows_playlists(items: &[Playlist]) -> Vec<gtk4::ListBoxRow> {
    items.iter().map(widgets::playlist_row).collect()
}

fn rows_albums(items: &[SavedAlbum]) -> Vec<gtk4::ListBoxRow> {
    items.iter().map(|s| widgets::album_row(&s.album)).collect()
}

fn rows_tracks(items: &[SavedTrack]) -> Vec<gtk4::ListBoxRow> {
    items
        .iter()
        .map(|s| widgets::track_row(&s.track, None))
        .collect()
}

fn rows_shows(items: &[SavedShow]) -> Vec<gtk4::ListBoxRow> {
    items.iter().map(|s| widgets::show_row(&s.show)).collect()
}

fn rows_episodes(items: &[SavedEpisode]) -> Vec<gtk4::ListBoxRow> {
    items
        .iter()
        .map(|s| widgets::episode_row(&s.episode))
        .collect()
}

fn rows_artists(items: &[Artist]) -> Vec<gtk4::ListBoxRow> {
    items.iter().map(widgets::artist_row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::album::Album;
    use crate::models::show::Show;

    #[test]
    fn tabs_match_the_library_surface() {
        let names: Vec<&str> = TABS.iter().map(|(n, _)| *n).collect();
        for expected in [
            "playlists",
            "albums",
            "tracks",
            "shows",
            "episodes",
            "following",
        ] {
            assert!(names.contains(&expected), "missing tab {expected}");
        }
        assert_eq!(TABS.len(), 6);
    }

    #[test]
    fn tab_labels_are_unique() {
        let mut labels: Vec<&str> = TABS.iter().map(|(_, l)| *l).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), TABS.len());
    }

    #[test]
    fn limit_is_within_the_api_maximum() {
        const { assert!(LIMIT <= 50, "Spotify caps list endpoints at 50") };
        const { assert!(LIMIT > 0) };
    }

    #[test]
    fn saved_track_pages_deserialize() {
        let json = r#"{"items":[{"track":{"id":"t","name":"S","uri":"spotify:track:t",
            "artists":[],"is_local":false}}],"total":1,"limit":50,"offset":0}"#;
        let page: Page<SavedTrack> = serde_json::from_str(json).unwrap();
        assert_eq!(page.items.len(), 1);
        assert!(!page.has_next());
    }

    #[test]
    fn saved_album_and_show_pages_deserialize() {
        let albums: Page<SavedAlbum> = serde_json::from_str(
            r#"{"items":[{"album":{"id":"a","name":"A","uri":"spotify:album:a"}}],
                "total":1,"limit":50,"offset":0}"#,
        )
        .unwrap();
        assert_eq!(albums.items[0].album.name, "A");

        let shows: Page<SavedShow> = serde_json::from_str(
            r#"{"items":[{"show":{"id":"s","name":"S","uri":"spotify:show:s"}}],
                "total":1,"limit":50,"offset":0}"#,
        )
        .unwrap();
        assert_eq!(shows.items[0].show.name, "S");
    }

    #[test]
    fn episode_pages_deserialize() {
        let page: Page<SavedEpisode> = serde_json::from_str(
            r#"{"items":[{"episode":{"id":"e","name":"E","uri":"spotify:episode:e"}}],
                "total":1,"limit":50,"offset":0}"#,
        )
        .unwrap();
        assert_eq!(page.items[0].episode.name, "E");
    }

    #[test]
    fn playlist_and_artist_pages_deserialize() {
        let playlists: Page<Playlist> = serde_json::from_str(
            r#"{"items":[{"id":"p","name":"P","uri":"spotify:playlist:p"}],
                "total":1,"limit":50,"offset":0}"#,
        )
        .unwrap();
        assert_eq!(playlists.items[0].name, "P");

        let artists: Page<Artist> = serde_json::from_str(
            r#"{"items":[{"id":"a","name":"A","uri":"spotify:artist:a"}],
                "total":1,"limit":50,"offset":0}"#,
        )
        .unwrap();
        assert_eq!(artists.items[0].name, "A");
    }

    #[test]
    fn row_mappers_handle_empty_pages() {
        assert!(rows_playlists(&[]).is_empty());
        assert!(rows_albums(&[]).is_empty());
        assert!(rows_tracks(&[]).is_empty());
        assert!(rows_shows(&[]).is_empty());
        assert!(rows_episodes(&[]).is_empty());
        assert!(rows_artists(&[]).is_empty());
    }

    #[test]
    fn show_and_album_models_round_trip() {
        let s: Show =
            serde_json::from_str(r#"{"id":"s","name":"S","uri":"spotify:show:s"}"#).unwrap();
        assert_eq!(s.name, "S");

        let a: Album =
            serde_json::from_str(r#"{"id":"a","name":"A","uri":"spotify:album:a"}"#).unwrap();
        assert_eq!(a.name, "A");
    }

    #[test]
    fn client_type_is_shared() {
        // Pins the alias `fetch` takes so a refactor dropping the Arc would
        // fail here rather than at five call sites.
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<SharedClient>();
    }
}
