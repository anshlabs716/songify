//! Typed Spotify endpoint wrappers.
//!
//! One method per Web API call the app uses, keeping URL/query construction
//! out of the UI layer. Endpoints removed in February 2026 (new releases,
//! browse categories, artist top tracks, batch fetches) are **absent** — see
//! `docs/IMPLEMENTATION_PLAN.md` §1.1.

use serde::de::DeserializeOwned;
use serde::Serialize;

use super::client::SpotifyClient;
use crate::error::SongifyError;
use crate::models::album::Album;
use crate::models::artist::Artist;
use crate::models::device::Device;
use crate::models::episode::Episode;
use crate::models::library::{PlaylistItem, RecentlyPlayed, SavedAlbum, SavedEpisode, SavedTrack};
use crate::models::pager::Page;
use crate::models::playback::{CurrentlyPlaying, PlaybackState};
use crate::models::playlist::Playlist;
use crate::models::queue::Queue;
use crate::models::search::SearchResults;
use crate::models::show::Show;
use crate::models::track::Track;
use crate::models::user::UserProfile;

/// Default page size for list endpoints.
pub const DEFAULT_LIMIT: u32 = 50;
/// Maximum page size Spotify accepts for most list endpoints.
pub const MAX_LIMIT: u32 = 50;

/// Spotify's paging object wrapper for endpoints that return `{"items": [...]}`.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Items<T> {
    pub items: Vec<T>,
}

/// Result of adding items to a playlist.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct AddItemsResult {
    #[serde(default)]
    pub snapshot_id: String,
}

/// Result of reordering playlist items.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct ReorderResult {
    #[serde(default)]
    pub snapshot_id: String,
}

/// Playlist details payload for create/update.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaylistDetails<'a> {
    pub name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public: Option<bool>,
}

/// The set of typed endpoints Songify calls.
pub struct Endpoints<'a> {
    client: &'a SpotifyClient,
}

impl<'a> Endpoints<'a> {
    pub fn new(client: &'a SpotifyClient) -> Self {
        Self { client }
    }

    // ── Profile ────────────────────────────────────────────────────────────

    /// `GET /me`
    pub async fn me(&self) -> Result<UserProfile, SongifyError> {
        self.client.get("/me", &[]).await
    }

    // ── Home: the five real user-data sections ────────────────────────────

    /// `GET /me/player/recently-played`
    ///
    /// Entries arrive wrapped as `{track, played_at}`, so the element type is
    /// [`RecentlyPlayedItem`], not a bare [`Track`].
    pub async fn recently_played(&self, limit: u32) -> Result<RecentlyPlayed, SongifyError> {
        self.client
            .get(
                "/me/player/recently-played",
                &[("limit", limit.to_string())],
            )
            .await
    }

    /// `GET /me/top/artists`
    pub async fn top_artists(&self, limit: u32, offset: u32) -> Result<Page<Artist>, SongifyError> {
        self.client
            .get(
                "/me/top/artists",
                &[
                    ("limit", limit.to_string()),
                    ("offset", offset.to_string()),
                    ("time_range", "medium_term".to_string()),
                ],
            )
            .await
    }

    /// `GET /me/top/tracks`
    pub async fn top_tracks(&self, limit: u32, offset: u32) -> Result<Page<Track>, SongifyError> {
        self.client
            .get(
                "/me/top/tracks",
                &[
                    ("limit", limit.to_string()),
                    ("offset", offset.to_string()),
                    ("time_range", "medium_term".to_string()),
                ],
            )
            .await
    }

