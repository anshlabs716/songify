//! Main window: header, sidebar navigation, page stack and player bar.
//!
//! Widget tree:
//!
//! ```text
//! ApplicationWindow
//! └── ToastOverlay                       (toasts)
//!     └── Box (vertical)
//!         ├── HeaderBar                  (title + back button)
//!         ├── NavigationSplitView
//!         │   ├── sidebar: NavigationView → [sidebar list]
//!         │   └── content: NavigationView (nav)
//!         │       └── root page (tag="root")
//!         │           └── Stack          (home/search/library/…)
//!         └── player bar
//! ```
//!
//! Detail pages push onto `nav`, covering the stack while leaving the
//! sidebar and player bar visible so the back button always works. The
//! global header is hidden while a detail page is on top — each detail page
//! carries its own header and back button.

use gtk4::prelude::*;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use crate::app::{build_runner, AppContext, SharedContext};
use crate::auth::token::TokenStore;
use crate::settings;
use crate::spotify::SpotifyClient;
use crate::ui::{self, player_bar};

/// Sidebar destinations, in display order.
///
/// Each entry is `(stack child name, icon, label)`. The names double as the
/// `stack` child names, so switching pages is a single string lookup.
pub const DESTINATIONS: &[(&str, &str, &str)] = &[
    ("home", "user-home-symbolic", "Home"),
    ("search", "edit-find-symbolic", "Search"),
    ("library", "view-app-grid-symbolic", "Your Library"),
    ("queue", "view-list-symbolic", "Queue"),
    ("devices", "audio-speakers-symbolic", "Devices"),
    ("settings", "preferences-system-symbolic", "Settings"),
];

/// Stack child name shown before sign-in.
pub const LOGIN_PAGE: &str = "login";

/// Build the application window and its shared context.
///
/// This is the composition root: it constructs every long-lived widget, wires
/// them into an [`AppContext`], populates the page stack, and presents the
/// window.
pub fn build_window(app: &libadwaita::Application) -> SharedContext {
    let runner = build_runner().expect("async runtime");

    // Settings and client load before any widget exists so a corrupt config
    // degrades to defaults rather than crashing at startup.
    let config = settings::load();
    let tokens = TokenStore::new().ok().and_then(|s| s.load());
    let client_id = config.client_id.clone();
    let client = Arc::new(SpotifyClient::new(client_id, tokens).expect("http client"));
    let settings_rc = Rc::new(RefCell::new(config));

    let window = libadwaita::ApplicationWindow::builder()
        .application(app)
        .title("Songify")
        .default_width(1180)
        .default_height(780)
        .build();

    let toasts = libadwaita::ToastOverlay::new();

    // ── Header ─────────────────────────────────────────────────────────────
    let header = libadwaita::HeaderBar::new();
    header.set_show_title(true);

    let back_button = gtk4::Button::from_icon_name("go-previous-symbolic");
    back_button.set_visible(false);
    back_button.add_css_class("flat");
    back_button.set_tooltip_text(Some("Back"));
    header.pack_start(&back_button);

    let title = gtk4::Label::new(Some("Songify"));
    header.set_title_widget(Some(&title));

    // ── Page stack ─────────────────────────────────────────────────────────
    let stack = gtk4::Stack::new();
    stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
    stack.set_hexpand(true);
    stack.set_vexpand(true);

    // ── Navigation host for detail pages ───────────────────────────────────
    let nav = libadwaita::NavigationView::new();
    let root_page =
        libadwaita::NavigationPage::with_tag(&stack, "Songify", ui::shell::ROOT_PAGE_TAG);
    nav.add(&root_page);

    // ── Sidebar ────────────────────────────────────────────────────────────
    let sidebar_list = gtk4::ListBox::new();
    sidebar_list.set_selection_mode(gtk4::SelectionMode::Single);
    sidebar_list.add_css_class("navigation-sidebar");

    for (name, icon, label) in DESTINATIONS {
        let row = gtk4::ListBoxRow::new();
        row.set_widget_name(name);

        let hbox = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        hbox.set_margin_top(8);
        hbox.set_margin_bottom(8);
        hbox.set_margin_start(12);
        hbox.set_margin_end(12);

        let image = gtk4::Image::from_icon_name(icon);
        let text = gtk4::Label::new(Some(label));
        text.set_xalign(0.0);
        text.set_hexpand(true);

        hbox.append(&image);
        hbox.append(&text);
        row.set_child(Some(&hbox));
        sidebar_list.append(&row);
    }

    let sidebar_scroll = gtk4::ScrolledWindow::new();
    sidebar_scroll.set_policy(gtk4::PolicyType::Never, gtk4::PolicyType::Automatic);
    sidebar_scroll.set_child(Some(&sidebar_list));
    sidebar_scroll.set_vexpand(true);

    let sidebar = libadwaita::NavigationView::new();
    sidebar.add(&libadwaita::NavigationPage::new(&sidebar_scroll, "Songify"));

    // ── Split view ─────────────────────────────────────────────────────────
    //
    // `NavigationSplitView` takes two `NavigationPage`s, each wrapping the
    // navigation host for that pane.
    let split = libadwaita::NavigationSplitView::new();
    split.set_sidebar_width_fraction(0.22);
    split.set_min_sidebar_width(200.0);
    split.set_max_sidebar_width(320.0);
    split.set_collapsed(false);
    split.set_sidebar(Some(&libadwaita::NavigationPage::new(&sidebar, "Sidebar")));
    split.set_content(Some(&libadwaita::NavigationPage::new(&nav, "Content")));

    // ── Assemble ───────────────────────────────────────────────────────────
    let root_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    root_box.set_hexpand(true);
    root_box.set_vexpand(true);
    root_box.append(&header);
    root_box.append(&split);

    toasts.set_child(Some(&root_box));
    window.set_content(Some(&toasts));

    // ── Context ────────────────────────────────────────────────────────────
    let ctx = AppContext::new(
        runner,
        client,
        settings_rc,
        stack.clone(),
        nav.clone(),
        toasts.clone(),
    );

    // ── Player bar ─────────────────────────────────────────────────────────
    //
    // Built after the context exists: the bar renders from the shared
    // playback snapshot, issues commands through the client, and starts the
    // playback poller.
    let bar = player_bar::build(&ctx);
    root_box.append(&bar.root);

    // ── Populate the stack with pages ──────────────────────────────────────
    populate_stack(&ctx, &stack);

    // ── Sidebar → stack switching ──────────────────────────────────────────
    {
        let ctx = ctx.clone();
        let stack = stack.clone();
        sidebar_list.connect_row_selected(move |_list, row| {
            let Some(row) = row else { return };
            let name = row.widget_name();
            if name.is_empty() {
                return;
            }
            // Selecting a destination leaves any pushed detail page behind.
            ctx.pop_to_root();
            stack.set_visible_child_name(&name);
        });
    }

    // ── Header follows the nav stack ───────────────────────────────────────
    //
    // Detail pages carry their own header bar and back button, so the global
    // one is hidden while they are on top. Otherwise two stacked title bars
    // would fight over the same space.
    {
        let header = header.clone();
        let back_button = back_button.clone();
        let nav = nav.clone();
        nav.connect_visible_page_notify(move |view| {
            let at_root = view.visible_page_tag().as_deref() == Some(ROOT_PAGE_TAG);
            header.set_visible(at_root);
            back_button.set_visible(!at_root);
        });
    }
    {
        let nav = nav.clone();
        back_button.connect_clicked(move |_| {
            nav.pop();
        });
    }

    // ── Initial page ───────────────────────────────────────────────────────
    if ctx.client.is_authenticated() {
        ctx.show_page("home");
    } else {
        ctx.show_page(LOGIN_PAGE);
    }

    window.present();
    tracing::debug!("main window built");
    ctx
}

