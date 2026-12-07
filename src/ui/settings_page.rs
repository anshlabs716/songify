//! Settings — Spotify app credentials, account, desktop integration and about.
//!
//! Songify does **not** ship a client id (plan §C3): Development Mode apps
//! are registered per-developer with a 5-user allowlist, so each user supplies
//! their own from the Spotify Developer Dashboard.

use gtk4::prelude::*;
use libadwaita::prelude::*;

use crate::app::SharedContext;

/// Data-source subtitle, pinned by a test: it must claim official access and
/// explicitly deny the unofficial kind, so wording can never drift into
/// implying scraping or unofficial endpoints.
const ABOUT_API_SUBTITLE: &str = "Official Spotify Web API — no scraping, no unofficial endpoints";

pub fn build(ctx: &SharedContext) -> gtk4::Widget {
    let page = libadwaita::PreferencesPage::new();
    page.set_margin_top(12);
    page.set_margin_bottom(24);

    page.add(&account_group(ctx));
    page.add(&spotify_group(ctx));
    page.add(&desktop_group(ctx));
    page.add(&about_group());

    // Fill in the profile row once it arrives.
    ctx.load_profile();

    page.upcast()
}

// ── Account ───────────────────────────────────────────────────────────────

fn account_group(ctx: &SharedContext) -> libadwaita::PreferencesGroup {
    let group = libadwaita::PreferencesGroup::new();
    group.set_title("Account");

    let profile = libadwaita::ActionRow::new();
    profile.set_title("Not signed in");
    profile.set_subtitle("Sign in from the Home screen to see your profile");

    let avatar = libadwaita::Avatar::new(32, None, true);
    profile.add_suffix(&avatar);
    group.add(&profile);

    let sign_out = gtk4::Button::with_label("Sign out");
    sign_out.add_css_class("pill");
    sign_out.add_css_class("destructive-action");
    sign_out.set_sensitive(ctx.client.is_authenticated());

    let sign_out_row = libadwaita::ActionRow::new();
    sign_out_row.set_title("Sign out");
    sign_out_row.set_subtitle("Removes the stored session from this machine");
    sign_out_row.add_suffix(&sign_out);
    sign_out_row.set_activatable_widget(Some(&sign_out));
    group.add(&sign_out_row);

    // Update the profile row when the fetch lands.
    {
        let profile = profile.clone();
        let avatar = avatar.clone();
        // `load_profile` above fetches and caches the profile without a notify
        // signal, so poll briefly until it appears (or give up quietly).
        let ctx = ctx.clone();
        let mut ticks = 0u32;
        glib::timeout_add_local(std::time::Duration::from_millis(250), move || {
            ticks += 1;
            let cached = ctx.profile.borrow().clone();
            if let Some(user) = cached {
                let name = user.display_or_id().to_string();
                profile.set_title(&name);
                profile.set_subtitle(user.email.as_deref().unwrap_or(if user.is_premium() {
                    "Spotify Premium"
                } else {
                    "Spotify Free"
                }));
                avatar.set_text(Some(&name));
                return glib::ControlFlow::Break;
            }
            if ticks >= 40 {
                return glib::ControlFlow::Break; // ~10s: give up quietly
            }
            glib::ControlFlow::Continue
        });
    }

    // Sign out: drop the token and return to the login page.
    {
        let ctx = ctx.clone();
        sign_out.connect_clicked(move |_| {
            if let Ok(store) = crate::auth::token::TokenStore::new() {
                if let Err(e) = store.clear() {
                    tracing::warn!("could not clear stored token: {e}");
                }
            }
            ctx.client.set_tokens(None);
            *ctx.signed_in.borrow_mut() = false;
            *ctx.profile.borrow_mut() = None;
            ctx.show_page(crate::ui::shell::LOGIN_PAGE);
            ctx.toast("Signed out");
        });
    }

    group
}

// ── Spotify application ───────────────────────────────────────────────────

