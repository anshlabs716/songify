//! Pagination primitives.
//!
//! Spotify's February 2026 changes make pagination load-bearing rather than
//! optional:
//!
//! * `GET /search` `limit` maximum dropped **50 → 10** (default 20 → 5),
//! * batch fetch endpoints were removed, so list endpoints are the only way
//!   to walk a collection.
//!
//! [`Page`] mirrors Spotify's paging object exactly, and [`Pager`] drives
//! offset-based iteration with an explicit stop condition.

use serde::{Deserialize, Serialize};

/// Spotify's standard paging object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub previous: Option<String>,
}

// Manual impl so `Page<T>: Default` holds for every `T`, not only
// `T: Default` — required by `#[serde(default)]` on optional page fields.
impl<T> Default for Page<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            total: 0,
            limit: 0,
            offset: 0,
            next: None,
            previous: None,
        }
    }
}

impl<T> Page<T> {
    /// Whether another page can be requested.
    ///
    /// Prefers the server-supplied `next` link; falls back to arithmetic so a
    /// response that omits `next` still paginates correctly.
    pub fn has_next(&self) -> bool {
        if self.next.is_some() {
            return true;
        }
        self.offset + (self.items.len() as u32) < self.total
    }

    /// The offset for the following page, if any.
    pub fn next_offset(&self) -> Option<u32> {
        self.has_next().then(|| {
            self.offset
                .saturating_add(self.items.len() as u32)
                .max(self.limit)
        })
    }
}

/// The maximum `limit` accepted by `GET /search` after February 2026.
///
/// Exposed as a named constant so no call site can accidentally pass 20 or 50
/// and receive a `400` from Spotify.
pub const SEARCH_MAX_LIMIT: u32 = 10;

/// Spotify's default `limit` for search (reduced from 20 to 5).
pub const SEARCH_DEFAULT_LIMIT: u32 = 5;

/// Clamp a requested search page size into the API's permitted range.
pub fn clamp_search_limit(requested: u32) -> u32 {
    requested.clamp(1, SEARCH_MAX_LIMIT)
}

/// Offset-based pager over a sequence of [`Page`]s.
#[derive(Debug, Clone)]
pub struct Pager {
    pub offset: u32,
    pub limit: u32,
    finished: bool,
}

impl Pager {
    pub fn new(limit: u32) -> Self {
        Self {
            offset: 0,
            limit: clamp_search_limit(limit),
            finished: false,
        }
    }

    /// Start paging search results at the API's default page size.
    pub fn for_search() -> Self {
        Self::new(SEARCH_DEFAULT_LIMIT)
    }

    /// Feed a received page in; marks the pager finished when exhausted.
    pub fn observe<T>(&mut self, page: &Page<T>) {
        if !page.has_next() {
            self.finished = true;
        } else {
            self.offset = page.offset.saturating_add(page.items.len() as u32);
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Reset to the beginning (used when a new search query is issued).
    pub fn reset(&mut self) {
        self.offset = 0;
        self.finished = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(items: usize, offset: u32, total: u32) -> Page<String> {
        Page {
            items: (0..items).map(|i| format!("item-{i}")).collect(),
            total,
            limit: 10,
            offset,
            next: None,
            previous: None,
        }
    }

    #[test]
    fn search_limit_is_clamped_to_ten() {
        assert_eq!(clamp_search_limit(50), 10);
        assert_eq!(clamp_search_limit(1000), 10);
        assert_eq!(clamp_search_limit(20), 10);
        assert_eq!(clamp_search_limit(10), 10);
    }

    #[test]
    fn search_limit_clamps_lower_bound() {
        assert_eq!(clamp_search_limit(0), 1);
        assert_eq!(clamp_search_limit(5), 5);
    }

    #[test]
    fn constants_match_february_2026_api() {
        assert_eq!(SEARCH_MAX_LIMIT, 10);
        assert_eq!(SEARCH_DEFAULT_LIMIT, 5);
    }

    #[test]
    fn has_next_when_more_records_remain() {
        // offset 0, 10 items, total 25 -> more to fetch
        assert!(page(10, 0, 25).has_next());
        // offset 20, 5 items, total 25 -> exhausted
        assert!(!page(5, 20, 25).has_next());
    }

    #[test]
    fn has_next_prefers_server_next_link() {
        let mut p = page(10, 0, 10);
        p.next = Some("https://api.spotify.com/v1/search?offset=10".into());
        assert!(p.has_next());
    }

    #[test]
    fn next_offset_advances_by_items_received() {
        let p = page(10, 0, 30);
        assert_eq!(p.next_offset(), Some(10));
    }

    #[test]
    fn next_offset_none_when_exhausted() {
        let p = page(5, 20, 25);
        assert_eq!(p.next_offset(), None);
    }

    #[test]
    fn pager_stops_when_page_is_exhausted() {
        let mut pager = Pager::for_search();
        assert!(!pager.is_finished());

        let last = page(5, 20, 25);
        pager.observe(&last);
        assert!(pager.is_finished());
    }

    #[test]
    fn pager_advances_offset_across_pages() {
        let mut pager = Pager::new(10);
        let first = page(10, 0, 30);
        pager.observe(&first);
        assert_eq!(pager.offset, 10);
        assert!(!pager.is_finished());

        let second = page(10, 10, 30);
        pager.observe(&second);
        assert_eq!(pager.offset, 20);
    }

    #[test]
    fn pager_reset_returns_to_start() {
        let mut pager = Pager::new(10);
        pager.observe(&page(10, 0, 30));
        pager.reset();
        assert_eq!(pager.offset, 0);
        assert!(!pager.is_finished());
    }

    #[test]
    fn page_deserializes_with_missing_paging_fields() {
        // Some responses omit `next`/`previous` entirely.
        let json = r#"{"items":["a"],"total":1,"limit":10,"offset":0}"#;
        let p: Page<String> = serde_json::from_str(json).unwrap();
        assert_eq!(p.items.len(), 1);
        assert_eq!(p.next, None);
        assert!(!p.has_next());
    }
}
