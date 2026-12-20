use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Box as GtkBox, Label, Orientation, Overlay, Paned};
use libadwaita as adw;

use super::{
    set_sidebar_visible, BrowserHeaderBar, BrowserSidebar, DownloadsPopover, FindBar, OmniboxPopup,
    OverviewState, PermissionBar, SearchEnginePopover, ShieldPopover, TabOverviewDock,
    TranslatePopover, WindowBanners,
};
use crate::browser::DownloadManager;

/// Top notification banner bar with primary action and dismiss buttons.
pub(crate) struct ActionBanner {
    pub(crate) revealer: gtk4::Revealer,
    pub(crate) label: Label,
    pub(crate) primary_button: gtk4::Button,
    pub(crate) dismiss_button: gtk4::Button,
}

impl ActionBanner {
    /// Builds a slide-down top banner bar with primary and dismiss buttons.
    pub(crate) fn new(
        label_text: &str,
        primary_text: &str,
        dismiss_text: &str,
        banner_class: &str,
        label_class: &str,
        primary_btn_class: &str,
    ) -> Self {
        let label = Label::new(Some(label_text));
        label.add_css_class(label_class);
        label.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        label.set_halign(gtk4::Align::Center);
        label.set_margin_start(12);
        label.set_margin_end(12);
        label.set_can_target(false);

        let left_spacer = GtkBox::new(Orientation::Horizontal, 0);
        left_spacer.set_hexpand(true);
        left_spacer.set_can_target(false);

        let right_spacer = GtkBox::new(Orientation::Horizontal, 0);
        right_spacer.set_hexpand(true);
        right_spacer.set_can_target(false);

        let dismiss_button = gtk4::Button::with_label(dismiss_text);
        dismiss_button.add_css_class("take-restore-dismiss-btn");
        dismiss_button.set_focus_on_click(false);

        let primary_button = gtk4::Button::with_label(primary_text);
        primary_button.add_css_class(primary_btn_class);
        primary_button.set_focus_on_click(false);

        let actions_box = GtkBox::new(Orientation::Horizontal, 8);
        actions_box.set_valign(gtk4::Align::Center);
        actions_box.append(&dismiss_button);
        actions_box.append(&primary_button);

        let bar = GtkBox::new(Orientation::Horizontal, 8);
        bar.add_css_class(banner_class);
        bar.set_hexpand(true);
        bar.append(&left_spacer);
        bar.append(&label);
        bar.append(&right_spacer);
        bar.append(&actions_box);

        let revealer = gtk4::Revealer::new();
        revealer.set_transition_type(gtk4::RevealerTransitionType::SlideDown);
        revealer.set_transition_duration(150);
        revealer.set_child(Some(&bar));
        revealer.set_reveal_child(false);
        revealer.set_can_target(false);
        revealer.set_visible(false);

        Self {
            revealer,
            label,
            primary_button,
            dismiss_button,
        }
    }

    /// Shows or collapses the banner without leaving residual height or stale input targets.
    pub(crate) fn set_visible_revealed(&self, visible: bool) {
        self.revealer.set_can_target(visible);
        self.revealer.set_visible(visible);
        self.revealer.set_reveal_child(visible);
    }
}

pub(super) struct WindowLayout {
    pub(super) window: adw::ApplicationWindow,
    pub(super) header: BrowserHeaderBar,
    pub(super) sidebar: BrowserSidebar,
    pub(super) normal_tab_view: adw::TabView,
    pub(super) private_tab_view: adw::TabView,
    pub(super) content_overlay: Overlay,
    pub(super) tab_bar: adw::TabBar,
    pub(super) toolbar_view: adw::ToolbarView,
    pub(super) overview: OverviewState,
    pub(super) banners: WindowBanners,
    pub(super) split_view: adw::OverlaySplitView,
    pub(super) toast_overlay: adw::ToastOverlay,
    pub(super) status_label: Label,
    pub(super) find_bar: Rc<FindBar>,
    pub(super) permission_bar: Rc<PermissionBar>,
    pub(super) view_paned: Paned,
    pub(super) download_manager: Rc<DownloadManager>,
    pub(super) downloads_popover: Rc<DownloadsPopover>,
    pub(super) omnibox_popup: Rc<OmniboxPopup>,
    pub(super) shield_popover: Rc<ShieldPopover>,
    pub(super) search_engine_popover: Rc<SearchEnginePopover>,
    pub(super) translate_popover: Rc<TranslatePopover>,
}

