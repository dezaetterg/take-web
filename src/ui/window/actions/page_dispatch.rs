use gtk4::gdk_pixbuf;
use gtk4::prelude::*;
use libadwaita as adw;
use std::rc::Rc;
use webkit6::prelude::*;
use webkit6::PrintOperation;

use super::super::{
    set_sidebar_visible, Inner, PRIVACY_URL, SETTINGS_URL, START_URL, TRACKERS_URL,
};
use crate::storage::page_data;
use crate::storage::BrowserDatabase;
use crate::ui::tab::BrowserTab;

use crate::browser::scheme_handler::detect_raster_wallpaper_mime;

const MAX_WALLPAPER_INPUT_BYTES: usize = 64 * 1024 * 1024;
const MAX_WALLPAPER_ENCODED_BYTES: usize = 2_500_000;
const MAX_WALLPAPER_RAW_FALLBACK_BYTES: usize = 3_500_000;
const MAX_WALLPAPER_DIMENSION: i32 = 16384;
const MAX_WALLPAPER_PIXELS: u64 = 64_000_000;

fn scale_pixbuf_max_dim(pixbuf: &gdk_pixbuf::Pixbuf, max_dim: i32) -> Option<gdk_pixbuf::Pixbuf> {
    let w = pixbuf.width();
    let h = pixbuf.height();
    if w <= 0 || h <= 0 {
        return None;
    }
    if w <= max_dim && h <= max_dim {
        return Some(pixbuf.clone());
    }
    let (tw, th) = if w >= h {
        let scaled_h = (((h as i64) * (max_dim as i64)) + (w as i64 / 2)) / (w as i64);
        (max_dim, (scaled_h as i32).max(1))
    } else {
        let scaled_w = (((w as i64) * (max_dim as i64)) + (h as i64 / 2)) / (h as i64);
        ((scaled_w as i32).max(1), max_dim)
    };
    pixbuf.scale_simple(tw, th, gdk_pixbuf::InterpType::Bilinear)
}

