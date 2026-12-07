//! Devices — Spotify Connect transfer target picker.
//!
//! Every control here is gated on what the API actually permits:
//! * restricted devices render disabled with a reason,
//! * the whole page degrades to an explanation for non-Premium accounts,
//!   because Connect control requires Premium.

use gtk4::prelude::*;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::SharedContext;
use crate::models::device::Device;
use crate::ui::widgets;

pub fn build(ctx: &SharedContext) -> gtk4::Widget {
    let outer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);

    let title = gtk4::Label::new(Some("Devices"));
    title.set_xalign(0.0);
    title.add_css_class("title-1");
    title.set_margin_start(12);
    title.set_margin_top(18);
    title.set_margin_bottom(6);
    outer.append(&title);

    let subtitle = gtk4::Label::new(Some(
        "Transfer playback between devices signed in to your Spotify account.",
    ));
    subtitle.set_xalign(0.0);
    subtitle.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    subtitle.add_css_class("dim-label");
    subtitle.set_margin_start(12);
    subtitle.set_margin_bottom(4);
    outer.append(&subtitle);

    // Shown only when the account cannot use Connect controls.
    let premium_notice = libadwaita::Banner::new(
        "Connect controls need Spotify Premium. Your account is on the free \
         tier, so devices are listed for reference but cannot be selected.",
    );
    premium_notice.set_margin_start(12);
    premium_notice.set_margin_end(12);
    premium_notice.set_margin_bottom(4);
    premium_notice.set_visible(false);
    outer.append(&premium_notice);

    // ── Actions ───────────────────────────────────────────────────────────
    let refresh = gtk4::Button::with_label("Refresh");
    refresh.add_css_class("pill");
    refresh.set_margin_start(12);
    refresh.set_margin_end(12);
    refresh.set_margin_bottom(8);
    outer.append(&refresh);

    // ── Device list ───────────────────────────────────────────────────────
    let list = widgets::list_box();
    outer.append(&list);

    let status = gtk4::Label::new(Some("Loading devices…"));
    status.set_justify(gtk4::Justification::Center);
    status.add_css_class("dim-label");
    status.set_margin_start(12);
    status.set_margin_end(12);
    status.set_margin_top(8);
    status.set_margin_bottom(8);
    outer.append(&status);

    let state = Rc::new(DeviceState {
        list,
        status,
        premium_notice,
    });

    {
        let ctx = ctx.clone();
        let state = Rc::clone(&state);
        refresh.connect_clicked(move |_| reload(&ctx, &state));
    }

    if ctx.client.is_authenticated() {
        reload(ctx, &state);
    } else {
        // The sidebar reaches this page before sign-in; explain instead of
        // firing a request that can only 401.
        state.status.set_text("Sign in to see your devices.");
    }

    // Signing in later re-fetches the device list.
    {
        let state_for_refresh = Rc::clone(&state);
        ctx.refreshers.borrow_mut().insert(
            "devices".to_string(),
            Box::new(move |ctx| reload(ctx, &state_for_refresh)),
        );
    }

    outer.upcast()
}

/// Widgets a device reload updates.
struct DeviceState {
    list: gtk4::ListBox,
    status: gtk4::Label,
    premium_notice: libadwaita::Banner,
}

/// Fetch the device list and render it.
fn reload(ctx: &SharedContext, state: &Rc<DeviceState>) {
    state.status.set_text("Loading devices…");
    state.status.set_visible(true);
    while let Some(child) = state.list.first_child() {
        state.list.remove(&child);
    }

    let client = Arc::clone(&ctx.client);
    let state = Rc::clone(state);
    let ctx2 = ctx.clone();

    ctx.spawn(
        async move { crate::spotify::Endpoints::new(&client).devices().await },
        move |result| match result {
            Ok(devices) => {
                ctx2.playback.borrow_mut().devices = devices.clone();
                render(&ctx2, &state, &devices);
            }
            Err(e) => {
                state.status.set_text(&e.to_string());
                state.status.set_visible(true);
            }
        },
    );
}