/// Tag of the navigation view's root page.
pub const ROOT_PAGE_TAG: &str = "root";

/// Add every top-level page to the stack.
///
/// Kept separate from [`build_window`] so the widget tree can be constructed
/// and inspected before any page performs I/O.
fn populate_stack(ctx: &SharedContext, stack: &gtk4::Stack) {
    let login = ui::login::build(ctx);
    stack.add_named(&login, Some(LOGIN_PAGE));

    let home = ui::home::build(ctx);
    stack.add_named(&home, Some("home"));

    let search = ui::search::build(ctx);
    stack.add_named(&search, Some("search"));

    let library = ui::library::build(ctx);
    stack.add_named(&library, Some("library"));

    let queue = ui::queue_page::build(ctx);
    stack.add_named(&queue, Some("queue"));

    let devices = ui::devices::build(ctx);
    stack.add_named(&devices, Some("devices"));

    let settings = ui::settings_page::build(ctx);
    stack.add_named(&settings, Some("settings"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_cover_the_plan() {
        let names: Vec<&str> = DESTINATIONS.iter().map(|(n, _, _)| *n).collect();
        for expected in ["home", "search", "library", "queue", "devices", "settings"] {
            assert!(names.contains(&expected), "missing destination {expected}");
        }
        // No unsupported sections (new releases, browse, recommendations).
        for forbidden in ["browse", "new-releases", "recommendations"] {
            assert!(!names.contains(&forbidden), "{forbidden} must not exist");
        }
    }

    #[test]
    fn destinations_have_unique_names_and_labels() {
        let mut names: Vec<&str> = DESTINATIONS.iter().map(|(n, _, _)| *n).collect();
        let before = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), before, "duplicate destination name");

        let mut labels: Vec<&str> = DESTINATIONS.iter().map(|(_, _, l)| *l).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), before, "duplicate destination label");
    }

    #[test]
    fn destinations_all_have_icons() {
        for (name, icon, _) in DESTINATIONS {
            assert!(!icon.is_empty(), "{name} has no icon");
            assert!(
                icon.ends_with("-symbolic"),
                "{name} icon {icon} not symbolic"
            );
        }
    }

    #[test]
    fn login_page_name_is_distinct_from_destinations() {
        assert!(!DESTINATIONS.iter().any(|(n, _, _)| *n == LOGIN_PAGE));
    }

    #[test]
    fn root_page_tag_is_root() {
        assert_eq!(ROOT_PAGE_TAG, "root");
        assert_eq!(crate::app::ROOT_PAGE_TAG, ROOT_PAGE_TAG);
    }
}
