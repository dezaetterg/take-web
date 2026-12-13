use std::rc::Rc;
use webkit6::prelude::*;

use super::super::Inner;
use crate::storage::page_data;
use crate::storage::BrowserDatabase;
use crate::ui::settings_window::{state::SettingsSection, SettingsWindow};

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

    pub(crate) fn open_settings_section(self: &Rc<Self>, section: Option<SettingsSection>) {
        if let Some(sw) = self.settings_window.borrow().as_ref().cloned() {
            if let Some(sec) = section {
                sw.select_section(sec);
                self.last_settings_section.set(sec);
            }
            sw.refresh_from_inner(self);
            sw.present();
            return;
        }

        let target = section.unwrap_or_else(|| self.last_settings_section.get());
        self.last_settings_section.set(target);
        let weak = Rc::downgrade(self);
        let sw = SettingsWindow::new(self, target, move || {
            if let Some(this) = weak.upgrade() {
                this.settings_window.borrow_mut().take();
            }
        });
        *self.settings_window.borrow_mut() = Some(sw.clone());
        sw.present();
    }

    pub(crate) fn open_settings_page(self: &Rc<Self>) {
        self.open_settings_section(None);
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
            || uri == "take://welcome"
            || uri.starts_with("take://welcome/")
            || uri.starts_with("take://welcome?")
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
}