pub(crate) fn read_regular_file_bounded(file: &gio::File, max_bytes: usize) -> Option<Vec<u8>> {
    use std::io::Read;

    let info = file
        .query_info(
            "standard::type,standard::size",
            gio::FileQueryInfoFlags::NONE,
            None::<&gio::Cancellable>,
        )
        .ok()?;
    if info.file_type() != gio::FileType::Regular {
        return None;
    }
    let size = info.size();
    if size <= 0 || size as usize > max_bytes {
        return None;
    }
    let stream = file.read(None::<&gio::Cancellable>).ok()?;
    let mut reader = stream.into_read();
    let mut buf = Vec::with_capacity((size as usize).min(4 * 1024 * 1024));
    let mut chunk = [0u8; 65536];
    loop {
        let n = reader.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        if buf.len().saturating_add(n) > max_bytes {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    (!buf.is_empty()).then_some(buf)
}

pub(crate) fn encode_custom_wallpaper_bytes(bytes: &[u8]) -> Option<(Vec<u8>, &'static str)> {
    if bytes.is_empty() || bytes.len() > MAX_WALLPAPER_INPUT_BYTES {
        return None;
    }
    let mime = detect_raster_wallpaper_mime(bytes)?;
    if mime == "image/png" && bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        if w == 0
            || h == 0
            || w > MAX_WALLPAPER_DIMENSION as u32
            || h > MAX_WALLPAPER_DIMENSION as u32
            || (w as u64).saturating_mul(h as u64) > MAX_WALLPAPER_PIXELS
        {
            return None;
        }
    }

    match gdk_pixbuf::PixbufLoader::with_mime_type(mime) {
        Ok(loader) => {
            let rejected = std::rc::Rc::new(std::cell::Cell::new(false));
            let rejected_flag = rejected.clone();
            loader.connect_size_prepared(move |ldr, w, h| {
                let pixels = (w as u64).saturating_mul(h as u64);
                if w <= 0
                    || h <= 0
                    || w > MAX_WALLPAPER_DIMENSION
                    || h > MAX_WALLPAPER_DIMENSION
                    || pixels > MAX_WALLPAPER_PIXELS
                {
                    rejected_flag.set(true);
                    ldr.set_size(1, 1);
                    return;
                }
                if w > 2560 || h > 2560 {
                    let (tw, th) = if w >= h {
                        let sh = (((h as i64) * 2560) + (w as i64 / 2)) / (w as i64);
                        (2560, (sh as i32).max(1))
                    } else {
                        let sw = (((w as i64) * 2560) + (h as i64 / 2)) / (h as i64);
                        ((sw as i32).max(1), 2560)
                    };
                    ldr.set_size(tw, th);
                }
            });
            let write_ok = loader.write(bytes).is_ok();
            let close_ok = loader.close().is_ok();
            if rejected.get() || !write_ok || !close_ok {
                return None;
            }
            let decoded = loader.pixbuf()?;
            let oriented = decoded.apply_embedded_orientation().unwrap_or(decoded);
            let scaled_2560 = scale_pixbuf_max_dim(&oriented, 2560)?;
            if oriented.has_alpha() {
                if let Ok(png_buf) = scaled_2560.save_to_bufferv("png", &[]) {
                    if png_buf.len() <= MAX_WALLPAPER_ENCODED_BYTES {
                        return Some((png_buf, "image/png"));
                    }
                }
            }
            for quality in &["88", "76"] {
                if let Ok(jpg_buf) = scaled_2560.save_to_bufferv("jpeg", &[("quality", quality)]) {
                    if jpg_buf.len() <= MAX_WALLPAPER_ENCODED_BYTES {
                        return Some((jpg_buf, "image/jpeg"));
                    }
                }
            }
            for &(max_dim, quality) in &[(1920, "78"), (1600, "70"), (1280, "62")] {
                if let Some(scaled) = scale_pixbuf_max_dim(&oriented, max_dim) {
                    if let Ok(jpg_buf) = scaled.save_to_bufferv("jpeg", &[("quality", quality)]) {
                        if jpg_buf.len() <= MAX_WALLPAPER_ENCODED_BYTES {
                            return Some((jpg_buf, "image/jpeg"));
                        }
                    }
                }
            }
            None
        }
        Err(_) => {
            if bytes.len() <= MAX_WALLPAPER_RAW_FALLBACK_BYTES {
                Some((bytes.to_vec(), mime))
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn encode_custom_wallpaper_data_url(bytes: &[u8]) -> Option<String> {
    let (buf, mime) = encode_custom_wallpaper_bytes(bytes)?;
    Some(format!("data:{mime};base64,{}", glib::base64_encode(&buf)))
}

impl Inner {
    pub(crate) fn create_filtered_file_dialog(
        primary_filter: Option<gtk4::FileFilter>,
    ) -> gtk4::FileDialog {
        let dialog = gtk4::FileDialog::new();
        dialog.set_modal(true);
        if let Some(filter) = primary_filter {
            let all_filter = gtk4::FileFilter::new();
            all_filter.set_name(Some("All Files"));
            all_filter.add_pattern("*");

            let filters = gio::ListStore::new::<gtk4::FileFilter>();
            filters.append(&filter);
            filters.append(&all_filter);
            dialog.set_filters(Some(&filters));
            dialog.set_default_filter(Some(&filter));
        }
        dialog
    }
    pub(crate) fn print_current_tab(self: &Rc<Self>) {
        if let Some(tab) = self.current_tab() {
            let Some(view) = tab.view() else {
                return;
            };
            let print_op = PrintOperation::new(&view);
            let weak = Rc::downgrade(self);
            print_op.connect_failed(move |_, err| {
                if let Some(this) = weak.upgrade() {
                    log::warn!("Print failed: {}", err.message());
                    this.toast(crate::i18n::tr("app.print_failed"));
                }
            });
            print_op.run_dialog(Some(&self.window));
        }
    }

    pub(crate) fn notify_active_webview_resized(&self) {
        self.sync_letterboxing_for_all_tabs();
        if let Some(tab) = self.current_tab() {
            if let Some(view) = tab.view() {
                view.queue_draw();
                let view_weak = view.downgrade();
                glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || {
                    if let Some(v) = view_weak.upgrade() {
                        v.queue_draw();
                        v.evaluate_javascript(
                            "try{window.dispatchEvent(new Event('resize'));document.documentElement.dispatchEvent(new Event('resize'));}catch(_){}",
                            None,
                            None,
                            None::<&gio::Cancellable>,
                            |_| {},
                        );
                    }
                });
            }
        }
    }

    pub(crate) fn enter_fullscreen(&self) {
        self.fullscreen_prev_sidebar
            .set(self.split_view.shows_sidebar());
        self.toolbar_view.set_reveal_top_bars(false);
        self.header.container.set_visible(false);
        self.tab_bar.set_visible(false);
        set_sidebar_visible(&self.split_view, false);
        self.window.fullscreen();
    }

    pub(crate) fn leave_fullscreen(&self) {
        self.window.unfullscreen();
        self.header.container.set_visible(true);
        self.tab_bar.set_visible(!self.is_app_mode.get());
        self.toolbar_view.set_reveal_top_bars(true);
        set_sidebar_visible(&self.split_view, self.fullscreen_prev_sidebar.get());
    }

    pub(crate) fn toggle_fullscreen(&self) {
        if self.window.is_fullscreen() {
            self.leave_fullscreen();
        } else {
            self.enter_fullscreen();
        }
    }

    /// Last theme applied to the UI (no database or StyleManager round-trip).
    pub(crate) fn is_dark(&self) -> bool {
        self.prefs.theme_dark.get()
    }

    pub(crate) fn apply_theme_setting(&self, theme: &str) {
        self.apply_theme_setting_with_persist(theme, true);
    }

    pub(crate) fn apply_theme_setting_with_persist(&self, theme: &str, persist: bool) {
        let style_mgr = adw::StyleManager::default();
        let is_dark = match theme {
            "light" => {
                style_mgr.set_color_scheme(adw::ColorScheme::ForceLight);
                false
            }
            "dark" => {
                style_mgr.set_color_scheme(adw::ColorScheme::ForceDark);
                true
            }
            _ => {
                style_mgr.set_color_scheme(adw::ColorScheme::Default);
                style_mgr.is_dark()
            }
        };
        if persist {
            let _ = self.db.set_setting("theme", theme);
        }
        self.sync_theme_classes(is_dark);
    }

    pub(crate) fn current_data_theme_js(&self) -> String {
        let theme_str = if self.is_dark() { "dark" } else { "light" };
        format!(
            "if (document.documentElement && (location.protocol === 'take:' || location.protocol === 'about:' || document.documentElement.hasAttribute('data-take-error'))) document.documentElement.setAttribute('data-theme', '{theme_str}');"
        )
    }

    pub(crate) fn sync_theme_classes(&self, is_dark: bool) {
        self.prefs.theme_dark.set(is_dark);
        crate::ui::styles::apply_style(&self.prefs.gtk_theme_mode.borrow(), is_dark);

        let set_widget_theme = |w: &gtk4::Widget| {
            if is_dark {
                w.remove_css_class("light-mode");
                w.add_css_class("dark-mode");
            } else {
                w.remove_css_class("dark-mode");
                w.add_css_class("light-mode");
            }
        };

        set_widget_theme(self.window.upcast_ref());
        set_widget_theme(self.split_view.upcast_ref());
        set_widget_theme(self.sidebar.container.upcast_ref());

        let set_popover_theme = |p: &gtk4::Popover| {
            if is_dark {
                p.remove_css_class("light-mode");
            } else {
                p.add_css_class("light-mode");
            }
        };

        set_popover_theme(self.downloads_popover.popover());
        if let Some(h) = self.history_popover.borrow().as_ref() {
            set_popover_theme(h.popover());
        }
        if let Some(m) = self.app_menu.borrow().as_ref() {
            set_popover_theme(&m.popover);
        }
        set_popover_theme(self.omnibox_popup.popover());
        set_popover_theme(self.shield_popover.popover());
        set_popover_theme(self.search_engine_popover.popover());
        set_popover_theme(self.translator.popover.popover());

        let js = self.current_data_theme_js();
        let bg = if is_dark {
            gtk4::gdk::RGBA::new(0.055, 0.063, 0.078, 1.0)
        } else {
            gtk4::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0)
        };
        for tab in self.tabs.borrow().iter() {
            if let Some(view) = tab.view() {
                view.set_background_color(&bg);
                view.evaluate_javascript(&js, None, None, None::<&gio::Cancellable>, |_| {});
                BrowserTab::apply_raw_document_theme(&view, is_dark);
            }
        }
        if let Some(ref view) = *self.split.web_view.borrow() {
            view.set_background_color(&bg);
            view.evaluate_javascript(&js, None, None, None::<&gio::Cancellable>, |_| {});
            BrowserTab::apply_raw_document_theme(view, is_dark);
        }
    }

    pub(crate) fn toggle_theme(self: &Rc<Self>) {
        let is_currently_dark = self.is_dark();
        let next_theme = if is_currently_dark { "light" } else { "dark" };
        self.apply_theme_setting(next_theme);
        if next_theme == "light" {
            self.toast(crate::i18n::tr("app.light_theme_enabled"));
        } else {
            self.toast(crate::i18n::tr("app.dark_theme_enabled"));
        }
    }

    pub(crate) fn close_all_popovers(&self) {
        self.shield_popover.popdown();
        self.search_engine_popover.popdown();
        self.translator.popover.popdown();
        self.downloads_popover.popdown();
        if let Some(h) = self.history_popover.borrow().as_ref() {
            h.popdown();
        }
        if let Some(m) = self.app_menu.borrow().as_ref() {
            m.popover.popdown();
        }
        self.omnibox_popup.close();
        if let Some(p) = self.header.security_button.popover() {
            p.popdown();
        }
        if let Some(p) = self.header.translate_button.popover() {
            p.popdown();
        }
        if let Some(p) = self.header.burger_button.popover() {
            p.popdown();
        }
        if let Some(p) = self.header.downloads_button.popover() {
            p.popdown();
        }

        fn dismiss_child_popovers(root: &gtk4::Widget) {
            let mut child = root.first_child();
            while let Some(w) = child {
                if let Ok(pop) = w.clone().downcast::<gtk4::Popover>() {
                    pop.popdown();
                }
                dismiss_child_popovers(&w);
                child = w.next_sibling();
            }
        }

        dismiss_child_popovers(self.window.upcast_ref());
    }

    pub(crate) fn open_settings_page(self: &Rc<Self>) {
        for tab in self.tabs.borrow().iter() {
            let logical = tab.logical_url();
            if logical == SETTINGS_URL {
                self.tab_view().set_selected_page(&tab.page);
                return;
            }
        }
        self.open_tab(SETTINGS_URL, None, true);
    }

    pub(crate) fn dispatch_payload(
        view: &webkit6::WebView,
        function: &str,
        payload: serde_json::Value,
    ) {
        let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
        let logical = crate::browser::BrowserEngine::logical_url(&uri);
        if !uri.starts_with("take://") && !logical.starts_with("take://") {
            log::warn!("{function}: view navigated away from an internal page, payload dropped");
            return;
        }
        let script = format!("window.{function} && window.{function}({payload});");
        let name = function.to_owned();
        view.evaluate_javascript(
            &script,
            None,
            None,
            None::<&gio::Cancellable>,
            move |result| {
                if let Err(err) = result {
                    log::warn!("{name} failed: {err}");
                }
            },
        );
    }

    /// Builds the payload on the DB thread (or inline when there is no background
    /// writer, e.g. the in-memory test-suite store) and injects it into `view`.
    pub(crate) fn push_page_data(
        &self,
        view: &webkit6::WebView,
        function: &'static str,
        build: fn(&BrowserDatabase) -> serde_json::Value,
    ) {
        if self.async_db.is_enabled() {
            let view = view.clone();
            self.async_db.query(build, move |payload| {
                Self::dispatch_payload(&view, function, payload)
            });
        } else {
            Self::dispatch_payload(view, function, build(&self.db));
        }
    }

    pub(crate) fn push_start_page_data(&self, view: &webkit6::WebView) {
        let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
        if uri == "take://start"
            || uri.starts_with("take://start/")
            || uri.starts_with("take://start?")
        {
            let token_js = format!(
                "if (!window.__TAKE_ACTION_TOKEN__) Object.defineProperty(window, '__TAKE_ACTION_TOKEN__', {{ value: '{}', writable: false, configurable: false }});",
                self.engine.borrow().action_token()
            );
            view.evaluate_javascript(&token_js, None, None, None::<&gio::Cancellable>, |_| {});
        }
        self.push_page_data(view, "updateStartPageData", page_data::start_page_payload);
    }

    pub(crate) fn push_trackers_page_data(&self, view: &webkit6::WebView) {
        self.push_page_data(
            view,
            "updateTrackersPageData",
            page_data::trackers_page_payload,
        );
    }

    pub(crate) fn push_settings_page_data(&self, view: &webkit6::WebView) {
        let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
        if uri == "take://settings"
            || uri.starts_with("take://settings/")
            || uri.starts_with("take://settings?")
        {
            let token_js = format!(
                "if (!window.__TAKE_IPC_TOKEN__) Object.defineProperty(window, '__TAKE_IPC_TOKEN__', {{ value: '{}', writable: false, configurable: false }});",
                self.engine.borrow().ipc_token()
            );
            view.evaluate_javascript(&token_js, None, None, None::<&gio::Cancellable>, |_| {});
        }
        let update_info = self.latest_update.borrow().clone();
        let (rule_count, active_lists, updating, ext_loaded) = {
            let eng = self.engine.borrow();
            (
                eng.adblock_rule_count(),
                eng.enabled_filter_lists()
                    .into_iter()
                    .map(|id| id.as_str().to_string())
                    .collect::<Vec<_>>(),
                eng.is_adblock_updating(),
                eng.is_web_extension_loaded(),
            )
        };
        let list_state = takeweb_privacy::filter_lists::read_lists_state(
            &crate::browser::adblock_updater::adblock_cache_root(),
        );
        let enrich = move |payload: &mut serde_json::Value| {
            if let Some(map) = payload.as_object_mut() {
                map.insert(
                    "adblock_status".to_string(),
                    serde_json::json!({
                        "rule_count": rule_count,
                        "active_lists": active_lists,
                        "last_updated_unix": list_state.last_updated_unix,
                        "updating": updating,
                        "web_extension_loaded": ext_loaded,
                    }),
                );
                if let Some(ref info) = update_info {
                    map.insert(
                        "update_available".to_string(),
                        serde_json::Value::Bool(info.is_newer),
                    );
                    map.insert(
                        "latest_version".to_string(),
                        serde_json::Value::String(info.tag_name.clone()),
                    );
                    map.insert(
                        "release_url".to_string(),
                        serde_json::Value::String(info.release_url.clone()),
                    );
                }
            }
        };
        if self.async_db.is_enabled() {
            let view = view.clone();
            self.async_db
                .query(page_data::settings_page_payload, move |mut payload| {
                    enrich(&mut payload);
                    Self::dispatch_payload(&view, "updateSettingsPageData", payload);
                });
        } else {
            let mut payload = page_data::settings_page_payload(&self.db);
            enrich(&mut payload);
            Self::dispatch_payload(view, "updateSettingsPageData", payload);
        }
    }

    pub(crate) fn record_history_visit(&self, title: &str, url: &str) {
        if self.is_private_mode.get() {
            return;
        }
        if self.async_db.is_enabled() {
            self.async_db.record_history_visit(title, url);
        } else if let Err(err) = self.db.record_history_visit(title, url) {
            log::warn!("Failed to record history visit: {err}");
        }
    }

    pub(crate) fn schedule_sync_chrome(self: &Rc<Self>) {
        if self.sync_chrome_pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            if let Some(this) = weak.upgrade() {
                this.sync_chrome_pending.set(false);
                this.sync_chrome();
            }
        });
    }

    pub(crate) fn persist_domain_zoom(&self, domain: &str, zoom: f64) {
        let domain_lower = domain.trim().to_ascii_lowercase();
        if domain_lower.is_empty() {
            return;
        }
        self.library
            .domain_zooms
            .borrow_mut()
            .insert(domain_lower.clone(), zoom);
        if self.async_db.is_enabled() {
            self.async_db.set_domain_zoom(&domain_lower, zoom);
        } else if let Err(err) = self.db.set_domain_zoom(&domain_lower, zoom) {
            log::warn!("Failed to persist domain zoom for {domain_lower}: {err}");
        }
    }

    pub(crate) fn invalidate_tab_group_cache(&self) {
        match self.db.get_tab_group_counts() {
            Ok(counts) => *self.library.cached_group_counts.borrow_mut() = counts,
            Err(err) => log::warn!("cannot load tab groups: {err}"),
        }
    }

    pub(crate) fn has_auto_translate_enabled(&self) -> bool {
        self.translator.auto_enabled.get() || !self.translator.auto_languages.borrow().is_empty()
    }

    pub(crate) fn auto_translate_target_for(&self, source_lang: &str) -> Option<String> {
        let global_target = self.translator.auto_target.borrow();
        if self.translator.auto_enabled.get() && source_lang != global_target.as_str() {
            return Some(global_target.clone());
        }
        let langs = self.translator.auto_languages.borrow();
        if let Some(target) = langs.get(source_lang) {
            if source_lang != target {
                return Some(target.clone());
            }
        }
        if let Some(target) = langs.get("auto") {
            if source_lang != target {
                return Some(target.clone());
            }
        }
        None
    }

    pub(crate) fn refresh_shield_popover(&self) {
        if !self.shield_popover.popover().is_visible() {
            return;
        }
        let (url, adblock_active, fingerprint_active, tracker_list) =
            if let Some(tab) = self.current_tab() {
                let u = tab.logical_url();
                let (disable_adblock, disable_fp) = self
                    .engine
                    .borrow()
                    .site_exception_flags(&u, tab.is_private);
                (
                    u,
                    !disable_adblock,
                    !disable_fp,
                    tab.blocked_trackers.borrow().clone(),
                )
            } else {
                (String::new(), true, true, Vec::new())
            };
        let tracker_count = tracker_list.len();
        self.shield_popover.update_granular_state(
            &url,
            adblock_active,
            fingerprint_active,
            tracker_count,
            &tracker_list,
        );
    }

    fn resolve_tracker_tab_id(
        tabs: impl IntoIterator<Item = (u64, Option<u64>, bool)>,
        page_id: Option<u64>,
        current_tab_id: Option<u64>,
        window_private_mode: bool,
        event_is_private: bool,
    ) -> Option<u64> {
        if let Some(pid) = page_id {
            return tabs
                .into_iter()
                .find(|(_, tab_pid, tab_priv)| {
                    *tab_pid == Some(pid) && *tab_priv == event_is_private
                })
                .map(|(tab_id, _, _)| tab_id);
        }
        if window_private_mode == event_is_private {
            current_tab_id
        } else {
            None
        }
    }

    fn record_unique_domain(
        list_cell: &std::cell::RefCell<Vec<String>>,
        set_cell: &std::cell::RefCell<std::collections::HashSet<String>>,
        domain: &str,
    ) {
        let mut list = list_cell.borrow_mut();
        if list.len() < 512 && set_cell.borrow_mut().insert(domain.to_string()) {
            list.push(domain.to_string());
        }
    }

    pub(crate) fn record_tracker_blocked(
        &self,
        domain: &str,
        rule: &str,
        is_private: bool,
        page_id: Option<u64>,
    ) {
        let current = self.current_tab();
        let current_id = current.as_ref().map(|t| t.id);
        let target_tab = {
            let tabs = self.tabs.borrow();
            let target_id = Self::resolve_tracker_tab_id(
                tabs.iter()
                    .map(|t| (t.id, t.view().map(|v| v.page_id()), t.is_private)),
                page_id,
                current_id,
                self.is_private_mode.get(),
                is_private,
            );
            target_id.and_then(|tid| tabs.iter().find(|t| t.id == tid).cloned())
        };

        if let Some(tab) = target_tab {
            Self::record_unique_domain(&tab.blocked_trackers, &tab.blocked_tracker_set, domain);
            if current_id == Some(tab.id) && self.shield_popover.popover().is_visible() {
                self.refresh_shield_popover();
            }
        }
        if is_private || self.is_private_mode.get() {
            return;
        }
        if self.async_db.is_enabled() {
            self.async_db.record_tracker_blocked(domain, rule);
        } else if let Err(err) = self.db.record_tracker_blocked(domain, rule) {
            log::warn!("Failed to record blocked tracker {domain}: {err}");
        }
    }

    pub(crate) fn record_fingerprint_defended(&self, vector: &str, count: u64, is_private: bool) {
        if is_private || self.is_private_mode.get() {
            return;
        }
        if self.async_db.is_enabled() {
            self.async_db.record_fingerprint_defended(vector, count);
        } else if let Err(err) = self.db.record_fingerprint_defended_n(vector, count) {
            log::warn!("Failed to record fingerprint defense {vector}: {err}");
        }
    }

    pub(crate) fn clear_tracker_stats(&self) {
        if self.async_db.is_enabled() {
            self.async_db.clear_tracker_stats();
        } else if let Err(err) = self.db.clear_tracker_stats() {
            log::warn!("Failed to clear tracker stats: {err}");
        }
    }

    /// Pushes fresh numbers into every open start/privacy page right now.
    pub(crate) fn refresh_privacy_pages(&self) {
        for tab in self.tabs.borrow().iter() {
            let logical = tab.logical_url();
            if let Some(view) = tab.view() {
                if logical == START_URL {
                    self.push_start_page_data(&view);
                } else if logical == TRACKERS_URL || logical == PRIVACY_URL {
                    self.push_trackers_page_data(&view);
                }
            }
        }
        if let Some(ref view) = *self.split.web_view.borrow() {
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            let logical = crate::browser::BrowserEngine::logical_url(&uri);
            if logical == START_URL {
                self.push_start_page_data(view);
            } else if logical == TRACKERS_URL || logical == PRIVACY_URL {
                self.push_trackers_page_data(view);
            }
        }
    }

    /// Called for every blocked request; coalesces the page refreshes so a page with
    /// hundreds of trackers triggers one update instead of hundreds.
    pub(crate) fn privacy_stats_changed(self: &Rc<Self>) {
        if self.stats_refresh_pending.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(2000), move || {
            if let Some(this) = weak.upgrade() {
                this.stats_refresh_pending.set(false);
                this.refresh_privacy_pages();
            }
        });
    }

    pub(crate) fn maybe_trigger_auto_translate(
        self: &Rc<Self>,
        tab: &Rc<BrowserTab>,
        detected_lang: &str,
        url: &str,
    ) {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return;
        }

        if let Some(ref last_url) = *tab.auto_translated_for_uri.borrow() {
            if last_url == url {
                return;
            }
        }

        if let Some(target_lang) = self.auto_translate_target_for(detected_lang) {
            if detected_lang != target_lang {
                *tab.auto_translated_for_uri.borrow_mut() = Some(url.to_string());
                if !tab.is_private {
                    log::info!(
                        "Auto-translating tab #{} from {} to {} for {}",
                        tab.id,
                        detected_lang,
                        target_lang,
                        url
                    );
                }
                self.start_bergamot_translation_flow_for_tab(
                    Some(Rc::clone(tab)),
                    detected_lang,
                    &target_lang,
                    "page",
                    "auto_page",
                );
            }
        }
    }

    pub(crate) fn trigger_auto_translate_if_needed(
        self: &Rc<Self>,
        tab: &Rc<BrowserTab>,
        url: &str,
    ) {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return;
        }

        if !self.has_auto_translate_enabled() {
            return;
        }

        if let Some(ref last_url) = *tab.auto_translated_for_uri.borrow() {
            if last_url == url {
                return;
            }
        }

        let target_lang = self.translator.auto_target.borrow().clone();

        let detected = tab.detected_lang.borrow().clone();

        if let Some(detected) = detected {
            if detected != target_lang {
                *tab.auto_translated_for_uri.borrow_mut() = Some(url.to_string());
                if !tab.is_private {
                    log::info!(
                        "Triggering auto-translate for tab #{} ({detected} -> {target_lang}) on {url}",
                        tab.id
                    );
                }
                self.start_bergamot_translation_flow_for_tab(
                    Some(Rc::clone(tab)),
                    &detected,
                    &target_lang,
                    "page",
                    "auto_page",
                );
            }
        }
    }

    pub(crate) fn toggle_reader_mode(self: &Rc<Self>) {
        let Some(tab) = self.current_tab() else {
            return;
        };
        let url = tab.logical_url();
        if url.starts_with("take://") {
            self.toast(crate::i18n::tr("reader_mode_not_available"));
            return;
        }

        let theme = self
            .db
            .get_setting("reader_theme")
            .ok()
            .flatten()
            .filter(|t| matches!(t.as_str(), "auto" | "light" | "sepia" | "dark"))
            .unwrap_or_else(|| "auto".to_string());
        let font_size: u32 = self
            .db
            .get_setting("reader_font_size")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<u32>().ok())
            .map(|n| n.clamp(14, 26))
            .unwrap_or(18);
        let config_json = serde_json::json!({
            "theme": theme,
            "fontSize": font_size,
            "strings": {
                "exit": crate::i18n::tr("reader_mode.exit"),
                "fontDown": crate::i18n::tr("reader_mode.font_smaller"),
                "fontUp": crate::i18n::tr("reader_mode.font_larger"),
                "theme": crate::i18n::tr("reader_mode.theme"),
                "defaultTitle": crate::i18n::tr("reader_mode.menu"),
            }
        });

        if let Some(view) = tab.view() {
            let script = format!(
                "if (!window.__TakeReaderMode) {{ {} }} if (window.__TakeReaderMode) {{ window.__TakeReaderMode.toggle({}); }}",
                crate::browser::reader::READER_MODE_SCRIPT,
                config_json
            );
            view.evaluate_javascript(
                &script,
                Some(crate::browser::engine::IPC_WORLD),
                None,
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
    }

    pub(crate) fn on_reader_mode_changed(
        &self,
        active: bool,
        source_url: &str,
        theme: Option<&str>,
        font_size: Option<u32>,
        is_private: bool,
    ) {
        if !is_private && !self.is_private_mode.get() {
            if let Some(t) = theme {
                if matches!(t, "auto" | "light" | "sepia" | "dark") {
                    let _ = self.db.set_setting("reader_theme", t);
                    if self.async_db.is_enabled() {
                        self.async_db.set_setting("reader_theme", t);
                    }
                }
            }
            if let Some(sz) = font_size {
                let clamped = sz.clamp(14, 26).to_string();
                let _ = self.db.set_setting("reader_font_size", &clamped);
                if self.async_db.is_enabled() {
                    self.async_db.set_setting("reader_font_size", &clamped);
                }
            }
        }

        let Some(tab) = self.current_tab() else {
            return;
        };
        let matches_active_tab = !source_url.is_empty()
            && (tab
                .view()
                .and_then(|v| v.uri())
                .is_some_and(|u| u.as_str() == source_url)
                || tab.logical_url() == source_url);
        if !matches_active_tab {
            log::debug!("Ignored takeReaderMode IPC from inactive tab");
            return;
        }
        self.is_reader_active.set(active);
        if active {
            self.header.reader_button.add_css_class("suggested-action");
            self.header.reader_button.add_css_class("active");
        } else {
            self.header
                .reader_button
                .remove_css_class("suggested-action");
            self.header.reader_button.remove_css_class("active");
        }
    }

    pub(crate) fn dispatch_media_command(
        self: &Rc<Self>,
        cmd: crate::browser::mpris::MediaCommand,
    ) {
        use crate::browser::mpris::MediaCommand;
        match cmd {
            MediaCommand::Raise => {
                self.window.present();
            }
            MediaCommand::Quit => {
                self.window.close();
            }
            MediaCommand::PlayPause => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js =
                            "const m = Array.from(document.querySelectorAll('video, audio')); \
                            if (m.length > 0) { \
                                const anyPlaying = m.some(el => !el.paused && !el.ended); \
                                m.forEach(el => anyPlaying ? el.pause() : el.play()); \
                            }";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Play => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js =
                            "document.querySelectorAll('video, audio').forEach(el => el.play());";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Pause => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js =
                            "document.querySelectorAll('video, audio').forEach(el => el.pause());";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Stop => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js = "document.querySelectorAll('video, audio').forEach(el => { el.pause(); el.currentTime = 0; });";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Next => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js = "document.querySelector('.ytp-next-button')?.click();";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
            MediaCommand::Previous => {
                if let Some(tab) = self.current_tab() {
                    if let Some(view) = tab.view() {
                        let js = "document.querySelector('.ytp-prev-button')?.click();";
                        view.evaluate_javascript(js, None, None, None::<&gio::Cancellable>, |_| {});
                    }
                }
            }
        }
    }

    pub(crate) fn open_custom_wallpaper_picker(self: &Rc<Self>) {
        let split_is_start = self.split.active.get()
            && self.split.web_view.borrow().as_ref().is_some_and(|v| {
                v.uri()
                    .is_some_and(|u| crate::browser::BrowserEngine::logical_url(&u) == START_URL)
            });
        let has_tab_start = self
            .tabs
            .borrow()
            .iter()
            .any(|t| t.logical_url() == START_URL);
        if !has_tab_start && !split_is_start {
            return;
        }

        let is_private = if self.split.active.get() && self.split.focused.get() && split_is_start {
            self.is_private_mode.get()
        } else {
            self.current_tab().is_some_and(|t| t.is_private)
        };

        let img_filter = gtk4::FileFilter::new();
        img_filter.set_name(Some("Images"));
        img_filter.add_mime_type("image/*");
        let dialog = Self::create_filtered_file_dialog(Some(img_filter));

        let weak = Rc::downgrade(self);
        dialog.open(Some(&self.window), None::<&gio::Cancellable>, move |res| {
            let Ok(file) = res else {
                return;
            };
            let weak_task = weak.clone();
            glib::MainContext::default().spawn_local(async move {
                let encoded = gio::spawn_blocking(move || {
                    let bytes = read_regular_file_bounded(&file, MAX_WALLPAPER_INPUT_BYTES)?;
                    encode_custom_wallpaper_bytes(&bytes)
                })
                .await;
                let Some(this) = weak_task.upgrade() else {
                    return;
                };
                match encoded {
                    Ok(Some((buf, mime))) => {
                        let ts = glib::real_time() / 1000;
                        let url = if is_private {
                            let has_private_view = this.tabs.borrow().iter().any(|t| t.is_private)
                                || (this.split.active.get() && this.is_private_mode.get());
                            if !has_private_view {
                                return;
                            }
                            crate::browser::scheme_handler::set_private_custom_wallpaper(buf, mime);
                            format!("take://start/private_custom_wallpaper?v={ts}")
                        } else {
                            if let Err(err) =
                                crate::browser::scheme_handler::save_normal_custom_wallpaper(&buf)
                            {
                                log::warn!("Failed to persist custom wallpaper: {err}");
                                return;
                            }
                            format!("take://start/custom_wallpaper?v={ts}")
                        };
                        this.dispatch_custom_wallpaper(&url, is_private);
                    }
                    Ok(None) => {
                        log::warn!(
                            "Selected file rejected or could not be decoded as a supported wallpaper image"
                        );
                    }
                    Err(err) => {
                        log::warn!("Wallpaper encoding task failed: {err:?}");
                    }
                }
            });
        });
    }

    pub(crate) fn delete_custom_wallpaper(&self) {
        let split_is_start = self.split.active.get()
            && self.split.web_view.borrow().as_ref().is_some_and(|v| {
                v.uri()
                    .is_some_and(|u| crate::browser::BrowserEngine::logical_url(&u) == START_URL)
            });
        let is_private = if self.split.active.get() && self.split.focused.get() && split_is_start {
            self.is_private_mode.get()
        } else {
            self.current_tab().is_some_and(|t| t.is_private)
        };
        if is_private {
            crate::browser::scheme_handler::clear_private_custom_wallpaper();
        } else {
            crate::browser::scheme_handler::delete_normal_custom_wallpaper();
        }
    }

    fn dispatch_custom_wallpaper(&self, data_url: &str, is_private: bool) {
        let payload = serde_json::Value::String(data_url.to_string());
        for tab in self.tabs.borrow().iter() {
            if tab.is_private == is_private && tab.logical_url() == START_URL {
                if let Some(view) = tab.view() {
                    Self::dispatch_payload(&view, "__takeApplyCustomWallpaper", payload.clone());
                }
            }
        }
        if self.split.active.get() && self.is_private_mode.get() == is_private {
            if let Some(ref view) = *self.split.web_view.borrow() {
                let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
                if crate::browser::BrowserEngine::logical_url(&uri) == START_URL {
                    Self::dispatch_payload(view, "__takeApplyCustomWallpaper", payload);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{detect_raster_wallpaper_mime, encode_custom_wallpaper_data_url, Inner};

    #[test]
    fn test_resolve_tracker_tab_id_attributes_by_page_id() {
        let tabs = [
            (10, Some(100), false),
            (11, Some(101), false),
            (12, Some(200), true),
        ];

        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, Some(101), Some(10), false, false),
            Some(11)
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, Some(999), Some(10), false, false),
            None
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, Some(200), Some(10), false, false),
            None
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, Some(200), Some(10), false, true),
            Some(12)
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, None, Some(10), false, false),
            Some(10)
        );
        assert_eq!(
            Inner::resolve_tracker_tab_id(tabs, None, Some(10), false, true),
            None
        );
    }

    #[test]
    fn test_record_unique_domain_releases_borrow_for_immediate_reads() {
        let list = std::cell::RefCell::new(Vec::new());
        let set = std::cell::RefCell::new(std::collections::HashSet::new());
        let simulate_refresh = |l: &std::cell::RefCell<Vec<String>>| l.borrow().clone();

        Inner::record_unique_domain(&list, &set, "tracker.example");
        assert_eq!(simulate_refresh(&list), vec!["tracker.example"]);

        Inner::record_unique_domain(&list, &set, "tracker.example");
        assert_eq!(simulate_refresh(&list), vec!["tracker.example"]);

        Inner::record_unique_domain(&list, &set, "ads.example");
        assert_eq!(
            simulate_refresh(&list),
            vec!["tracker.example", "ads.example"]
        );
    }

    #[test]
    fn test_custom_wallpaper_mime_and_encode_rejects_svg_and_encodes_png() {
        assert_eq!(detect_raster_wallpaper_mime(b"<svg></svg>"), None);
        assert_eq!(detect_raster_wallpaper_mime(b""), None);
        assert_eq!(
            detect_raster_wallpaper_mime(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(
            detect_raster_wallpaper_mime(b"\xFF\xD8\xFF\xE0\x00\x10JFIF"),
            Some("image/jpeg")
        );
        assert_eq!(
            detect_raster_wallpaper_mime(b"\x00\x00\x00\x20ftypavif\x00\x00"),
            Some("image/avif")
        );

        assert!(encode_custom_wallpaper_data_url(b"<svg onload=alert(1)/>").is_none());
        let valid_svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="red"/></svg>"#;
        assert!(encode_custom_wallpaper_data_url(valid_svg).is_none());

        // Forged 20000x20000 PNG IHDR pixel-bomb must be rejected before decoding full raster
        let forged_big_png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A,
            0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D', b'R',
            0x00, 0x00, 0x4E, 0x20,
            0x00, 0x00, 0x4E, 0x20,
            0x08, 0x02, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00,
        ];
        assert!(encode_custom_wallpaper_data_url(forged_big_png).is_none());

        let png = include_bytes!("../../../../resources/icons/takeweb_256.png");
        let encoded = encode_custom_wallpaper_data_url(png).expect("should encode PNG wallpaper");
        assert!(encoded.starts_with("data:image/png;base64,"));

        let tmp_dir = std::env::temp_dir().join(format!(
            "takeweb-wp-test-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let big_file = tmp_dir.join("oversize.bin");
        let ok_file = tmp_dir.join("valid.png");
        std::fs::write(&big_file, vec![0u8; 32]).unwrap();
        std::fs::write(&ok_file, png).unwrap();
        assert!(super::read_regular_file_bounded(&gtk4::gio::File::for_path(&big_file), 16).is_none());
        let read_back = super::read_regular_file_bounded(&gtk4::gio::File::for_path(&ok_file), 1024 * 1024)
            .expect("valid regular file read");
        assert_eq!(read_back.len(), png.len());
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