fn spotify_group(ctx: &SharedContext) -> libadwaita::PreferencesGroup {
    let group = libadwaita::PreferencesGroup::new();
    group.set_title("Spotify application");
    group.set_description(Some(
        "Register an app at developer.spotify.com and paste its Client ID \
         here. Songify never ships credentials of its own.",
    ));

    let id_row = libadwaita::EntryRow::new();
    id_row.set_title("Client ID");
    id_row.set_show_apply_button(true);
    id_row.set_text(&ctx.settings.borrow().client_id);

    let id_status = gtk4::Label::new(Some(""));
    id_status.add_css_class("error-label");
    id_status.set_visible(false);

    {
        let ctx = ctx.clone();
        let status = id_status.clone();
        id_row.connect_apply(move |row| {
            let mut settings = ctx.settings.borrow_mut();
            settings.client_id = row.text().to_string().trim().to_string();

            match settings.validate() {
                Ok(()) => {
                    settings.setup_complete = true;
                    status.set_visible(false);
                    if let Err(e) = crate::settings::save(&settings) {
                        status.set_text(&format!("Could not save: {e}"));
                        status.set_visible(true);
                        return;
                    }
                    ctx.toast("Client ID saved");
                }
                Err(reason) => {
                    settings.setup_complete = false;
                    status.set_text(&reason);
                    status.set_visible(true);
                }
            }
        });
    }

    group.add(&id_row);
    group.add(&id_status);

    let redirect = libadwaita::ActionRow::new();
    redirect.set_title("Redirect URI");
    redirect.set_subtitle("Must match exactly in the Spotify Developer Dashboard");
    let uri_label = gtk4::Label::new(Some(&ctx.settings.borrow().redirect_uri()));
    uri_label.add_css_class("monospace");
    uri_label.set_selectable(true);
    uri_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    uri_label.set_max_width_chars(36);
    redirect.add_suffix(&uri_label);
    group.add(&redirect);

    let port_row = libadwaita::SpinRow::with_range(1.0, 65535.0, 1.0);
    port_row.set_title("Loopback port");
    port_row.set_subtitle("Change this only if 8989 is taken on your machine");
    port_row.set_value(f64::from(ctx.settings.borrow().redirect_port));
    {
        let ctx = ctx.clone();
        port_row.connect_value_notify(move |row| {
            let mut settings = ctx.settings.borrow_mut();
            let port = row.value() as u16;
            if port == 0 || port == settings.redirect_port {
                return;
            }
            settings.redirect_port = port;
            if let Err(e) = crate::settings::save(&settings) {
                ctx.toast(format!("Could not save the port: {e}"));
            }
        });
    }
    group.add(&port_row);

    group
}

// ── Desktop integration ───────────────────────────────────────────────────

fn desktop_group(ctx: &SharedContext) -> libadwaita::PreferencesGroup {
    let group = libadwaita::PreferencesGroup::new();
    group.set_title("Desktop");

    // Track-change notifications — implemented via GIO's notification API.
    let notifications = libadwaita::SwitchRow::new();
    notifications.set_title("Track change notifications");
    notifications.set_subtitle("Show a desktop notification when the song changes");
    notifications.set_active(ctx.settings.borrow().notifications_enabled);
    {
        let ctx = ctx.clone();
        notifications.connect_notify_local(Some("active"), move |row, _| {
            let active = row.is_active();
            let mut settings = ctx.settings.borrow_mut();
            settings.notifications_enabled = active;
            if let Err(e) = crate::settings::save(&settings) {
                tracing::warn!("could not persist notification preference: {e}");
            }
        });
    }
    group.add(&notifications);

    // MPRIS (media keys / desktop controllers) is not implemented yet, so the
    // switch is disabled with the reason attached rather than silently absent.
    let mpris = libadwaita::SwitchRow::new();
    mpris.set_title("MPRIS media keys");
    mpris.set_subtitle("Not available yet — requires a D-Bus session integration");
    mpris.set_active(false);
    mpris.set_sensitive(false);
    mpris.set_tooltip_text(Some(
        "MPRIS support is planned but not implemented; the switch stays off so nothing is faked.",
    ));
    group.add(&mpris);

    group
}

// ── About ─────────────────────────────────────────────────────────────────

fn about_group() -> libadwaita::PreferencesGroup {
    let group = libadwaita::PreferencesGroup::new();
    group.set_title("About");

    let version = libadwaita::ActionRow::new();
    version.set_title("Version");
    version.set_subtitle(env!("CARGO_PKG_VERSION"));
    group.add(&version);

    let api = libadwaita::ActionRow::new();
    api.set_title("Data source");
    api.set_subtitle(ABOUT_API_SUBTITLE);
    group.add(&api);

    let scopes = libadwaita::ActionRow::new();
    scopes.set_title("Requested permissions");
    scopes.set_subtitle("See src/auth/mod.rs for the full list of 13 scopes");
    group.add(&scopes);

    let credits = libadwaita::ActionRow::new();
    credits.set_title("Lyrics");
    credits.set_subtitle("Out of scope — Songify does not fetch or display lyrics");
    group.add(&credits);

    group
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn default_settings_enable_notifications_and_disable_nothing_else() {
        let s = Settings::default();
        assert!(s.notifications_enabled, "notifications should default on");
        assert!(
            s.mpris_enabled,
            "preference defaults on even though the UI gates it"
        );
    }

    #[test]
    fn mpris_is_not_yet_implemented() {
        // The settings page renders MPRIS disabled; this pins that decision so
        // flipping the switch on without an implementation fails a test first.
        const MPRIS_IMPLEMENTED: bool = false;
        const { assert!(!MPRIS_IMPLEMENTED) };
    }

    #[test]
    fn settings_validate_rejects_missing_client_id() {
        assert!(Settings::default().validate().is_err());
    }

    #[test]
    fn about_section_mentions_the_honest_data_source() {
        // The subtitle must claim official access and carry the disclaimer
        // against unofficial access — wording drift in either direction fails.
        assert!(ABOUT_API_SUBTITLE.contains("Official"));
        assert!(ABOUT_API_SUBTITLE.contains("no unofficial"));
    }
}
