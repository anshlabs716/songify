//! Shared application state handed to every page.
//!
//! GTK is single-threaded, so everything here is `Rc`/`RefCell` rather than
//! `Arc`/`Mutex`. Network futures run on the tokio runtime and are marshalled
//! back to this thread by [`crate::runtime::TaskRunner::spawn`], which is why
//! `AppContext` itself is `!Send` and safe to share behind an `Rc`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gtk4::prelude::*;

use crate::error::SongifyError;
use crate::models::device::Device;
use crate::models::playback::PlaybackState;
use crate::models::user::UserProfile;
use crate::runtime::{SharedRunner, TaskRunner};
use crate::settings::Settings;
use crate::spotify::SpotifyClient;

/// Poll interval for playback state, in milliseconds.
///
/// Two seconds balances responsiveness against Development Mode quota burn:
/// a polling client that hammers `/me/player` exhausts its bucket quickly.
pub const PLAYBACK_POLL_MS: u32 = 2000;

/// Snapshot of everything the player bar and queue panel render from.
#[derive(Debug, Default, Clone)]
pub struct PlaybackSnapshot {
    /// `None` when Spotify reported 204 (nothing playing on any device).
    pub state: Option<PlaybackState>,
    pub devices: Vec<Device>,
    /// Device id commands are currently routed to.
    pub active_device_id: Option<String>,
    /// Whether the account can drive playback (`product == "premium"`).
    ///
    /// Starts as a scope guess once authenticated and is refined from the
    /// profile; `false` disables the transport controls in the player bar.
    pub premium: bool,
}

impl PlaybackSnapshot {
    pub fn is_playing(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.is_playing)
    }

    pub fn current_track_name(&self) -> Option<String> {
        self.state
            .as_ref()?
            .item
            .as_ref()
            .map(|i| i.name().to_string())
    }

    pub fn current_subtitle(&self) -> Option<String> {
        self.state.as_ref()?.item.as_ref().map(|i| i.subtitle())
    }

    /// The device commands should target, preferring the device Spotify
    /// reports as active over the last one we remembered.
    pub fn target_device(&self) -> Option<String> {
        self.state
            .as_ref()
            .map(|s| s.device.key().to_string())
            .filter(|k| !k.is_empty())
            .or_else(|| self.active_device_id.clone())
    }
}

/// The shared context.
pub struct AppContext {
    pub runner: SharedRunner,
    pub client: Arc<SpotifyClient>,
    pub settings: Rc<RefCell<Settings>>,

    /// Top-level page switcher, driven by the sidebar.
    pub stack: gtk4::Stack,
    /// Push/pop stack for detail pages (album, artist, playlist).
    pub nav: libadwaita::NavigationView,
    /// Toast host for transient messages.
    pub toasts: libadwaita::ToastOverlay,

    pub playback: Rc<RefCell<PlaybackSnapshot>>,
    pub profile: Rc<RefCell<Option<UserProfile>>>,

    /// Set once the OAuth flow completes, so pages can reactivate.
    pub signed_in: Rc<RefCell<bool>>,

    /// Page-supplied refresh callbacks, run after sign-in so pages that
    /// skipped loading while signed out fill in. Keyed by page name.
    pub refreshers: Rc<RefCell<HashMap<String, RefreshFn>>>,
}

/// Shared handle.
pub type SharedContext = Rc<AppContext>;

/// Page-supplied reload callback (see [`AppContext::refreshers`]).
///
/// Takes the context as an argument instead of capturing it, so registering
/// a callback cannot create an `Rc` cycle through `AppContext`.
pub type RefreshFn = Box<dyn Fn(&SharedContext)>;

impl AppContext {
    /// Build the context. Widgets must already exist in the window.
    pub fn new(
        runner: SharedRunner,
        client: Arc<SpotifyClient>,
        settings: Rc<RefCell<Settings>>,
        stack: gtk4::Stack,
        nav: libadwaita::NavigationView,
        toasts: libadwaita::ToastOverlay,
    ) -> SharedContext {
        let snapshot = if client.is_authenticated() {
            PlaybackSnapshot {
                premium: client.has_scope("user-read-playback-state"),
                ..PlaybackSnapshot::default()
            }
        } else {
            PlaybackSnapshot::default()
        };

        let authenticated = client.is_authenticated();
        Rc::new(Self {
            runner,
            client,
            settings,
            stack,
            nav,
            toasts,
            playback: Rc::new(RefCell::new(snapshot)),
            profile: RefCell::new(None).into(),
            signed_in: RefCell::new(authenticated).into(),
            refreshers: RefCell::new(HashMap::new()).into(),
        })
    }

    /// Run a network future and deliver the result on the UI thread.
    ///
    /// This is the only sanctioned way for a page to perform I/O: it keeps
    /// widget access off the tokio threads and surfaces errors as toasts.
    pub fn spawn<F, T, C>(&self, future: F, on_done: C)
    where
        F: std::future::Future<Output = Result<T, SongifyError>> + Send + 'static,
        T: Send + 'static,
        C: FnOnce(Result<T, SongifyError>) + 'static,
    {
        self.runner.spawn(future, on_done)
    }

    /// Show a transient toast.
    pub fn toast(&self, message: impl Into<String>) {
        let toast = libadwaita::Toast::new(&message.into());
        toast.set_timeout(3);
        self.toasts.add_toast(toast);
    }

