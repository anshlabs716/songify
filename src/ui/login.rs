//! First-run setup and Spotify sign-in.
//!
//! Two states share one page:
//! * **Setup** — the user pastes their Client Development Dashboard id.
//! * **Sign-in** — a button starts the PKCE flow and opens the browser.
//!
//! Songify never ships a client id (plan §C3): Development Mode apps are
//! registered per-developer with a 5-user allowlist, so each user supplies
//! their own.

use gtk4::prelude::*;
use libadwaita::prelude::*;

use crate::app::SharedContext;
use crate::auth::{self, Pkce, TokenStore};
use crate::spotify::client::TOKEN_URL;

/// Build the login/setup page.
pub fn build(ctx: &SharedContext) -> gtk4::Widget {
    let page = libadwaita::StatusPage::new();
    page.set_icon_name(Some("music-note-symbolic"));
    page.set_title("Connect to Spotify");
    page.set_description(Some(
        "Songify uses the official Spotify Web API.\n\
         Enter the Client ID from your own Spotify app to begin.",
    ));

    let form = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    form.set_halign(gtk4::Align::Center);
    form.set_margin_top(24);
    form.set_width_request(360);

    // ── Client ID entry ────────────────────────────────────────────────────
    let id_row = libadwaita::EntryRow::new();
    id_row.set_title("Client ID");
    id_row.set_text(&ctx.settings.borrow().client_id);
    id_row.set_show_apply_button(true);

    let id_group = libadwaita::PreferencesGroup::new();
    id_group.add(&id_row);
    id_group.set_width_request(360);

    let hint = gtk4::Label::new(Some(
        "Find it at developer.spotify.com → your app → Client ID.\n\
         Redirect URI must be exactly:",
    ));
    hint.set_justify(gtk4::Justification::Center);
    hint.add_css_class("dim-label");
    hint.add_css_class("caption");

    let redirect = gtk4::Label::new(Some(&ctx.settings.borrow().redirect_uri()));
    redirect.add_css_class("monospace");
    redirect.set_selectable(true);
    redirect.set_justify(gtk4::Justification::Center);

    // ── Status line ────────────────────────────────────────────────────────
    let status = gtk4::Label::new(Some(""));
    status.set_justify(gtk4::Justification::Center);
    status.add_css_class("error-label");
    status.set_wrap(true);
    status.set_visible(false);

    // ── Sign-in button ─────────────────────────────────────────────────────
    let sign_in = gtk4::Button::with_label("Sign in with Spotify");
    sign_in.add_css_class("suggested-action");
    sign_in.add_css_class("pill");
    sign_in.set_halign(gtk4::Align::Center);
    sign_in.set_margin_top(8);
    sign_in.set_width_request(220);

    let spinner = gtk4::Spinner::new();
    spinner.set_visible(false);

    form.append(&id_group);
    form.append(&hint);
    form.append(&redirect);
    form.append(&status);
    form.append(&sign_in);
    form.append(&spinner);

    page.set_child(Some(&form));

    // ── Apply Client ID ────────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let status = status.clone();
        let sign_in = sign_in.clone();
        id_row.connect_apply(move |row| {
            let mut settings = ctx.settings.borrow_mut();
            settings.client_id = row.text().to_string().trim().to_string();

            match settings.validate() {
                Ok(()) => {
                    settings.setup_complete = true;
                    if let Err(e) = crate::settings::save(&settings) {
                        show_status(&status, &format!("Could not save settings: {e}"));
                        return;
                    }
                    hide_status(&status);
                    sign_in.set_sensitive(true);
                    tracing::info!("client id saved");
                }
                Err(reason) => {
                    settings.setup_complete = false;
                    show_status(&status, &reason);
                    sign_in.set_sensitive(false);
                }
            }
        });
    }

    // ── Start sign-in ──────────────────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let status = status.clone();
        let sign_in = sign_in.clone();
        let spinner = spinner.clone();
        let id_row = id_row.clone();

        // Clone the button out: the handler below moves `sign_in` itself.
        let sign_in_click = sign_in.clone();
        sign_in_click.connect_clicked(move |_| {
            // Re-read the entry in case the user typed without pressing Enter.
            let mut settings = ctx.settings.borrow_mut();
            settings.client_id = id_row.text().to_string().trim().to_string();
            if let Err(reason) = settings.validate() {
                show_status(&status, &reason);
                return;
            }
            settings.setup_complete = true;
            if let Err(e) = crate::settings::save(&settings) {
                show_status(&status, &format!("Could not save settings: {e}"));
                return;
            }
            let port = settings.redirect_port;
            drop(settings);

            hide_status(&status);
            sign_in.set_sensitive(false);
            sign_in.set_label("Waiting for Spotify…");
            spinner.set_visible(true);
            spinner.start();

            let ctx = ctx.clone();
            let status = status.clone();
            let sign_in = sign_in.clone();
            let spinner = spinner.clone();

            // The browser round-trip happens off the UI thread; the PKCE
            // verifier is generated first. Only `Send` data (strings, the
            // PKCE pair, the port) crosses that boundary — GTK widgets never
            // do, so the result comes back over a channel that the main
            // context polls.
            let pkce = Pkce::generate();
            let client_id = ctx.client.client_id().to_string();
            let redirect_uri = crate::settings::redirect_uri_for_port(port);

            let (tx, rx) =
                std::sync::mpsc::channel::<Result<crate::auth::token::TokenSet, String>>();
            std::thread::spawn(move || {
                let outcome = blocking_authorization(&client_id, &redirect_uri, &pkce, port);
                let _ = tx.send(outcome);
            });

            glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
                use std::sync::mpsc::TryRecvError;
                match rx.try_recv() {
                    Ok(Ok(tokens)) => {
                        complete_sign_in(&ctx, &status, &sign_in, &spinner, tokens);
                        glib::ControlFlow::Break
                    }
                    Ok(Err(message)) => {
                        finish_with_error(&ctx, &status, &sign_in, &spinner, &message);
                        glib::ControlFlow::Break
                    }
                    Err(TryRecvError::Disconnected) => {
                        finish_with_error(
                            &ctx,
                            &status,
                            &sign_in,
                            &spinner,
                            "The sign-in worker stopped unexpectedly",
                        );
                        glib::ControlFlow::Break
                    }
                    Err(TryRecvError::Empty) => glib::ControlFlow::Continue,
                }
            });
        });
    }

    // Initial sensitivity.
    sign_in.set_sensitive(ctx.settings.borrow().is_ready());

    page.upcast()
}

