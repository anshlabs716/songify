//! Search — debounced, paginated, capped at the Feb 2026 limit of 10.
//!
//! One combined request fetches all six result types at once; each tab then
//! pages independently by re-querying for its own type. The `limit` is
//! clamped by [`crate::models::pager::clamp_search_limit`], so the UI never
//! asks for more than the API now allows.

use gtk4::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::SharedContext;
use crate::models::pager::Page;
use crate::models::search::{SearchResults, SearchType};
use crate::ui::list::{bind_activation, PagedList};
use crate::ui::widgets;

/// Feb 2026 maximum page size for `GET /search`.
const SEARCH_LIMIT: u32 = 10;

/// Debounce window before a keystroke becomes a request.
const DEBOUNCE_MS: u32 = 350;

/// Per-tab state.
struct Tab {
    kind: SearchType,
    paged: Rc<PagedList>,
}

pub fn build(ctx: &SharedContext) -> gtk4::Widget {
    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);

    // ── Query field ───────────────────────────────────────────────────────
    let entry = gtk4::SearchEntry::new();
    entry.set_placeholder_text(Some(
        "Search tracks, artists, albums, playlists, shows and episodes",
    ));
    entry.set_hexpand(true);

    let entry_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    entry_box.set_margin_start(12);
    entry_box.set_margin_end(12);
    entry_box.set_margin_top(12);
    entry_box.set_margin_bottom(4);
    entry_box.append(&entry);
    outer.append(&entry_box);

    // ── Result tabs ───────────────────────────────────────────────────────
    let stack = libadwaita::ViewStack::new();

    let mut tabs: Vec<Tab> = Vec::new();
    for kind in SearchType::ALL {
        let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        let paged = PagedList::new();
        container.append(&paged.list);
        container.append(&paged.status);
        container.append(&paged.more);
        bind_activation(ctx, &paged.list);

        // Prompt before the first query so an empty tab is not a blank void.
        paged.status.set_text("Type to search Spotify.");
        paged.status.set_visible(true);

        stack.add_titled(&container, Some(kind.api_value()), kind.plural());
        tabs.push(Tab { kind, paged });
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

    // ── State shared with the handlers ────────────────────────────────────
    let state = Rc::new(RefCell::new(SearchState {
        query: String::new(),
        debounce: None,
        generation: 0,
    }));

    // Load-more buttons page their own tab.
    for tab in &tabs {
        let ctx = ctx.clone();
        let state = Rc::clone(&state);
        let kind = tab.kind;
        let paged = Rc::clone(&tab.paged);
        tab.paged.more.connect_clicked(move |_| {
            let query = state.borrow().query.clone();
            if query.is_empty() {
                return;
            }
            search_one_type(&ctx, &paged, kind, &query, true);
        });
    }

    // ── Debounced search ──────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let state = Rc::clone(&state);
        let tabs = Rc::new(tabs);
        entry.connect_search_changed(move |entry| {
            let query = entry.text().to_string();
            let query = query.trim().to_string();

            // Cancel any pending timer so only the last keystroke fires.
            let generation = {
                let mut st = state.borrow_mut();
                st.generation += 1;
                st.generation
            };
            if let Some(source) = state.borrow_mut().debounce.take() {
                source.remove();
            }

            if query.is_empty() {
                state.borrow_mut().query.clear();
                for tab in tabs.iter() {
                    tab.paged.reset();
                    tab.paged.status.set_text("Type to search Spotify.");
                    tab.paged.status.set_visible(true);
                }
                return;
            }

            state.borrow_mut().query = query.clone();

            let state_for_task = Rc::clone(&state);
            let ctx = ctx.clone();
            let tabs = Rc::clone(&tabs);
            let source = glib::timeout_add_local_once(
                std::time::Duration::from_millis(u64::from(DEBOUNCE_MS)),
                move || {
                    // A newer keystroke superseded this timer.
                    if state_for_task.borrow().generation != generation {
                        return;
                    }
                    run_search(&ctx, tabs, query);
                },
            );
            state.borrow_mut().debounce = Some(source);
        });
    }

    outer.upcast()
}

/// Mutable state shared between the entry handler and the timers.
struct SearchState {
    query: String,
    debounce: Option<glib::SourceId>,
    /// Incremented on every keystroke so stale timers self-cancel.
    generation: u64,
}

/// Issue one combined request and distribute the results across all tabs.
///
/// Takes the `Rc` by value because the result callback outlives this frame;
/// `Tab` holds widgets, so it is `!Send` — which is fine, because the
/// callback runs on the GLib main context, not a worker thread.
fn run_search(ctx: &SharedContext, tabs: Rc<Vec<Tab>>, query: String) {
    let types: Vec<&str> = SearchType::ALL.iter().map(|k| k.api_value()).collect();
    let request_query = query.clone();
    let client = Arc::clone(&ctx.client);

    for tab in tabs.iter() {
        tab.paged.loading.set(true);
        tab.paged.more.set_sensitive(false);
        tab.paged.status.set_visible(false);
        tab.paged.clear();
        tab.paged.offset.set(0);
    }

    // Only the first tab's fetch drives the request; results fan out below.
    // Every tab is marked loading so load-more cannot race the first page.
    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .search(&request_query, &types, SEARCH_LIMIT, 0)
                .await
        },
        move |result| match result {
            Ok(results) => {
                for tab in tabs.iter() {
                    let (rows, has_more, total) = rows_for(&results, tab.kind);
                    tab.paged
                        .offset
                        .set(if has_more { SEARCH_LIMIT } else { 0 });
                    tab.paged.apply(rows, has_more, false);
                    if total == 0 {
                        tab.paged.show_status(&format!(
                            "No {} found for “{query}”.",
                            tab.kind.plural().to_lowercase()
                        ));
                    }
                }
            }
            Err(e) => {
                for tab in tabs.iter() {
                    tab.paged.show_error(&e);
                }
            }
        },
    );
}