    /// `GET /me/tracks` — saved tracks.
    pub async fn saved_tracks(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Page<SavedTrack>, SongifyError> {
        self.client
            .get(
                "/me/tracks",
                &[("limit", limit.to_string()), ("offset", offset.to_string())],
            )
            .await
    }

    /// `GET /me/albums` — saved albums.
    pub async fn saved_albums(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Page<SavedAlbum>, SongifyError> {
        self.client
            .get(
                "/me/albums",
                &[("limit", limit.to_string()), ("offset", offset.to_string())],
            )
            .await
    }

    /// `GET /me/following?type=artist` — followed artists.
    ///
    /// Spotify returns a non-standard envelope here (`{artists: {items, ...}}`),
    /// handled by [`FollowedArtists`].
    pub async fn followed_artists(&self, limit: u32) -> Result<FollowedArtists, SongifyError> {
        let page: FollowedArtists = self
            .client
            .get(
                "/me/following",
                &[("type", "artist".to_string()), ("limit", limit.to_string())],
            )
            .await?;
        Ok(page)
    }

    // ── Search ─────────────────────────────────────────────────────────────

    /// `GET /search` — `limit` is clamped to 10 (Feb 2026 maximum).
    pub async fn search(
        &self,
        query: &str,
        types: &[&str],
        limit: u32,
        offset: u32,
    ) -> Result<SearchResults, SongifyError> {
        let limit = crate::models::pager::clamp_search_limit(limit);
        let mut q = Vec::with_capacity(types.len() * 8);
        let joined = types.join(",");
        q.push(("q", query.to_string()));
        q.push(("type", joined));
        q.push(("limit", limit.to_string()));
        q.push(("offset", offset.to_string()));
        self.client.get("/search", &q).await
    }

    // ── Details ────────────────────────────────────────────────────────────

    /// `GET /tracks/{id}`
    pub async fn track(&self, id: &str) -> Result<Track, SongifyError> {
        self.client.get(&format!("/tracks/{id}"), &[]).await
    }

    /// `GET /albums/{id}`
    pub async fn album(&self, id: &str) -> Result<Album, SongifyError> {
        self.client.get(&format!("/albums/{id}"), &[]).await
    }

    /// `GET /albums/{id}/tracks`
    pub async fn album_tracks(
        &self,
        id: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<Track>, SongifyError> {
        self.client
            .get(
                &format!("/albums/{id}/tracks"),
                &[("limit", limit.to_string()), ("offset", offset.to_string())],
            )
            .await
    }

    /// `GET /artists/{id}`
    pub async fn artist(&self, id: &str) -> Result<Artist, SongifyError> {
        self.client.get(&format!("/artists/{id}"), &[]).await
    }

    /// `GET /artists/{id}/albums`
    pub async fn artist_albums(
        &self,
        id: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<Album>, SongifyError> {
        self.client
            .get(
                &format!("/artists/{id}/albums"),
                &[
                    ("limit", limit.to_string()),
                    ("offset", offset.to_string()),
                    ("include_groups", "album,single,compilation".to_string()),
                ],
            )
            .await
    }

    /// `GET /artists/{id}/related-artists` — **deprecated** but still live.
    ///
    /// Callers must hide the section on failure rather than error the page.
    pub async fn related_artists(&self, id: &str) -> Result<Vec<Artist>, SongifyError> {
        #[derive(serde::Deserialize)]
        struct Related {
            #[serde(default)]
            artists: Vec<Artist>,
        }
        let r: Related = self
            .client
            .get(&format!("/artists/{id}/related-artists"), &[])
            .await?;
        Ok(r.artists)
    }

    /// `GET /shows/{id}`
    pub async fn show(&self, id: &str) -> Result<Show, SongifyError> {
        self.client.get(&format!("/shows/{id}"), &[]).await
    }

    /// `GET /shows/{id}/episodes`
    pub async fn show_episodes(
        &self,
        id: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<Episode>, SongifyError> {
        self.client
            .get(
                &format!("/shows/{id}/episodes"),
                &[("limit", limit.to_string()), ("offset", offset.to_string())],
            )
            .await
    }

    /// `GET /episodes/{id}`
    pub async fn episode(&self, id: &str) -> Result<Episode, SongifyError> {
        self.client.get(&format!("/episodes/{id}"), &[]).await
    }

    // ── Playlists ──────────────────────────────────────────────────────────

    /// `GET /me/playlists`
    pub async fn my_playlists(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Page<Playlist>, SongifyError> {
        self.client
            .get(
                "/me/playlists",
                &[("limit", limit.to_string()), ("offset", offset.to_string())],
            )
            .await
    }

    /// `GET /playlists/{id}`
    pub async fn playlist(&self, id: &str) -> Result<Playlist, SongifyError> {
        self.client.get(&format!("/playlists/{id}"), &[]).await
    }

    /// `GET /playlists/{id}/items`
    pub async fn playlist_items(
        &self,
        id: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Page<PlaylistItem>, SongifyError> {
        self.client
            .get(
                &format!("/playlists/{id}/items"),
                &[("limit", limit.to_string()), ("offset", offset.to_string())],
            )
            .await
    }

    /// `POST /users/{user}/playlists` — create a playlist.
    pub async fn create_playlist(
        &self,
        user_id: &str,
        details: &PlaylistDetails<'_>,
    ) -> Result<Playlist, SongifyError> {
        self.client
            .post(&format!("/users/{user_id}/playlists"), &[], Some(details))
            .await
    }

    /// `POST /playlists/{id}/items` — append items (max 100 per request).
    pub async fn add_playlist_items(
        &self,
        id: &str,
        uris: &[String],
        position: Option<u32>,
    ) -> Result<AddItemsResult, SongifyError> {
        debug_assert!(uris.len() <= 100, "Spotify caps additions at 100 URIs");
        let mut q = vec![("position", position.unwrap_or(0).to_string())];
        if position.is_none() {
            q.clear();
        }
        #[derive(Serialize)]
        struct Body<'a> {
            uris: &'a [String],
            #[serde(skip_serializing_if = "Option::is_none")]
            position: Option<u32>,
        }
        let body = Body { uris, position };
        self.client
            .post(&format!("/playlists/{id}/items"), &q, Some(&body))
            .await
    }

    /// `PUT /playlists/{id}/items` — replace, or reorder when a range is given.
    ///
    /// This is the **supported** playlist reorder path (plan §3).
    pub async fn replace_playlist_items(
        &self,
        id: &str,
        uris: &[String],
        snapshot_id: Option<&str>,
    ) -> Result<ReorderResult, SongifyError> {
        #[derive(Serialize)]
        struct Body<'a> {
            uris: &'a [String],
            #[serde(skip_serializing_if = "Option::is_none")]
            snapshot_id: Option<&'a str>,
        }
        let body = Body { uris, snapshot_id };
        self.client
            .put(&format!("/playlists/{id}/items"), &[], Some(&body))
            .await
    }

    /// `PUT /playlists/{id}/items` with a range — move items within a playlist.
    pub async fn reorder_playlist_items(
        &self,
        id: &str,
        range_start: u32,
        insert_before: u32,
        range_length: u32,
        snapshot_id: Option<&str>,
    ) -> Result<ReorderResult, SongifyError> {
        #[derive(Serialize)]
        struct Body<'a> {
            range_start: u32,
            insert_before: u32,
            range_length: u32,
            #[serde(skip_serializing_if = "Option::is_none")]
            snapshot_id: Option<&'a str>,
        }
        let body = Body {
            range_start,
            insert_before,
            range_length,
            snapshot_id,
        };
        self.client
            .put(&format!("/playlists/{id}/items"), &[], Some(&body))
            .await
    }

    /// `DELETE /playlists/{id}/items` — remove items by position.
    pub async fn remove_playlist_items(
        &self,
        id: &str,
        positions: &[(u32, u32)],
        snapshot_id: Option<&str>,
    ) -> Result<ReorderResult, SongifyError> {
        #[derive(Serialize)]
        struct Range {
            start: u32,
            length: u32,
        }
        #[derive(Serialize)]
        struct Body<'a> {
            ranges: Vec<Range>,
            #[serde(skip_serializing_if = "Option::is_none")]
            snapshot_id: Option<&'a str>,
        }
        let body = Body {
            ranges: positions
                .iter()
                .map(|(start, length)| Range {
                    start: *start,
                    length: *length,
                })
                .collect(),
            snapshot_id,
        };
        self.client
            .delete(&format!("/playlists/{id}/items"), &[], Some(&body))
            .await
    }

    /// `PUT /playlists/{id}` — rename / change description.
    pub async fn update_playlist_details(
        &self,
        id: &str,
        details: &PlaylistDetails<'_>,
    ) -> Result<(), SongifyError> {
        let _: () = self
            .client
            .put(&format!("/playlists/{id}"), &[], Some(details))
            .await?;
        Ok(())
    }

    // ── Library ────────────────────────────────────────────────────────────

    /// `PUT /me/tracks` — save tracks.
    pub async fn save_tracks(&self, ids: &[String]) -> Result<(), SongifyError> {
        let body = serde_json::json!({ "ids": ids });
        self.client.put_unit("/me/tracks", &[], Some(&body)).await?;
        Ok(())
    }

    /// `DELETE /me/tracks` — remove saved tracks.
    pub async fn remove_saved_tracks(&self, ids: &[String]) -> Result<(), SongifyError> {
        let body = serde_json::json!({ "ids": ids });
        self.client
            .delete_unit("/me/tracks", &[], Some(&body))
            .await?;
        Ok(())
    }

    /// `PUT /me/albums` — save albums.
    pub async fn save_albums(&self, ids: &[String]) -> Result<(), SongifyError> {
        let body = serde_json::json!({ "ids": ids });
        self.client.put_unit("/me/albums", &[], Some(&body)).await?;
        Ok(())
    }

    /// `DELETE /me/albums` — remove saved albums.
    pub async fn remove_saved_albums(&self, ids: &[String]) -> Result<(), SongifyError> {
        let body = serde_json::json!({ "ids": ids });
        self.client
            .delete_unit("/me/albums", &[], Some(&body))
            .await?;
        Ok(())
    }

    /// `GET /me/albums/contains` — whether albums are saved.
    pub async fn albums_contain(&self, ids: &[String]) -> Result<Vec<bool>, SongifyError> {
        self.client
            .get("/me/albums/contains", &[("ids", ids.join(","))])
            .await
    }

    /// `GET /me/tracks/contains` — whether tracks are saved.
    pub async fn tracks_contain(&self, ids: &[String]) -> Result<Vec<bool>, SongifyError> {
        self.client
            .get("/me/tracks/contains", &[("ids", ids.join(","))])
            .await
    }

    /// `PUT /me/following` — follow artists.
    pub async fn follow_artists(&self, ids: &[String]) -> Result<(), SongifyError> {
        let body = serde_json::json!({ "ids": ids, "type": "artist" });
        self.client
            .put_unit("/me/following", &[], Some(&body))
            .await?;
        Ok(())
    }

    /// `DELETE /me/following` — unfollow artists.
    pub async fn unfollow_artists(&self, ids: &[String]) -> Result<(), SongifyError> {
        let body = serde_json::json!({ "ids": ids, "type": "artist" });
        self.client
            .delete_unit("/me/following", &[], Some(&body))
            .await?;
        Ok(())
    }

    /// `GET /me/following/contains` — whether artists are followed.
    pub async fn artists_contain(&self, ids: &[String]) -> Result<Vec<bool>, SongifyError> {
        self.client
            .get(
                "/me/following/contains",
                &[("ids", ids.join(",")), ("type", "artist".to_string())],
            )
            .await
    }

    /// `GET /me/episodes` — saved episodes.
    pub async fn saved_episodes(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Page<SavedEpisode>, SongifyError> {
        self.client
            .get(
                "/me/episodes",
                &[("limit", limit.to_string()), ("offset", offset.to_string())],
            )
            .await
    }

    /// `GET /me/shows` — saved shows.
    pub async fn saved_shows(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Page<crate::models::show::SavedShow>, SongifyError> {
        self.client
            .get(
                "/me/shows",
                &[("limit", limit.to_string()), ("offset", offset.to_string())],
            )
            .await
    }

    // ── Playback / Connect ────────────────────────────────────────────────

    /// `GET /me/player` — full playback state (204 when idle).
    pub async fn playback_state(&self) -> Result<Option<PlaybackState>, SongifyError> {
        let text = self
            .client
            .request_raw(reqwest::Method::GET, "/me/player", &[], None::<&()>)
            .await?;
        if text.is_empty() {
            return Ok(None);
        }
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| SongifyError::InvalidResponse(e.to_string()))
    }

    /// `GET /me/player/currently-playing`
    pub async fn currently_playing(&self) -> Result<Option<CurrentlyPlaying>, SongifyError> {
        let text = self
            .client
            .request_raw(
                reqwest::Method::GET,
                "/me/player/currently-playing",
                &[],
                None::<&()>,
            )
            .await?;
        if text.is_empty() {
            return Ok(None);
        }
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| SongifyError::InvalidResponse(e.to_string()))
    }

    /// `GET /me/player/devices`
    pub async fn devices(&self) -> Result<Vec<Device>, SongifyError> {
        #[derive(serde::Deserialize)]
        struct R {
            #[serde(default)]
            devices: Vec<Device>,
        }
        let r: R = self.client.get("/me/player/devices", &[]).await?;
        Ok(r.devices)
    }

    /// `PUT /me/player` — start/resume playback.
    #[allow(clippy::too_many_arguments)]
    pub async fn play(
        &self,
        device_id: Option<&str>,
        context_uri: Option<&str>,
        uris: Option<&[String]>,
        offset: Option<u32>,
        position_ms: Option<u64>,
    ) -> Result<(), SongifyError> {
        #[derive(Serialize)]
        struct Body<'a> {
            #[serde(skip_serializing_if = "Option::is_none")]
            context_uri: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            uris: Option<&'a [String]>,
            #[serde(skip_serializing_if = "Option::is_none")]
            offset: Option<Offset>,
            #[serde(skip_serializing_if = "Option::is_none")]
            position_ms: Option<u64>,
        }
        #[derive(Serialize)]
        struct Offset {
            position: u32,
        }

        let body = Body {
            context_uri,
            uris,
            offset: offset.map(|position| Offset { position }),
            position_ms,
        };

        let mut q: Vec<(&str, String)> = Vec::new();
        if let Some(d) = device_id {
            q.push(("device_id", d.to_string()));
        }
        self.client.put_unit("/me/player", &q, Some(&body)).await?;
        Ok(())
    }

    /// `PUT /me/player/pause`
    pub async fn pause(&self, device_id: Option<&str>) -> Result<(), SongifyError> {
        let q = device_id
            .map(|d| vec![("device_id", d.to_string())])
            .unwrap_or_default();
        self.client
            .put_unit("/me/player/pause", &q, None::<&()>)
            .await?;
        Ok(())
    }

    /// `POST /me/player/next`
    pub async fn next(&self, device_id: Option<&str>) -> Result<(), SongifyError> {
        let q = device_id
            .map(|d| vec![("device_id", d.to_string())])
            .unwrap_or_default();
        self.client
            .post_unit("/me/player/next", &q, None::<&()>)
            .await?;
        Ok(())
    }

    /// `POST /me/player/previous`
    pub async fn previous(&self, device_id: Option<&str>) -> Result<(), SongifyError> {
        let q = device_id
            .map(|d| vec![("device_id", d.to_string())])
            .unwrap_or_default();
        self.client
            .post_unit("/me/player/previous", &q, None::<&()>)
            .await?;
        Ok(())
    }

    /// `PUT /me/player/seek?position_ms=`
    pub async fn seek(
        &self,
        position_ms: u64,
        device_id: Option<&str>,
    ) -> Result<(), SongifyError> {
        let mut q = vec![("position_ms", position_ms.to_string())];
        if let Some(d) = device_id {
            q.push(("device_id", d.to_string()));
        }
        self.client
            .put_unit("/me/player/seek", &q, None::<&()>)
            .await?;
        Ok(())
    }

    /// `PUT /me/player/volume?volume_percent=`
    pub async fn set_volume(
        &self,
        percent: u8,
        device_id: Option<&str>,
    ) -> Result<(), SongifyError> {
        let mut q = vec![("volume_percent", percent.to_string())];
        if let Some(d) = device_id {
            q.push(("device_id", d.to_string()));
        }
        self.client
            .put_unit("/me/player/volume", &q, None::<&()>)
            .await?;
        Ok(())
    }

    /// `PUT /me/player/shuffle?state=`
    pub async fn set_shuffle(
        &self,
        state: bool,
        device_id: Option<&str>,
    ) -> Result<(), SongifyError> {
        let mut q = vec![("state", state.to_string())];
        if let Some(d) = device_id {
            q.push(("device_id", d.to_string()));
        }
        self.client
            .put_unit("/me/player/shuffle", &q, None::<&()>)
            .await?;
        Ok(())
    }

    /// `PUT /me/player/repeat?state=`
    pub async fn set_repeat(
        &self,
        state: crate::models::playback::RepeatState,
        device_id: Option<&str>,
    ) -> Result<(), SongifyError> {
        let mut q = vec![("state", state.api_value().to_string())];
        if let Some(d) = device_id {
            q.push(("device_id", d.to_string()));
        }
        self.client
            .put_unit("/me/player/repeat", &q, None::<&()>)
            .await?;
        Ok(())
    }

    /// `PUT /me/player` with `device_ids` — transfer playback (Connect).
    pub async fn transfer_playback(&self, device_id: &str, play: bool) -> Result<(), SongifyError> {
        #[derive(Serialize)]
        struct Body<'a> {
            device_ids: Vec<&'a str>,
            play: bool,
        }
        let body = Body {
            device_ids: vec![device_id],
            play,
        };
        self.client.put_unit("/me/player", &[], Some(&body)).await?;
        Ok(())
    }

    // ── Queue ──────────────────────────────────────────────────────────────

    /// `GET /me/player/queue`
    pub async fn queue(&self) -> Result<Queue, SongifyError> {
        self.client.get("/me/player/queue", &[]).await
    }

    /// `POST /me/player/queue?uri=` — append one item to the queue.
    pub async fn add_to_queue(
        &self,
        uri: &str,
        device_id: Option<&str>,
    ) -> Result<(), SongifyError> {
        let mut q = vec![("uri", uri.to_string())];
        if let Some(d) = device_id {
            q.push(("device_id", d.to_string()));
        }
        self.client
            .post_unit("/me/player/queue", &q, None::<&()>)
            .await?;
        Ok(())
    }

    // ── Queue → playlist composition (plan §2) ────────────────────────────

    /// Save the current queue as a new playlist.
    ///
    /// Composed from three real endpoints — there is no single call:
    /// `GET /me/player/queue` → `POST /users/{id}/playlists` →
    /// `POST /playlists/{id}/items` (chunked at 100 URIs).
    ///
    /// Local files are filtered out; `skipped` reports how many were omitted.
    pub async fn save_queue_as_playlist(
        &self,
        name: &str,
        description: Option<&str>,
        public: bool,
    ) -> Result<QueueSaveReport, SongifyError> {
        let queue = self.queue().await?;
        let uris = queue.playlistable_uris();
        let skipped = queue.skipped_count();

        if uris.is_empty() {
            return Err(if skipped > 0 {
                SongifyError::LocalFileNotPlaylistable
            } else {
                SongifyError::Unsupported("the playback queue is empty")
            });
        }

        let me = self.me().await?;
        let details = PlaylistDetails {
            name,
            description,
            public: Some(public),
        };
        let playlist = self.create_playlist(&me.id, &details).await?;

        // Spotify caps POST /playlists/{id}/items at 100 URIs per request.
        let mut added = 0usize;
        for chunk in uris.chunks(100) {
            self.add_playlist_items(&playlist.id, chunk, None).await?;
            added += chunk.len();
        }

        Ok(QueueSaveReport {
            playlist_id: playlist.id,
            playlist_name: playlist.name,
            added,
            skipped_local: skipped,
        })
    }
}

/// Outcome of saving the queue as a playlist.
#[derive(Debug, Clone, PartialEq)]
pub struct QueueSaveReport {
    pub playlist_id: String,
    pub playlist_name: String,
    pub added: usize,
    /// Queue entries omitted because local files cannot be playlist items.
    pub skipped_local: usize,
}

/// `GET /me/following?type=artist` response envelope.
///
/// Unlike every other list endpoint Spotify wraps this in `{artists: {...}}`
/// rather than a bare paging object.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
pub struct FollowedArtists {
    #[serde(default)]
    pub artists: Page<Artist>,
}

/// Convenience: run a closure against `Endpoints`.
pub async fn with_endpoints<R, F, Fut>(client: &SpotifyClient, f: F) -> Result<R, SongifyError>
where
    F: FnOnce(Endpoints<'_>) -> Fut,
    Fut: std::future::Future<Output = Result<R, SongifyError>>,
{
    f(Endpoints::new(client)).await
}

/// Helper for building a `Page<T>` from a raw items response.
pub fn page_from_items<T: DeserializeOwned>(items: Vec<T>, total: u32) -> Page<T> {
    Page {
        items,
        total,
        limit: DEFAULT_LIMIT,
        offset: 0,
        next: None,
        previous: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_max_limits_match_api() {
        assert_eq!(DEFAULT_LIMIT, 50);
        assert_eq!(MAX_LIMIT, 50);
    }

    #[test]
    fn playlist_details_skips_none_fields() {
        let d = PlaylistDetails {
            name: "Test",
            description: None,
            public: None,
        };
        let json = serde_json::to_string(&d).unwrap();
        assert_eq!(json, r#"{"name":"Test"}"#);

        let d2 = PlaylistDetails {
            name: "Test",
            description: Some("desc"),
            public: Some(false),
        };
        let json2 = serde_json::to_string(&d2).unwrap();
        assert!(json2.contains(r#""description":"desc""#));
        assert!(json2.contains(r#""public":false"#));
    }

    #[test]
    fn followed_artists_envelope_parses() {
        let json = r#"{
            "artists": {
                "items": [{"id":"a","name":"A","uri":"spotify:artist:a"}],
                "total": 1, "limit": 20, "offset": 0
            }
        }"#;
        let f: FollowedArtists = serde_json::from_str(json).expect("envelope must parse");
        assert_eq!(f.artists.items.len(), 1);
        assert_eq!(f.artists.total, 1);
    }

    #[test]
    fn followed_artists_parses_when_empty() {
        let json = r#"{"artists":{"items":[],"total":0,"limit":20,"offset":0}}"#;
        let f: FollowedArtists = serde_json::from_str(json).unwrap();
        assert!(f.artists.items.is_empty());
    }

    #[test]
    fn add_items_result_parses_snapshot() {
        let json = r#"{"snapshot_id":"abc123"}"#;
        let r: AddItemsResult = serde_json::from_str(json).unwrap();
        assert_eq!(r.snapshot_id, "abc123");
    }

    #[test]
    fn add_items_result_tolerates_missing_snapshot() {
        let r: AddItemsResult = serde_json::from_str("{}").unwrap();
        assert_eq!(r.snapshot_id, "");
    }

    #[test]
    fn reorder_result_parses() {
        let r: ReorderResult = serde_json::from_str(r#"{"snapshot_id":"s1"}"#).unwrap();
        assert_eq!(r.snapshot_id, "s1");
    }

    #[test]
    fn items_envelope_parses() {
        let json = r#"{"items":[{"id":"t","name":"N","uri":"spotify:track:t","artists":[],"is_local":false}]}"#;
        let r: Items<Track> = serde_json::from_str(json).unwrap();
        assert_eq!(r.items.len(), 1);
    }

    #[test]
    fn page_from_items_builds_page() {
        let page = page_from_items(vec!["a".to_string(), "b".to_string()], 42);
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.total, 42);
        assert_eq!(page.limit, DEFAULT_LIMIT);
    }

    #[test]
    fn queue_save_report_fields() {
        let report = QueueSaveReport {
            playlist_id: "p1".into(),
            playlist_name: "Queue".into(),
            added: 97,
            skipped_local: 3,
        };
        assert_eq!(report.added + report.skipped_local, 100);
        assert_eq!(report.playlist_id, "p1");
    }
}