/// Run the blocking PKCE dance on a worker thread.
///
/// Everything here runs off the UI thread: opening the browser, waiting for
/// the loopback redirect, and exchanging the code. It touches **no widgets**
/// — the caller polls the returned value on the main context and updates the
/// UI there, which is why only `Send` data crosses the thread boundary.
fn blocking_authorization(
    client_id: &str,
    redirect_uri: &str,
    pkce: &Pkce,
    port: u16,
) -> Result<crate::auth::token::TokenSet, String> {
    let url = auth::authorize_url(client_id, redirect_uri, pkce);
    tracing::info!("starting oauth flow on port {port}");

    open_browser(&url).map_err(|e| format!("Could not open a browser: {e}"))?;

    // Spotify allows a generous window; the loopback listener is one-shot.
    let outcome = crate::auth::server::wait_for_redirect(port, std::time::Duration::from_secs(180));

    let Some(outcome) = outcome else {
        return Err(
            "Timed out waiting for Spotify — check the redirect URI matches the one shown above"
                .to_string(),
        );
    };

    let code = match outcome {
        crate::auth::server::RedirectOutcome::Success { code } => code,
        crate::auth::server::RedirectOutcome::Denied { error, description } => {
            let detail = description.unwrap_or_default();
            return Err(format!("Spotify denied the request: {error} {detail}"));
        }
    };

    exchange_code(client_id, redirect_uri, &code, &pkce.verifier).map_err(|e| e.to_string())
}

/// Persist a fresh token set and move the UI into the signed-in state.
///
/// Runs on the main context (called from the poller), so widget access is
/// safe here.
fn complete_sign_in(
    ctx: &SharedContext,
    status: &gtk4::Label,
    sign_in: &gtk4::Button,
    spinner: &gtk4::Spinner,
    tokens: crate::auth::token::TokenSet,
) {
    match TokenStore::new() {
        Ok(store) => match store.save(&tokens) {
            Ok(()) => {
                ctx.client.set_tokens(Some(tokens));
                *ctx.signed_in.borrow_mut() = true;
                finish_ok(ctx, sign_in, spinner);
            }
            Err(e) => finish_with_error(
                ctx,
                status,
                sign_in,
                spinner,
                &format!("Could not save the session: {e}"),
            ),
        },
        Err(e) => finish_with_error(
            ctx,
            status,
            sign_in,
            spinner,
            &format!("Could not reach the config directory: {e}"),
        ),
    }
}