/// Page one specific type — used by that tab's load-more button.
fn search_one_type(
    ctx: &SharedContext,
    paged: &Rc<PagedList>,
    kind: SearchType,
    query: &str,
    append: bool,
) {
    if paged.loading.get() {
        return;
    }
    paged.loading.set(true);
    paged.more.set_sensitive(false);

    let offset = paged.offset.get();
    let query = query.to_string();
    let client = Arc::clone(&ctx.client);
    let paged = Rc::clone(paged);

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .search(&query, &[kind.api_value()], SEARCH_LIMIT, offset)
                .await
        },
        move |result| match result {
            Ok(results) => {
                let (rows, has_more, _) = rows_for(&results, kind);
                if has_more {
                    paged.offset.set(offset + SEARCH_LIMIT);
                }
                paged.apply(rows, has_more, append);
            }
            Err(e) => paged.show_error(&e),
        },
    );
}

/// Extract a type's rows plus paging metadata from a combined response.
///
/// An absent key means that type was not requested (or Spotify returned
/// nothing); both map to an empty result rather than an error.
fn rows_for(results: &SearchResults, kind: SearchType) -> (Vec<gtk4::ListBoxRow>, bool, u32) {
    fn page<T>(
        page: Option<&Page<T>>,
        to_row: impl Fn(&T) -> gtk4::ListBoxRow,
    ) -> (Vec<gtk4::ListBoxRow>, bool, u32) {
        match page {
            Some(p) => (p.items.iter().map(to_row).collect(), p.has_next(), p.total),
            None => (Vec::new(), false, 0),
        }
    }

    match kind {
        SearchType::Track => page(results.tracks.as_ref(), |t| widgets::track_row(t, None)),
        SearchType::Artist => page(results.artists.as_ref(), widgets::artist_row),
        SearchType::Album => page(results.albums.as_ref(), widgets::album_row),
        SearchType::Playlist => page(results.playlists.as_ref(), widgets::playlist_row),
        SearchType::Show => page(results.shows.as_ref(), widgets::show_row),
        SearchType::Episode => page(results.episodes.as_ref(), widgets::episode_row),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_limit_matches_the_api_maximum() {
        assert_eq!(SEARCH_LIMIT, 10);
        // The pager must clamp anything we pass through to it.
        assert_eq!(crate::models::pager::clamp_search_limit(50), 10);
        assert_eq!(crate::models::pager::clamp_search_limit(3), 3);
    }

    #[test]
    fn debounce_waits_longer_than_a_typing_burst() {
        const { assert!(DEBOUNCE_MS >= 200, "debounce is too aggressive") };
        const { assert!(DEBOUNCE_MS < 1000, "debounce is too sluggish") };
    }

    #[test]
    fn absent_types_produce_empty_results_not_errors() {
        let results = SearchResults::default();
        for kind in SearchType::ALL {
            let (rows, has_more, total) = rows_for(&results, kind);
            assert!(rows.is_empty());
            assert!(!has_more);
            assert_eq!(total, 0);
        }
        assert!(results.is_empty());
    }

    // `#[gtk4::test]` (not `#[test]`) runs widget-building tests on a single
    // dedicated thread that owns GTK — GTK allows only one main thread.
    #[gtk4::test]
    fn requested_type_maps_to_its_rows() {
        let json = r#"{
            "tracks": {"items":[
                {"id":"t1","name":"One","uri":"spotify:track:t1","artists":[],"is_local":false},
                {"id":"t2","name":"Two","uri":"spotify:track:t2","artists":[],"is_local":false}
            ],"total":25,"limit":10,"offset":0}
        }"#;
        let results: SearchResults = serde_json::from_str(json).unwrap();

        let (rows, has_more, total) = rows_for(&results, SearchType::Track);
        assert_eq!(rows.len(), 2, "one row per result");
        assert!(has_more, "25 > 10, so more pages exist");
        assert_eq!(total, 25);

        // Other types were not requested → empty, not an error.
        let (other, more, t) = rows_for(&results, SearchType::Album);
        assert!(other.is_empty());
        assert!(!more);
        assert_eq!(t, 0);
    }

    #[test]
    fn all_six_tabs_are_created() {
        assert_eq!(SearchType::ALL.len(), 6);
        let plurals: Vec<&str> = SearchType::ALL.iter().map(|k| k.plural()).collect();
        assert_eq!(plurals.len(), 6);
        let mut sorted = plurals.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 6, "tab labels must be unique");
    }
}
