//! Spotify image objects (album/playlist/artist artwork).

use serde::{Deserialize, Serialize};

/// A single artwork rendition.
///
/// Spotify returns images widest-first, often in three sizes. `height` and
/// `width` are nullable in the wire format, so both are `Option`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    pub url: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

impl Image {
    /// The pixel area, used to pick the best rendition for a target size.
    ///
    /// Returns 0 when dimensions are absent, which sorts such images last —
    /// we never invent a size we were not given.
    pub fn area(&self) -> u64 {
        u64::from(self.width.unwrap_or(0)) * u64::from(self.height.unwrap_or(0))
    }

    /// Pick the smallest image still at least `min_px` wide, falling back to
    /// the smallest available. Returns `None` for an empty list.
    ///
    /// This is what keeps the artwork cache from pulling a 640px image for a
    /// 64px thumbnail.
    pub fn best_for(images: &[Image], min_px: u32) -> Option<&Image> {
        if images.is_empty() {
            return None;
        }
        let mut sorted: Vec<&Image> = images.iter().collect();
        sorted.sort_by_key(|i| i.area());

        sorted
            .iter()
            .copied()
            .find(|i| i.width.unwrap_or(0) >= min_px)
            .or_else(|| sorted.first().copied())
    }

    /// The largest available rendition, for detail views.
    pub fn largest(images: &[Image]) -> Option<&Image> {
        images.iter().max_by_key(|i| i.area())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(url: &str, w: u32) -> Image {
        Image {
            url: url.into(),
            width: Some(w),
            height: Some(w),
        }
    }

    #[test]
    fn best_for_picks_smallest_meeting_minimum() {
        let images = vec![img("big", 640), img("mid", 300), img("small", 64)];
        assert_eq!(
            Image::best_for(&images, 100).map(|i| i.url.as_str()),
            Some("mid")
        );
    }

    #[test]
    fn best_for_falls_back_to_smallest_when_none_large_enough() {
        let images = vec![img("a", 64), img("b", 32)];
        assert_eq!(
            Image::best_for(&images, 640).map(|i| i.url.as_str()),
            Some("b")
        );
    }

    #[test]
    fn best_for_empty_returns_none() {
        assert!(Image::best_for(&[], 100).is_none());
    }

    #[test]
    fn missing_dimensions_sort_last_and_do_not_panic() {
        let sized = Image {
            url: "sized".into(),
            width: Some(64),
            height: Some(64),
        };
        let without_dims = Image {
            url: "unsized".into(),
            width: None,
            height: None,
        };
        let images = vec![without_dims, sized];
        // area() must not panic on None and must rank dimension-less last.
        assert_eq!(
            Image::largest(&images).map(|i| i.url.as_str()),
            Some("sized")
        );
    }

    #[test]
    fn deserializes_without_dimensions() {
        let json = r#"{"url":"https://i.scdn.co/image/x"}"#;
        let i: Image = serde_json::from_str(json).unwrap();
        assert_eq!(i.width, None);
        assert_eq!(i.height, None);
        assert_eq!(i.area(), 0);
    }

    #[test]
    fn largest_prefers_greater_area() {
        let images = vec![img("wide", 640), img("tall", 300)];
        assert_eq!(
            Image::largest(&images).map(|i| i.url.as_str()),
            Some("wide")
        );
    }
}