/// Exchange an authorization code for a token set.
fn exchange_code(
    client_id: &str,
    redirect_uri: &str,
    code: &str,
    verifier: &str,
) -> Result<crate::auth::token::TokenSet, crate::error::SongifyError> {
    let agent = ureq::Agent::new_with_defaults();
    let response = agent
        .post(TOKEN_URL)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send_form([
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("client_id", client_id),
            ("code_verifier", verifier),
        ])
        .map_err(|e| crate::error::SongifyError::Transport(e.to_string()))?;

    let status = response.status();
    let body = response
        .into_body()
        .read_to_string()
        .map_err(|e| crate::error::SongifyError::Transport(e.to_string()))?;

    if !(200..300).contains(&status.as_u16()) {
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
        let err = parsed
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("unknown_error");
        return Err(auth::map_token_error(err));
    }

    let raw: crate::auth::token::TokenResponse =
        serde_json::from_str(&body).map_err(crate::error::SongifyError::Json)?;
    Ok(crate::auth::token::TokenSet::from_response(
        &raw,
        crate::auth::token::now_unix(),
    ))
}

/// Open the system browser at `url`.
fn open_browser(url: &str) -> Result<(), String> {
    // Prefer xdg-open on Linux; fall back to a few common alternatives.
    for candidate in ["xdg-open", "gio", "gnome-open", "kde-open"] {
        let mut cmd = std::process::Command::new(candidate);
        if candidate == "gio" {
            cmd.arg("open");
        }
        cmd.arg(url);
        match cmd.spawn() {
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("no browser opener found (tried xdg-open, gio, gnome-open, kde-open)".into())
}

fn show_status(label: &gtk4::Label, text: &str) {
    label.set_text(text);
    label.set_visible(true);
}

fn hide_status(label: &gtk4::Label) {
    label.set_text("");
    label.set_visible(false);
}

fn finish_with_error(
    ctx: &SharedContext,
    status: &gtk4::Label,
    sign_in: &gtk4::Button,
    spinner: &gtk4::Spinner,
    message: &str,
) {
    let message = message.to_string();
    tracing::warn!("sign-in failed: {message}");
    let status = status.clone();
    let sign_in = sign_in.clone();
    let spinner = spinner.clone();
    glib::spawn_future_local(async move {
        spinner.set_visible(false);
        sign_in.set_label("Sign in with Spotify");
        sign_in.set_sensitive(true);
        show_status(&status, &message);
    });
    let _ = ctx;
}

fn finish_ok(ctx: &SharedContext, sign_in: &gtk4::Button, spinner: &gtk4::Spinner) {
    let sign_in = sign_in.clone();
    let spinner = spinner.clone();
    let ctx = ctx.clone();
    glib::spawn_future_local(async move {
        spinner.set_visible(false);
        sign_in.set_label("Signed in");
        ctx.toast("Signed in to Spotify");
        ctx.load_profile();
        // Reload pages that skipped loading while signed out.
        for refresh in ctx.refreshers.borrow().values() {
            refresh(&ctx);
        }
        ctx.show_page("home");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn settings_validate_rejects_empty_id() {
        let s = Settings::default();
        assert!(s.validate().is_err());
    }

    #[test]
    fn settings_validate_accepts_hex_id() {
        let s = Settings {
            client_id: "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6".into(),
            setup_complete: true,
            ..Settings::default()
        };
        assert!(s.validate().is_ok());
        assert!(s.is_ready());
    }

    #[test]
    fn redirect_uri_is_stable() {
        assert_eq!(
            crate::settings::redirect_uri_for_port(8989),
            "http://127.0.0.1:8989/callback"
        );
    }

    #[test]
    fn pkce_pair_is_generated_for_flow() {
        let pkce = Pkce::generate();
        assert!(!pkce.verifier.is_empty());
        assert!(!pkce.challenge.is_empty());
    }
}
