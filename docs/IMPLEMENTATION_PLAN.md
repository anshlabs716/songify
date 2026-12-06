# Songify — Revised Implementation Plan

> Revised after environment inspection and verification against the official
> Spotify Web API documentation (February 2026 Dev Mode changes).
>
- **Status legend:** `VERIFIED` = confirmed against docs/build · `BLOCKED` = cannot proceed yet · `REMOVED` = no longer possible

---

## 0. Standing constraints

| # | Constraint |
|---|---|
| C1 | Rust + GTK4 + Libadwaita. **No** Electron, WebView, embedded browser, or web frontend. |
| C2 | Provider-independent: no forge (GitHub/GitLab/Codeberg) hardcoded in logic, metadata or config. |
| C3 | Spotify **Development Mode** = personal/beta deployment: **5-user allowlist**, **Premium owner**. No promise of unrestricted public integration. |
| C4 | No unofficial endpoints, scraping, DRM circumvention, or fabricated functionality. |
| C5 | Unsupported features are **visibly disabled with an explanation**, never faked. |
| C6 | Lyrics are out of scope. |

---

## 1. Spotify API feasibility (verified)

Source: [Feb 2026 migration guide](https://developer.spotify.com/documentation/web-api/tutorials/february-2026-migration-guide),
[changelog](https://developer.spotify.com/documentation/web-api/references/changes/february-2026),
[quota modes](https://developer.spotify.com/documentation/web-api/concepts/quota-modes).

### 1.1 Removed — must not be built `REMOVED`

| Spec § | Feature | Endpoint |
|---|---|---|
| §5 | New releases | `GET /browse/new-releases` |
| §5 | Recommendations / made-for-you | no surviving equivalent |
| §5 | Discovery sections | `GET /browse/categories` |
| §7 | Artist popular tracks | `GET /artists/{id}/top-tracks` |
| — | Batch fetch | `GET /tracks`, `/albums`, `/artists`, `/episodes`, `/shows` |
| — | `popularity`, `followers` fields | removed from Track/Album/Artist |

### 1.2 Degrade gracefully `VERIFIED`

| Feature | Status |
|---|---|
| Artist biography | Never existed in Web API — omit (§7 already says "if officially available") |
| Related artists | **Deprecated** — attempt, fall back to hidden section on failure |
| Search `limit` | max **10**, default 5 → paginate via `offset` |

### 1.3 Fully supported `VERIFIED`

- **Player/Connect (§8):** `play`, `pause`, `seek`, `next`, `previous`, `shuffle`, `repeat`, `volume`, `devices`, `transfer`, `currently-playing`
- **Library:** saved tracks/albums/shows/episodes (renamed → `PUT/DELETE /me/library`)
- **Personalisation:** `GET /me/top/{type}`, `GET /me/player/recently-played`, `GET /me/following`
- **Playlists:** create, get, add/remove/reorder items
- **Queue:** `GET /me/player/queue`, `POST /me/player/queue` (add)

---

## 2. Investigation: saving the queue as a playlist → **FEASIBLE** `VERIFIED`

There is no single endpoint, but the three-call composition works:

```
1. GET  /me/player/queue            → { currently_playing, queue: [...] }
                                        each item exposes `uri`
2. POST /me/playlists               → creates playlist, returns id
3. POST /playlists/{id}/items       → inserts URIs (max 100 per request)
```

**Required scopes:** `user-read-playback-state`, `user-read-currently-playing`,
`playlist-modify-public`, `playlist-modify-private`.

**Edge cases handled:**
- Queue items are `TrackObject | EpisodeObject` — both carry `uri`; both are valid playlist items.
- **Local files** (`is_local: true`, `spotify:local:` URIs) **cannot** be added to a playlist → filtered out, with a visible count of skipped items.
- `POST /playlists/{id}/items` caps at **100 URIs/request** → chunked.
- Empty queue → action disabled with tooltip.

---

## 3. Queue reorder vs. playlist reorder (item 11)

Two different things with two different capability levels:

| Operation | Endpoint | Capability |
|---|---|---|
| **Reorder items in a playlist** | `PUT /playlists/{id}/items` with `range_start`, `insert_before`, `range_length`, `snapshot_id` | ✅ **Supported** |
| **Clear/replace a playlist's items** | `PUT /playlists/{id}/items` with `uris` | ✅ **Supported** |
| **Reorder the active playback queue** | *none exists* | ❌ **Unavailable** |
| **Clear the active playback queue** | *none exists* | ❌ **Unavailable** |
| **Add to the active queue** | `POST /me/player/queue` | ✅ Supported (append only) |

**UI consequence:** the Playlist editor gets working drag-reorder + clear. The
Queue panel's reorder/clear controls are rendered **disabled with a tooltip**
stating Spotify exposes no such endpoint.

---

## 4. Home screen (item 4)

| Section | Endpoint | Status |
|---|---|---|
| Recently played | `GET /me/player/recently-played` | ✅ |
| Top artists | `GET /me/top/artists` | ✅ |
| Top tracks | `GET /me/top/tracks` | ✅ |
| Saved library (tracks/albums) | `GET /me/tracks`, `GET /me/albums` | ✅ |
| Followed artists | `GET /me/following?type=artist` | ✅ |

All five are real user data. **No invented recommendations.**

---

## 5. Module structure

```
src/
├── main.rs            GTK bootstrap
├── app.rs             Application shell, navigation
├── ui/                GTK widgets only — no API calls directly
├── spotify/           API client, endpoints, pagination
├── auth/              OAuth 2.0 Authorization Code + PKCE
├── playback/          Playback abstraction + Spotify Connect
├── library/           Saved music & playlists
├── search/            Search + debounce + pagination (limit ≤10)
├── queue/             Queue view/add + save-as-playlist
├── settings/          XDG config
├── cache/             Artwork & response cache (XDG cache)
├── notifications/     Desktop notifications
├── integrations/      MPRIS, media keys
├── models/            Shared data models (forge-agnostic)
└── error.rs           Unified error type
```

**Layering rule:** `ui` → business logic → `spotify`. `models` depends on nothing.
`spotify` never imports `gtk`.

---

## 6. Phases

| Phase | Scope | Compile-testable without full UI? |
|---|---|---|
| **1** | Project skeleton, deps, design system, GTK shell, `models`, `settings`, `error` | ✅ Yes |
| **2** | Sidebar, Home, Search, Artist/Album pages, playback bar | partial |
| **3** | OAuth PKCE, API client, profile, library, playlists | ✅ client is headless |
| **4** | Playback abstraction, Connect, devices, queue | ✅ |
| **5** | MPRIS, notifications, media keys, tray | ✅ |
| **6** | Caching, errors, tests, packaging, docs | ✅ |

Each phase ends with `cargo fmt`, `cargo clippy`, `cargo test`, `cargo build`.

---

## 7. Deployment reality (item 3)

Songify in Development Mode is a **personal/beta app**:

- Max **5 authenticated users**, each must be allowlisted by the owner.
- Owner's Spotify account **must remain Premium** or the app stops working.
- Requests count against **quota buckets** → `429 QUOTA_EXCEEDED` is a normal,
  handled condition, not a crash.
- **Extended Quota Mode is unreachable** for an individual: requires a registered
  organisation, launched service and **250k MAU**.

Documentation and UI copy must state this plainly. No marketing language implying
public availability.