/// Populate the list and apply the Premium gate.
fn render(ctx: &SharedContext, state: &Rc<DeviceState>, devices: &[Device]) {
    let premium = ctx
        .profile
        .borrow()
        .as_ref()
        .is_some_and(|user| user.is_premium());

    // Without a profile we cannot tell, so keep controls enabled and let the
    // API be the authority — it rejects non-Premium transfers with a 403.
    let gate = ctx.profile.borrow().is_some() && !premium;
    state.premium_notice.set_visible(gate);

    state.status.set_visible(devices.is_empty());
    if devices.is_empty() {
        state
            .status
            .set_text("No devices found.\nOpen Spotify on a phone or computer first.");
        return;
    }

    for device in devices {
        let row = build_row(ctx, device, !gate);
        state.list.append(&row);
    }
}

/// One device row with a transfer action.
fn build_row(ctx: &SharedContext, device: &Device, controllable: bool) -> gtk4::ListBoxRow {
    let row = gtk4::ListBoxRow::new();
    row.set_widget_name(device.key());

    let can_control = controllable && device.is_controllable();
    row.set_sensitive(can_control);
    if device.is_restricted {
        row.set_tooltip_text(Some("This device refuses control commands"));
    } else if !controllable {
        row.set_tooltip_text(Some("Connect control requires Spotify Premium"));
    }

    let icon = gtk4::Image::from_icon_name(device.icon_name());
    icon.set_pixel_size(24);

    let name = gtk4::Label::new(Some(&device.name));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    name.set_ellipsize(gtk4::pango::EllipsizeMode::End);

    let kind = device
        .device_type
        .clone()
        .unwrap_or_else(|| "Device".into());
    let detail = gtk4::Label::new(Some(&format!("{kind} · {}", device.volume_label())));
    detail.add_css_class("dim-label");
    detail.add_css_class("caption");

    let text = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.append(&name);
    text.append(&detail);

    let active = gtk4::Image::from_icon_name("object-select-symbolic");
    active.set_visible(device.is_active);
    active.set_tooltip_text(Some("Currently playing here"));

    let action = gtk4::Button::with_label("Connect");
    action.add_css_class("pill");
    action.set_sensitive(can_control && !device.is_active);
    if device.is_active {
        action.set_label("Playing");
    }

    let hbox = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    hbox.set_margin_start(12);
    hbox.set_margin_end(12);
    hbox.set_margin_top(8);
    hbox.set_margin_bottom(8);
    hbox.set_valign(gtk4::Align::Center);
    hbox.append(&icon);
    hbox.append(&text);
    hbox.append(&active);
    hbox.append(&action);
    row.set_child(Some(&hbox));

    if can_control && !device.is_active {
        let ctx = ctx.clone();
        let id = device.id.clone().unwrap_or_default();
        let name = device.name.clone();
        action.connect_clicked(move |_| transfer(&ctx, &id, &name));
    }

    row
}

/// Move playback onto `device_id`.
fn transfer(ctx: &SharedContext, device_id: &str, device_name: &str) {
    if device_id.is_empty() {
        // Some cast devices report no id; the API cannot address them.
        ctx.toast("Spotify did not provide an id for this device");
        return;
    }

    let client = Arc::clone(&ctx.client);
    let id = device_id.to_string();
    let name = device_name.to_string();
    let ctx2 = ctx.clone();
    let id_for_state = id.clone();

    ctx.spawn(
        async move {
            crate::spotify::Endpoints::new(&client)
                .transfer_playback(&id, false)
                .await
        },
        move |result| match result {
            Ok(()) => {
                ctx2.playback.borrow_mut().active_device_id = Some(id_for_state);
                ctx2.toast(format!("Connected to {name}"));
            }
            Err(e) => ctx2.show_error(&e),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricted_devices_are_never_controllable() {
        let device: Device = serde_json::from_str(r#"{"name":"TV","is_restricted":true}"#).unwrap();
        assert!(!device.is_controllable());
    }

    #[test]
    fn device_key_falls_back_to_name() {
        let device: Device = serde_json::from_str(r#"{"name":"Speaker"}"#).unwrap();
        assert_eq!(device.key(), "Speaker");
    }

    #[test]
    fn device_type_maps_to_an_icon() {
        let device: Device =
            serde_json::from_str(r#"{"name":"Phone","type":"Smartphone"}"#).unwrap();
        assert_eq!(device.icon_name(), "phone-symbolic");
    }

    #[test]
    fn volume_label_handles_absent_volume() {
        let device: Device = serde_json::from_str(r#"{"name":"X"}"#).unwrap();
        assert_eq!(device.volume_label(), "—");
    }
}
