# Songify

A native Spotify desktop client for Linux, written in Rust with **GTK4** and
**Libadwaita**. No Electron, no WebView, no embedded browser — just the
official Spotify Web API and the platform's own toolkit.

Songify is **provider-independent**: nothing in the codebase hardcodes a
forge, mirror or hosting provider for updates or documentation.

## Features

- **Home** — recently played, top artists, top tracks, saved library and
  followed artists, straight from your Spotify account.
- **Search** — one query across tracks, albums, artists, playlists, shows
  and episodes, with pagination (Spotify caps Dev Mode search at 10 results
  per request).
- **Your Library** — saved playlists, albums, tracks, shows, episodes and
  followed artists, each paging independently.
- **Detail pages** — album, artist, playlist and show, with artwork,
  playable track lists, save/unsave and shuffle.
- **Playback** — play/pause, next/previous, seek, volume, shuffle, repeat,
  and a live playback bar.
- **Spotify Connect** — see your devices and transfer playback between them
  (requires a Premium account, per Spotify's rules).
- **Queue** — view the playback queue, re-queue items, and **save the queue
  as a playlist** (local files are filtered out, as Spotify requires).
- **Playlist editing** — reorder items in playlists you own or collaborate
  on.
- **Desktop notifications** — a `gio::Notification` on track change,
  toggleable in Settings.

## What is deliberately not supported

Spotify removed or restricted several endpoints in its February 2026
Development Mode changes, and Songify refuses to fake anything. These
features are **shown disabled with an explanation**:

- **MPRIS / media keys / tray** — not implemented yet; the Settings row is
  disabled and says so.
- **Playback-queue reordering** — the Web API cannot reorder the playback
  queue (playlist reordering *is* supported and works).
- **Lyrics** — out of scope; no unofficial sources are used.
- **Recommendations, browse categories, new releases** — endpoints removed.
- **Artist top tracks and biography** — endpoints removed; artist pages
  show related artists instead (that endpoint is deprecated and degrades
  gracefully).
- **Batch fetches and `popularity`/`followers` fields** — removed.

## Development Mode reality

Songify does **not ship a Spotify Client ID**. Development Mode apps are
registered per-developer with a **5-user allowlist**, so each user supplies
their own from the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard):

1. Create an app (any name/type).
2. Add `http://127.0.0.1:8989/callback` as a redirect URI (the port is
   configurable in Settings).
3. Paste the Client ID into Songify's setup screen and sign in (PKCE, no
   client secret, no password ever leaves your machine).

Further constraints, which apply to *any* Development Mode app:

- The app owner's Spotify account **must remain Premium**.
- At most **5 allowlisted users** may authenticate.
- Quota buckets return `429 QUOTA_EXCEEDED`; Songify treats this as
  "try again shortly", never as a crash.

This is a personal/beta app, not a publicly distributable service.

## Building

Dependencies (Debian/Ubuntu package names):

```sh
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libssl-dev
```

Then:

```sh
cargo build --release
cargo test          # full suite, headless-safe
cargo fmt --check
cargo clippy --all-targets
```

Run in place with `cargo run`, or install manually:

```sh
install -Dm755 target/release/songify ~/.local/bin/songify
install -Dm644 data/dev.anshlabs.Songify.desktop ~/.local/share/applications/
install -Dm644 data/dev.anshlabs.Songify.svg ~/.local/share/icons/hicolor/scalable/apps/
install -Dm644 data/dev.anshlabs.Songify.metainfo.xml ~/.local/share/metainfo/
```

## Data & privacy

- Tokens are stored in your config directory with owner-only permissions.
- Artwork is cached under `~/.cache/songify/artwork/` (evicted after
  90 days).
- All requests go directly to `api.spotify.com` — no third-party servers.

## License

GPL-3.0-or-later — see [LICENSE](LICENSE).