    /// Show an error toast, mapping domain errors to useful wording.
    ///
    /// Unsupported operations are deliberately *not* toasted as errors —
    /// plan §C5 says they render as disabled controls instead.
    pub fn show_error(&self, error: &SongifyError) {
        if error.is_unsupported() {
            tracing::debug!("unsupported operation: {error}");
            return;
        }
        let message = match error {
            SongifyError::QuotaExceeded => {
                "Spotify's Development Mode quota is exhausted — try again in a minute".to_string()
            }
            SongifyError::RateLimited {
                retry_after_seconds,
            } if *retry_after_seconds > 0 => {
                format!("Rate limited — retry in {retry_after_seconds}s")
            }
            SongifyError::RateLimited { .. } => "Rate limited — try again shortly".to_string(),
            SongifyError::AuthRequired | SongifyError::TokenExpired => {
                "Your Spotify session expired — sign in again".to_string()
            }
            SongifyError::AccessDenied(reason) => format!("Access denied: {reason}"),
            SongifyError::Unauthorized => {
                "Spotify rejected the request — sign in again".to_string()
            }
            SongifyError::Offline => "No network connection".to_string(),
            SongifyError::Config(msg) => msg.clone(),
            other => other.to_string(),
        };
        tracing::warn!("operation failed: {error}");
        self.toast(message);
    }

    /// Switch the top-level page.
    pub fn show_page(&self, name: &str) {
        self.stack.set_visible_child_name(name);
    }

    /// Push a detail page onto the navigation stack.
    pub fn push_page(&self, page: &impl IsA<libadwaita::NavigationPage>) {
        self.nav.push(page);
    }

    /// Pop the navigation stack back to the top-level page.
    pub fn pop_to_root(&self) {
        while self.nav.visible_page_tag().as_deref() != Some(ROOT_PAGE_TAG) {
            if !self.nav.pop() {
                break;
            }
        }
    }

    /// Fetch the profile once, caching it for header and settings pages.
    pub fn load_profile(self: &SharedContext) {
        if self.profile.borrow().is_some() {
            return;
        }
        // Nothing to load without a session — and no point toasting the
        // first-run boot about it.
        if !self.client.is_authenticated() {
            return;
        }
        let ctx = Rc::clone(self);
        let client = Arc::clone(&self.client);
        self.spawn(
            async move { crate::spotify::Endpoints::new(&client).me().await },
            move |result| match result {
                Ok(user) => {
                    // The account tier decides whether transport controls
                    // work; the initial value is only a scope guess.
                    ctx.playback.borrow_mut().premium = user.is_premium();
                    *ctx.profile.borrow_mut() = Some(user);
                    // The devices page gates its list on Premium, so give
                    // it a reload now that the tier is known.
                    if let Some(refresher) = ctx.refreshers.borrow().get("devices") {
                        refresher(&ctx);
                    }
                }
                Err(e) => ctx.show_error(&e),
            },
        );
    }
}

/// Tag of the navigation view's root page.
pub const ROOT_PAGE_TAG: &str = "root";

/// Build a `SharedRunner` or report the failure.
pub fn build_runner() -> Result<SharedRunner, SongifyError> {
    Ok(Arc::new(TaskRunner::new()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_defaults_to_no_playback() {
        let snap = PlaybackSnapshot::default();
        assert!(!snap.is_playing());
        assert_eq!(snap.current_track_name(), None);
        assert_eq!(snap.current_subtitle(), None);
        assert_eq!(snap.target_device(), None);
    }

    #[test]
    fn snapshot_reads_track_fields() {
        let json = r#"{
            "is_playing": true,
            "item": {"id":"t","name":"Song","uri":"spotify:track:t","type":"track",
                     "artists":[{"id":"a","name":"Artist","uri":"spotify:artist:a"}],
                     "duration_ms":1000,"is_local":false},
            "device": {"id":"dev1","name":"PC","is_active":true}
        }"#;
        let state: PlaybackState = serde_json::from_str(json).unwrap();
        let snap = PlaybackSnapshot {
            state: Some(state),
            active_device_id: Some("other".into()),
            premium: true,
            ..PlaybackSnapshot::default()
        };
        assert!(snap.is_playing());
        assert_eq!(snap.current_track_name().as_deref(), Some("Song"));
        assert_eq!(snap.current_subtitle(), Some("Artist".into()));
        // The device Spotify reports as active wins over our remembered one.
        assert_eq!(snap.target_device().as_deref(), Some("dev1"));
    }

    #[test]
    fn target_device_falls_back_to_remembered_device() {
        let snap = PlaybackSnapshot {
            active_device_id: Some("remembered".into()),
            ..PlaybackSnapshot::default()
        };
        assert_eq!(snap.target_device().as_deref(), Some("remembered"));
    }

    #[test]
    fn target_device_is_none_when_nothing_is_known() {
        let snap = PlaybackSnapshot::default();
        assert_eq!(snap.target_device(), None);
    }

    #[test]
    fn poll_interval_is_two_seconds() {
        assert_eq!(PLAYBACK_POLL_MS, 2000);
    }

    #[test]
    fn root_page_tag_is_stable() {
        assert_eq!(ROOT_PAGE_TAG, "root");
    }

    #[test]
    fn runner_builds_successfully() {
        assert!(build_runner().is_ok());
    }
}