pub(super) fn build_window_layout(
    app: &adw::Application,
    is_test_suite: bool,
    is_app_mode: bool,
    gtk_theme_mode: &str,
    fb_compat_dismissed: bool,
) -> WindowLayout {
    let header = BrowserHeaderBar::new();
    let sidebar = BrowserSidebar::new();

    let normal_tab_view = adw::TabView::new();
    normal_tab_view.set_hexpand(true);
    normal_tab_view.set_vexpand(true);

    let private_tab_view = adw::TabView::new();
    private_tab_view.set_hexpand(true);
    private_tab_view.set_vexpand(true);

    let tab_bar = adw::TabBar::new();
    tab_bar.set_view(Some(&normal_tab_view));
    tab_bar.set_autohide(false);
    tab_bar.set_expand_tabs(true);
    tab_bar.set_end_action_widget(Some(&header.new_tab_button));
    tab_bar.add_css_class("take-tab-bar");
    tab_bar.set_visible(false);

    let progress = header.progress_bar.clone();
    progress.set_can_target(false);

    let status_label = Label::new(None);
    status_label.add_css_class("take-status-pill");
    status_label.set_halign(gtk4::Align::Start);
    status_label.set_valign(gtk4::Align::End);
    status_label.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
    status_label.set_max_width_chars(80);
    status_label.set_can_target(false);
    status_label.set_visible(false);

    let find_bar = FindBar::new();
    let permission_bar = PermissionBar::new();
    let crash_banner = adw::Banner::new(crate::i18n::tr("app.crash_banner"));
    crash_banner.set_button_label(Some(crate::i18n::tr("app.crash_reload")));
    crash_banner.set_revealed(false);
    crash_banner.set_visible(false);
    crash_banner.add_css_class("take-crash-banner");

    let restore_banner = ActionBanner::new(
        crate::i18n::tr("app.restore_banner"),
        crate::i18n::tr("app.restore_tabs"),
        crate::i18n::tr("app.restore_dismiss"),
        "take-restore-banner",
        "take-restore-label",
        "take-restore-confirm-btn",
    );

    let fb_compat_banner = ActionBanner::new(
        crate::i18n::tr("app.fb_fp_banner"),
        crate::i18n::tr("app.fb_fp_disable_btn"),
        crate::i18n::tr("app.restore_dismiss"),
        "take-compat-banner",
        "take-compat-label",
        "take-compat-confirm-btn",
    );

    let tls_error_banner = ActionBanner::new(
        "",
        crate::i18n::tr("app.tls_proceed"),
        crate::i18n::tr("app.tls_back"),
        "take-tls-banner",
        "take-tls-label",
        "take-tls-confirm-btn",
    );

    let view_paned = Paned::new(Orientation::Horizontal);
    view_paned.set_hexpand(true);
    view_paned.set_vexpand(true);
    view_paned.set_start_child(Some(&normal_tab_view));
    view_paned.set_shrink_start_child(true);
    view_paned.set_resize_start_child(true);
    view_paned.set_shrink_end_child(true);
    view_paned.set_resize_end_child(true);
    view_paned.add_css_class("take-view-paned");

    let content_overlay = Overlay::new();
    content_overlay.set_child(Some(&view_paned));
    content_overlay.add_overlay(&progress);
    content_overlay.add_overlay(&status_label);
    content_overlay.add_overlay(find_bar.widget());
    content_overlay.add_overlay(permission_bar.widget());

    let split_view = adw::OverlaySplitView::new();
    split_view.set_sidebar(Some(&sidebar.container));
    split_view.set_content(Some(&content_overlay));
    split_view.set_min_sidebar_width(220.0);
    split_view.set_max_sidebar_width(320.0);
    split_view.set_sidebar_width_fraction(0.2);
    split_view.set_show_sidebar(true);
    split_view.set_enable_hide_gesture(true);
    // One-way binding (sidebar -> button); the button drives the sidebar through
    // `set_sidebar_visible` so the show/hide skips the width animation.
    split_view
        .bind_property("show-sidebar", &header.sidebar_toggle, "active")
        .sync_create()
        .build();
    super::super::header_bar::BrowserHeaderBar::sync_sidebar_toggle(
        &header.sidebar_toggle,
        header.sidebar_toggle.is_active(),
    );
    {
        let split = split_view.clone();
        let paned_for_sidebar = view_paned.clone();
        header.sidebar_toggle.connect_toggled(move |btn| {
            super::super::header_bar::BrowserHeaderBar::sync_sidebar_toggle(btn, btn.is_active());
            set_sidebar_visible(&split, btn.is_active());
            if paned_for_sidebar.end_child().is_some() {
                let p = paned_for_sidebar.clone();
                glib::idle_add_local_once(move || {
                    let w = p.width();
                    if w > 100 {
                        p.set_position(w / 2);
                    }
                });
            }
        });
    }

    if is_app_mode {
        tab_bar.set_visible(false);
        header.sidebar_toggle.set_visible(false);
        header.back_button.set_visible(false);
        header.forward_button.set_visible(false);
        header.reload_button.set_visible(false);
        header.address_capsule.set_visible(false);
        header.app_title_label.set_visible(true);
        header.new_tab_button.set_visible(false);
        header.tab_overview_button.set_visible(false);
        header.burger_button.set_visible(false);
        header.downloads_button.set_visible(false);
        split_view.set_show_sidebar(false);
        split_view.set_enable_hide_gesture(false);
    }

    let toast_overlay = adw::ToastOverlay::new();
    toast_overlay.set_child(Some(&split_view));

    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.set_top_bar_style(adw::ToolbarStyle::Flat);
    toolbar_view.add_top_bar(&header.container);
    if !is_app_mode {
        toolbar_view.add_top_bar(&tab_bar);
    }
    toolbar_view.add_top_bar(&restore_banner.revealer);
    toolbar_view.add_top_bar(&crash_banner);
    toolbar_view.add_top_bar(&fb_compat_banner.revealer);
    toolbar_view.add_top_bar(&tls_error_banner.revealer);
    toolbar_view.set_content(Some(&toast_overlay));

    let tab_overview = adw::TabOverview::new();
    tab_overview.set_view(Some(&normal_tab_view));
    tab_overview.set_enable_search(true);
    tab_overview.set_enable_new_tab(false);
    tab_overview.set_child(Some(&toolbar_view));
    tab_overview.add_css_class("take-tab-overview");

    let overview_dock = Rc::new(TabOverviewDock::new());

    let overview_overlay = Overlay::new();
    overview_overlay.add_css_class("take-overview-overlay");
    overview_overlay.set_child(Some(&tab_overview));
    overview_overlay.add_overlay(&overview_dock.container);
    overview_overlay.add_overlay(&overview_dock.new_tab_button);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(if is_test_suite {
            "Take Test Suite"
        } else {
            "TakeWeb"
        })
        .default_width(1280)
        .default_height(840)
        .content(&overview_overlay)
        .icon_name("takeweb")
        .build();
    window.set_resizable(true);
    window.add_css_class("take-browser-window");
    if gtk_theme_mode == "system" {
        window.add_css_class("takeweb-system-theme");
    } else {
        window.add_css_class("takeweb-standalone");
    }
    if is_app_mode {
        window.add_css_class("take-app-mode-window");
    }

    let download_manager = DownloadManager::new();
    download_manager.set_parent_window(Some(window.clone().upcast::<gtk4::Window>()));
    let downloads_popover = DownloadsPopover::new(Rc::clone(&download_manager));
    header
        .downloads_button
        .set_popover(Some(downloads_popover.popover()));

    let omnibox_popup = OmniboxPopup::new(&header.address_capsule);

    let shield_popover = ShieldPopover::new();
    let search_engine_popover = SearchEnginePopover::new();
    header
        .security_button
        .set_popover(Some(search_engine_popover.popover()));
    header
        .security_button
        .set_tooltip_text(Some(crate::i18n::tr("header.search_engine_picker_tooltip")));

    let translate_popover = TranslatePopover::new();
    header
        .translate_button
        .set_popover(Some(translate_popover.popover()));

    WindowLayout {
        window,
        header,
        sidebar,
        normal_tab_view,
        private_tab_view,
        content_overlay,
        tab_bar,
        toolbar_view,
        overview: OverviewState {
            overview: RefCell::new(tab_overview),
            overlay: overview_overlay,
            dock: overview_dock,
        },
        banners: WindowBanners {
            crash: crash_banner,
            restore: restore_banner,
            fb_compat: fb_compat_banner,
            fb_compat_dismissed: Cell::new(fb_compat_dismissed),
            tls_error: tls_error_banner,
            pending_tls_errors: RefCell::new(Vec::new()),
            active_tls_dialog: RefCell::new(None),
            active_mime_dialog: RefCell::new(None),
        },
        split_view,
        toast_overlay,
        status_label,
        find_bar,
        permission_bar,
        view_paned,
        download_manager,
        downloads_popover,
        omnibox_popup,
        shield_popover,
        search_engine_popover,
        translate_popover,
    }
}
