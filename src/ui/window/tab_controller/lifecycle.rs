use gtk4::prelude::*;
use std::rc::Rc;
use webkit6::prelude::*;

use super::super::{Inner, START_URL};
use crate::browser::favicon::FaviconManager;
use crate::browser::performance::{self, HardwareProfile};
use crate::browser::BrowserEngine;
use crate::ui::private_lock_dialog::{show_setup_password_dialog, show_unlock_password_dialog};
use crate::ui::tab::BrowserTab;

impl Inner {
    pub(crate) fn should_detach_process_group_for_origin(
        tab_origin: &str,
        peer_origins: impl IntoIterator<Item = String>,
    ) -> bool {
        if tab_origin.is_empty() {
            return false;
        }
        let mut saw_peer = false;
        for peer_origin in peer_origins {
            saw_peer = true;
            if peer_origin.is_empty() || peer_origin == tab_origin {
                return false;
            }
        }
        saw_peer
    }

    pub(crate) fn maybe_detach_cross_origin_process_group(
        &self,
        tab: &BrowserTab,
        committed_uri: &str,
    ) {
        let tab_origin = takeweb_privacy::ext_protocol::extract_http_origin(committed_uri);
        if tab_origin.is_empty() {
            return;
        }
        let group_id = tab.web_process_group.get();
        let peer_origins: Vec<String> = self
            .tabs
            .borrow()
            .iter()
            .filter(|other| {
                other.id != tab.id
                    && other.web_process_group.get() == group_id
                    && !other.is_discarded()
                    && other
                        .web_view
                        .try_borrow()
                        .map(|v| v.is_some())
                        .unwrap_or(true)
            })
            .map(|other| {
                let peer_uri = other
                    .web_view
                    .try_borrow()
                    .ok()
                    .and_then(|v| v.as_ref().and_then(|wv| wv.uri()).map(|u| u.to_string()))
                    .unwrap_or_else(|| other.logical_url());
                takeweb_privacy::ext_protocol::extract_http_origin(&peer_uri)
            })
            .collect();
        if Self::should_detach_process_group_for_origin(&tab_origin, peer_origins) {
            tab.web_process_group
                .set(BrowserTab::next_web_process_group());
        }
    }

    pub(crate) fn has_live_process_group_peer(&self, group_id: u64, excluded_tab_id: u64) -> bool {
        let tabs = self.tabs.borrow();
        BrowserTab::any_live_peer_in_process_group(
            group_id,
            excluded_tab_id,
            tabs.iter().map(|other| {
                let is_live = !other.is_discarded()
                    && other
                        .web_view
                        .try_borrow()
                        .map(|v| v.is_some())
                        .unwrap_or(true);
                (other.id, other.web_process_group.get(), is_live)
            }),
        )
    }

    fn live_tab_count(&self) -> usize {
        let tabs_live = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| {
                !t.is_discarded() && t.web_view.try_borrow().map(|v| v.is_some()).unwrap_or(true)
            })
            .count();
        let split_live = usize::from(self.split.web_view.borrow().is_some());
        let translator_live = usize::from(self.translator.normal_host.view.borrow().is_some())
            + usize::from(self.translator.private_host.view.borrow().is_some());
        tabs_live + split_live + translator_live
    }

    fn collect_active_page_refs(
        &self,
    ) -> (
        Vec<takeweb_privacy::ext_protocol::ActivePageRef>,
        Vec<takeweb_privacy::ext_protocol::ActivePageRef>,
    ) {
        let mut normal_pages = Vec::new();
        let mut private_pages = Vec::new();
        for tab in self.tabs.borrow().iter() {
            if tab.is_discarded() {
                continue;
            }
            if let Some(view) = tab.view() {
                let tab_is_private =
                    tab.is_private || view.network_session().is_some_and(|s| s.is_ephemeral());
                let uri = view
                    .uri()
                    .map(|u| u.to_string())
                    .unwrap_or_else(|| tab.logical_url());
                push_active_page_ref_for_context(
                    tab_is_private,
                    view.page_id(),
                    &uri,
                    &mut normal_pages,
                    &mut private_pages,
                );
            }
        }
        if let Some(ref view) = *self.split.web_view.borrow() {
            let split_is_private = self.is_private_mode.get()
                || view.network_session().is_some_and(|s| s.is_ephemeral());
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            push_active_page_ref_for_context(
                split_is_private,
                view.page_id(),
                &uri,
                &mut normal_pages,
                &mut private_pages,
            );
        }
        if let Some(ref view) = *self.translator.normal_host.view.borrow() {
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            push_active_page_ref_for_context(
                false,
                view.page_id(),
                &uri,
                &mut normal_pages,
                &mut private_pages,
            );
        }
        if let Some(ref view) = *self.translator.private_host.view.borrow() {
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            push_active_page_ref_for_context(
                true,
                view.page_id(),
                &uri,
                &mut normal_pages,
                &mut private_pages,
            );
        }
        (normal_pages, private_pages)
    }

    fn has_loading_web_view(&self) -> bool {
        if self
            .tabs
            .borrow()
            .iter()
            .any(|tab| tab.view().is_some_and(|v| v.is_loading()))
        {
            return true;
        }
        self.split
            .web_view
            .borrow()
            .as_ref()
            .is_some_and(|v| v.is_loading())
    }

    /// Bounded-debounce post-navigation / post-close check that evicts orphaned
    /// cross-site `WebProcessCache` processes via WebProcess extension IPC when
    /// process count or RSS exceeds bounds.
    pub(crate) fn schedule_excess_webprocess_reclaim(self: &Rc<Self>) {
        self.schedule_webprocess_reclaim_inner(false, false);
    }

    pub(crate) fn schedule_post_close_webprocess_reclaim(self: &Rc<Self>) {
        self.post_close_reclaim_retries.set(3);
        self.schedule_webprocess_reclaim_inner(true, false);
    }

    fn retry_post_close_reclaim_if_remaining(self: &Rc<Self>) {
        let rem = self.post_close_reclaim_retries.get();
        if rem > 0 {
            self.post_close_reclaim_retries.set(rem - 1);
            self.schedule_webprocess_reclaim_inner(true, true);
        }
    }

    fn schedule_webprocess_reclaim_inner(self: &Rc<Self>, post_close: bool, is_retry: bool) {
        if !post_close && self.reclaim_source.borrow().is_some() {
            return;
        }
        if let Some(prev) = self.reclaim_source.borrow_mut().take() {
            prev.remove();
        }
        let delay = if is_retry {
            std::time::Duration::from_millis(1200)
        } else if post_close {
            let min_delay = std::time::Duration::from_millis(400);
            if let Some(last) = self.last_webprocess_reclaim.get() {
                std::time::Duration::from_millis(300)
                    .saturating_sub(last.elapsed())
                    .max(min_delay)
            } else {
                min_delay
            }
        } else {
            let min_delay = std::time::Duration::from_millis(800);
            if let Some(last) = self.last_webprocess_reclaim.get() {
                let cooldown = std::time::Duration::from_millis(1500);
                cooldown.saturating_sub(last.elapsed()).max(min_delay)
            } else {
                min_delay
            }
        };
        let weak = Rc::downgrade(self);
        let source_id = glib::timeout_add_local_once(delay, move || {
            let Some(this) = weak.upgrade() else {
                return;
            };
            *this.reclaim_source.borrow_mut() = None;

            if super::DETACHED_TABS.with(|dt| !dt.borrow().is_empty())
                || this.reclaim_inflight.get()
                || this.has_loading_web_view()
            {
                if post_close {
                    this.retry_post_close_reclaim_if_remaining();
                }
                return;
            }
            this.reclaim_inflight.set(true);
            let live_tabs = this.live_tab_count();
            let (tx, rx) = crate::browser::async_util::oneshot::channel();
            std::thread::spawn(move || {
                let stats = crate::browser::performance::measure_child_web_process_stats();
                let total_ram_mb = crate::browser::performance::detect_total_ram_mb();
                let _ = tx.send((stats, total_ram_mb));
            });

            glib::spawn_future_local(async move {
                let Ok(((wp_count, wp_rss_mb), total_ram_mb)) = rx.await else {
                    this.reclaim_inflight.set(false);
                    return;
                };
                this.reclaim_inflight.set(false);
                if super::DETACHED_TABS.with(|dt| !dt.borrow().is_empty())
                    || this.has_loading_web_view()
                {
                    if post_close {
                        this.retry_post_close_reclaim_if_remaining();
                    }
                    return;
                }
                let live_tabs = this.live_tab_count().min(live_tabs.max(1));
                let should_reclaim = crate::browser::performance::should_reclaim_web_process_cache(
                    total_ram_mb,
                    wp_count,
                    wp_rss_mb,
                    live_tabs,
                ) || (post_close && wp_count > live_tabs);
                if should_reclaim {
                    this.post_close_reclaim_retries.set(0);
                    this.last_webprocess_reclaim
                        .set(Some(std::time::Instant::now()));
                    let (normal_pages, private_pages) = this.collect_active_page_refs();
                    let evicted = this
                        .engine
                        .borrow()
                        .trigger_webkit_memory_pressure_relief_with_pages(
                            &normal_pages,
                            &private_pages,
                        );
                    crate::browser::performance::trim_process_memory();
                    log::info!(
                        "WebProcess reclaim check: wp_count={wp_count} wp_rss={wp_rss_mb}MiB live_tabs={live_tabs} post_close={post_close} evicted={evicted}"
                    );
                }
            });
        });
        *self.reclaim_source.borrow_mut() = Some(source_id);
    }

    pub(crate) fn schedule_view_process_cleanup(
        self: &Rc<Self>,
        view: webkit6::WebView,
        terminate_process: bool,
    ) {
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
            if terminate_process {
                view.terminate_web_process();
            }
            drop(view);
            crate::browser::performance::trim_process_memory();
            if let Some(this) = weak.upgrade() {
                this.schedule_post_close_webprocess_reclaim();
            }
        });
    }

    pub(crate) fn enter_private_browsing_with_urls(self: &Rc<Self>, urls: Vec<String>) {
        if self.is_private_mode.get() {
            for (i, url) in urls.iter().enumerate() {
                self.open_tab(url, None, i == 0);
            }
            return;
        }
        if !urls.is_empty() {
            self.pending_private_urls.borrow_mut().extend(urls);
            if !self.session_guard.has_password() {
                self.session_guard.set_has_prompted(true);
            }
        }
        self.enter_private_browsing();
    }

    pub(crate) fn enter_private_browsing(self: &Rc<Self>) {
        if self.is_private_mode.get() {
            return;
        }

        if !self.session_guard.has_prompted() {
            let this_set = Rc::clone(self);
            let this_skip = Rc::clone(self);
            show_setup_password_dialog(
                &self.window,
                Rc::clone(&self.session_guard),
                move || {
                    this_set.session_guard.set_has_prompted(true);
                    this_set.do_enter_private_browsing();
                },
                move || {
                    this_skip.session_guard.clear_password();
                    this_skip.session_guard.set_has_prompted(true);
                    this_skip.do_enter_private_browsing();
                },
            );
            return;
        }

        if self.session_guard.has_password() && self.session_guard.is_locked() {
            let this_unlock = Rc::clone(self);
            let this_wipe = Rc::clone(self);
            show_unlock_password_dialog(
                &self.window,
                Rc::clone(&self.session_guard),
                move || {
                    this_unlock.session_guard.set_locked(false);
                    this_unlock.do_enter_private_browsing();
                },
                move || {
                    this_wipe.wipe_private_session();
                },
            );
            return;
        }

        self.do_enter_private_browsing();
    }

    pub(crate) fn reset_mpris_playback(&self) {
        if let Some(ref mpris) = *self.mpris_controller.borrow() {
            mpris.update_playback(crate::browser::mpris::PlaybackStatus::Stopped, "", "", "");
        }
    }

    pub(crate) fn pause_private_tabs_media(&self) {
        for tab in self.tabs.borrow().iter() {
            if !tab.is_private {
                continue;
            }
            if let Some(view) = tab.view() {
                view.evaluate_javascript(
                    "document.querySelectorAll('video,audio').forEach(function(m){try{m.pause();}catch(_){}});",
                    Some(crate::browser::engine::IPC_WORLD),
                    None,
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        }
    }

    pub(crate) fn sync_downloads_ui_for_mode(&self) {
        let is_priv = self.is_private_mode.get();
        self.downloads_popover.set_private_mode(is_priv);
        self.header
            .downloads_button
            .set_visible(self.download_manager.has_items_for_mode(is_priv));
    }

    pub(crate) fn reset_transient_ui_for_mode_switch(&self) {
        self.download_manager.cancel_active_dialogs();
        for slot in [
            &self.banners.active_tls_dialog,
            &self.banners.active_mime_dialog,
        ] {
            if let Some(weak_dlg) = slot.borrow_mut().take() {
                if let Some(dlg) = weak_dlg.upgrade() {
                    libadwaita::prelude::AdwDialogExt::force_close(&dlg);
                }
            }
        }
        self.find_bar.clear_and_close();
        self.permission_bar.dismiss_all();
        self.close_all_popovers();
        self.status_label.set_text("");
        self.status_label.set_visible(false);
        self.is_reader_active.set(false);
        self.header
            .reader_button
            .remove_css_class("suggested-action");
        self.header.reader_button.remove_css_class("active");
    }

    pub(crate) fn do_enter_private_browsing(self: &Rc<Self>) {
        if self.is_private_mode.get() {
            return;
        }
        self.reset_transient_ui_for_mode_switch();
        self.reset_mpris_playback();
        if self.split.active.get() {
            self.close_split_view();
        }
        let was_open = self.detach_tab_overview_for_view_switch();
        self.is_private_mode.set(true);
        self.sync_downloads_ui_for_mode();
        self.tab_bar.set_view(Some(&self.private_tab_view));
        self.split
            .paned
            .set_start_child(Some(&self.private_tab_view));
        self.mount_tab_overview(&self.private_tab_view);

        let queued_urls: Vec<String> = self.pending_private_urls.borrow_mut().drain(..).collect();
        if !queued_urls.is_empty() {
            for (i, url) in queued_urls.iter().enumerate() {
                self.open_tab(url, None, i == 0);
            }
        } else if self.private_tab_view.n_pages() == 0 {
            self.open_tab(START_URL, None, true);
        }

        self.finish_tab_overview_switch(&self.private_tab_view, was_open);

        // Mark background normal browsing tabs inactive without muting active alerts/audio
        let normal_tab_ids: Vec<u64> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| !t.is_private)
            .map(|t| t.id)
            .collect();
        self.memory_manager
            .mark_tabs_background(&normal_tab_ids, false);

        // Wake up active private tab
        if let Some(tab) = self.current_tab() {
            if tab.is_discarded() {
                self.restore_tab(&tab);
            }
            self.memory_manager.switch_to_tab(tab.id);
        }

        self.overview.dock.set_private_mode(true);
        self.sidebar.set_anonymous_mode(true);

        self.update_tls_banner();
        self.sync_chrome();
        self.refresh_tabs_and_groups();
        self.toast(crate::i18n::tr("app.private_mode_notice"));
    }

    pub(crate) fn exit_private_browsing(self: &Rc<Self>) {
        if !self.is_private_mode.get() {
            return;
        }
        self.reset_transient_ui_for_mode_switch();
        self.pause_private_tabs_media();
        self.reset_mpris_playback();
        self.purge_private_translator_state();
        if self.split.active.get() {
            self.close_split_view();
        }
        self.session_guard.set_locked(true);
        let was_open = self.detach_tab_overview_for_view_switch();
        self.is_private_mode.set(false);
        self.sync_downloads_ui_for_mode();

        self.tab_bar.set_view(Some(&self.normal_tab_view));
        self.split
            .paned
            .set_start_child(Some(&self.normal_tab_view));
        self.mount_tab_overview(&self.normal_tab_view);

        // Ensure normal_tab_view has at least 1 tab so the browser never crashes on an empty view
        if self.normal_tab_view.n_pages() == 0 {
            self.open_tab(START_URL, None, true);
        }

        self.finish_tab_overview_switch(&self.normal_tab_view, was_open);

        // Mark background private browsing tabs inactive and mute audio while private mode is locked
        let private_tab_ids: Vec<u64> = self
            .tabs
            .borrow()
            .iter()
            .filter(|t| t.is_private)
            .map(|t| t.id)
            .collect();
        self.memory_manager
            .mark_tabs_background(&private_tab_ids, true);

        // Wake up active normal tab
        if let Some(tab) = self.current_tab() {
            if tab.is_discarded() {
                self.restore_tab(&tab);
            }
            self.memory_manager.switch_to_tab(tab.id);
        }

        self.overview.dock.set_private_mode(false);
        self.sidebar.set_anonymous_mode(false);

        self.update_tls_banner();
        self.sync_chrome();
        self.refresh_tabs_and_groups();
    }

    pub(crate) fn wipe_private_session(self: &Rc<Self>) {
        self.pending_private_urls.borrow_mut().clear();
        self.session_guard.reset();
        self.reset_transient_ui_for_mode_switch();
        self.reset_mpris_playback();
        if self.split.active.get() {
            self.close_split_view();
        }
        if self.is_private_mode.get() {
            self.exit_private_browsing();
        } else {
            self.overview.dock.set_private_mode(false);
        }

        self.switching_group.set(true);
        let mut views_to_terminate = Vec::new();
        while self.private_tab_view.n_pages() > 0 {
            let page = self.private_tab_view.nth_page(0);
            if let Some(tab) = self.tab_for_page(&page) {
                self.memory_manager.unregister_tab(tab.id);
                let taken_view = tab.web_view.borrow_mut().take();
                if let Some(view) = taken_view {
                    tab.container.remove(&view);
                    views_to_terminate.push(view);
                }
            }
            self.tabs.borrow_mut().retain(|tab| tab.page != page);
            self.private_tab_view.close_page(&page);
        }
        self.switching_group.set(false);

        if !views_to_terminate.is_empty() {
            let weak = Rc::downgrade(self);
            glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
                for view in views_to_terminate {
                    view.terminate_web_process();
                }
                crate::browser::performance::trim_process_memory();
                if let Some(this) = weak.upgrade() {
                    this.schedule_post_close_webprocess_reclaim();
                }
            });
        } else {
            self.schedule_post_close_webprocess_reclaim();
        }

        self.engine.borrow().wipe_ephemeral_network();
        self.maybe_clear_private_custom_wallpaper();
        self.purge_private_translator_state();
        self.download_manager.clear_private_downloads();
        self.sync_downloads_ui_for_mode();
        self.sync_adaptive_chrome_color();

        self.toast(crate::i18n::tr("app.private_session_ended"));
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn is_tab_evictable(
        is_selected: bool,
        is_discarded: bool,
        is_pinned: bool,
        is_playing_audio: bool,
        is_loading: bool,
        has_dirty_form: bool,
        is_low_memory: bool,
        url: &str,
    ) -> bool {
        if is_selected || is_discarded || is_pinned || is_playing_audio || is_loading {
            return false;
        }
        if has_dirty_form && !is_low_memory {
            return false;
        }
        !url.is_empty() && url != "about:blank" && !BrowserEngine::is_internal_uri(url)
    }

    fn effective_tab_url(tab: &BrowserTab) -> String {
        if let Some(view) = tab.view() {
            if let Some(uri) = view.uri() {
                let logical = BrowserEngine::logical_url(&uri);
                if !logical.is_empty() && logical != "about:blank" {
                    return logical;
                }
            }
        }
        tab.logical_url()
    }

    pub(crate) fn discard_tab(self: &Rc<Self>, tab_id: u64) -> bool {
        let tab = self.tabs.borrow().iter().find(|t| t.id == tab_id).cloned();
        let Some(tab) = tab else {
            return false;
        };

        let is_selected = self.tab_view().selected_page().as_ref() == Some(&tab.page);
        let is_discarded = tab.is_discarded();
        let is_pinned = tab.page.is_pinned();
        let (is_playing_audio, is_loading) = tab
            .view()
            .map(|v| (v.is_playing_audio(), v.is_loading()))
            .unwrap_or((false, false));
        let is_low_memory = self.memory_manager.is_low_memory_mode();
        let url = Self::effective_tab_url(&tab);

        if !Self::is_tab_evictable(
            is_selected,
            is_discarded,
            is_pinned,
            is_playing_audio,
            is_loading,
            tab.has_dirty_form.get(),
            is_low_memory,
            &url,
        ) {
            log::debug!(
                "Skipping discard for protected or non-evictable tab #{}",
                tab.id
            );
            return false;
        }

        // 1. Record the actual current URL and page title BEFORE taking and dropping the WebView!
        tab.set_requested_url(&url);

        let page_title = tab.page.title().to_string();
        let title = if page_title.trim().is_empty() {
            url.clone()
        } else {
            page_title
        };

        // 2. Now take the WebView and unparent it from GTK
        let Some(view) = tab.web_view.borrow_mut().take() else {
            return false;
        };

        // 2. Capture session state (history, form inputs, scroll) before detaching
        let session_state = view.session_state();
        let media_progress = tab.last_media_position.get();
        let media_url = tab.last_media_url.borrow().clone();

        self.memory_manager.unregister_tab(tab.id);
        tab.theme_color.set(None);
        tab.container.remove(&view);

        let terminate_process =
            !self.has_live_process_group_peer(tab.web_process_group.get(), tab.id);
        self.schedule_view_process_cleanup(view, terminate_process);

        *tab.discarded_state.borrow_mut() = Some(crate::ui::tab::DiscardedTabState {
            url: url.clone(),
            title: title.clone(),
            scroll_x: 0,
            scroll_y: 0,
            session_state,
            media_progress_secs: media_progress,
            media_url,
        });

        let domain = FaviconManager::extract_domain(&url);
        let cached_fav = if !tab.is_private && !domain.is_empty() {
            FaviconManager::global().get_cached(&domain)
        } else {
            None
        };

        if let Some(ref tex) = cached_fav {
            tab.page.set_icon(Some(tex));
        } else {
            tab.page.set_icon(Some(&gtk4::gio::ThemedIcon::from_names(&[
                "weather-clear-night-symbolic",
                "weather-few-clouds-symbolic",
                "cloud-symbolic",
                "web-browser-symbolic",
            ])));
        }
        tab.page
            .set_indicator_icon(Some(&gtk4::gio::ThemedIcon::new(
                "weather-clear-night-symbolic",
            )));
        tab.page
            .set_indicator_tooltip(crate::i18n::tr("tab.sleeping_tab"));
        tab.page.set_indicator_activatable(false);
        let sleeping_suffix = crate::i18n::tr("tab.sleeping_tab");
        tab.page
            .set_tooltip(&format!("{title} ({sleeping_suffix})"));
        tab.page.set_live_thumbnail(false);
        tab.page.set_loading(false);
        if tab.is_private {
            log::debug!(
                "Private tab #{} discarded: WebView detached and dropped",
                tab.id
            );
        } else {
            log::debug!(
                "Tab #{} ({}) discarded: WebView detached and dropped",
                tab.id,
                crate::browser::network::sanitize_url_for_log(&url)
            );
        }
        true
    }

    pub(crate) fn restore_tab(self: &Rc<Self>, tab: &Rc<BrowserTab>) {
        if !tab.is_discarded() {
            return;
        }

        let state = tab.discarded_state.borrow_mut().take();
        let (url, title, session_state, media_progress, media_url) = if let Some(s) = state {
            (
                s.url,
                s.title,
                s.session_state,
                s.media_progress_secs,
                s.media_url,
            )
        } else {
            (
                tab.logical_url(),
                tab.page.title().to_string(),
                None,
                None,
                String::new(),
            )
        };

        if !title.is_empty() {
            tab.page.set_title(&title);
            tab.page.set_tooltip(&title);
        }
        tab.page.set_indicator_icon(None::<&gtk4::gio::ThemedIcon>);
        tab.page.set_loading(true);

        let is_priv = tab.is_private || self.is_private_mode.get();
        let new_view = if is_priv {
            self.engine.borrow().create_private_web_view()
        } else {
            self.engine.borrow().create_web_view()
        };
        tab.web_process_group
            .set(BrowserTab::next_web_process_group());

        new_view.add_css_class("take-web-view");
        if is_priv {
            new_view.add_css_class("take-private-web-view");
        }
        let bg = if libadwaita::StyleManager::default().is_dark() {
            gtk4::gdk::RGBA::new(0.055, 0.063, 0.078, 1.0)
        } else {
            gtk4::gdk::RGBA::new(1.0, 1.0, 1.0, 1.0)
        };
        new_view.set_background_color(&bg);
        new_view.set_hexpand(true);
        new_view.set_vexpand(true);

        tab.container.append(&new_view);
        tab.connect_internal_signals(&new_view);
        *tab.web_view.borrow_mut() = Some(new_view.clone());

        let is_selected = self.tab_view().selected_page().as_ref() == Some(&tab.page);
        self.memory_manager
            .register_tab(tab.id, &new_view, is_selected);
        self.attach_tab_signals(tab, &new_view);

        self.engine.borrow().apply_settings_for_uri(&new_view, &url);
        self.sync_letterboxing_for_tab(tab, Some(&url));

        if let Some(ref s) = session_state {
            new_view.restore_session_state(s);
            if let Some(item) = new_view.back_forward_list().and_then(|l| l.current_item()) {
                new_view.go_to_back_forward_list_item(&item);
            }
        }
        if new_view.uri().is_none() && !url.is_empty() && url != "about:blank" {
            let https_only = self.engine.borrow().is_https_only();
            tab.load_url(&url, https_only);
        }
        new_view.set_visible(true);
        new_view.queue_draw();

        tab.last_active.set(std::time::Instant::now());
        if let Some(pos) = media_progress {
            tab.last_media_position.set(Some(pos));
            *tab.last_media_url.borrow_mut() = media_url;
        }
        if is_priv {
            log::debug!("Private tab #{} restored from discard", tab.id);
        } else {
            log::debug!(
                "Tab #{} restored from discard, reloading {}",
                tab.id,
                crate::browser::network::sanitize_url_for_log(&url)
            );
        }
    }

    pub(crate) fn enforce_max_live_tabs(self: &Rc<Self>) {
        let explicit_cap = std::env::var("TAKEWEB_MAX_LIVE_TABS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok());
        if !self.memory_manager.is_sleep_enabled() && explicit_cap.is_none() {
            return;
        }
        let use_nvidia_cap = explicit_cap.is_none()
            && matches!(
                performance::detect_hardware_profile(),
                HardwareProfile::NvidiaProprietaryWaylandX11
                    | HardwareProfile::NvidiaProprietaryPureWayland
                    | HardwareProfile::NvidiaProprietaryX11
            );
        let is_low_memory = self.memory_manager.is_low_memory_mode();
        let max_live_tabs: usize = explicit_cap
            .unwrap_or_else(|| {
                let ram_cap =
                    Self::calculate_max_live_tabs_for_ram(performance::detect_total_ram_mb());
                let base_cap = if use_nvidia_cap {
                    ram_cap.min(4)
                } else {
                    ram_cap
                };
                if is_low_memory {
                    (base_cap / 2).max(3)
                } else {
                    base_cap
                }
            })
            .max(1);

        let total_live = self.live_tab_count();
        if total_live <= max_live_tabs {
            return;
        }

        let tabs = self.tabs.borrow().clone();
        let selected_page = self.tab_view().selected_page();

        let now = std::time::Instant::now();
        let min_inactive_age = if let Some(secs) = std::env::var("TAKEWEB_MIN_INACTIVE_AGE_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
        {
            std::time::Duration::from_secs(secs)
        } else if use_nvidia_cap
            || explicit_cap.is_some()
            || total_live > max_live_tabs.saturating_mul(2)
        {
            std::time::Duration::from_secs(5)
        } else {
            std::time::Duration::from_secs(10)
        };

        // Candidates for discard: live, evictable, and inactive for at least min_inactive_age
        let mut candidates: Vec<Rc<BrowserTab>> = tabs
            .into_iter()
            .filter(|tab| {
                let Some(view) = tab.view() else {
                    return false;
                };
                let url = Self::effective_tab_url(tab);
                if !Self::is_tab_evictable(
                    selected_page.as_ref() == Some(&tab.page),
                    tab.is_discarded(),
                    tab.page.is_pinned(),
                    view.is_playing_audio(),
                    view.is_loading(),
                    tab.has_dirty_form.get(),
                    is_low_memory,
                    &url,
                ) {
                    return false;
                }
                now.duration_since(tab.last_active.get()) >= min_inactive_age
            })
            .collect();

        // Sort by last_active ascending (oldest first = LRU)
        candidates.sort_by_key(|t| t.last_active.get());

        let mut remaining = total_live - max_live_tabs;
        for tab in candidates {
            if !self.discard_tab(tab.id) {
                continue;
            }
            if tab.is_private {
                log::debug!(
                    "LRU Process Cap reached ({total_live} > {max_live_tabs}): discarded private tab #{}",
                    tab.id
                );
            } else {
                log::debug!(
                    "LRU Process Cap reached ({total_live} > {max_live_tabs}): discarded tab #{} ({})",
                    tab.id,
                    tab.logical_url()
                );
            }
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }
    }

    pub(crate) fn calculate_max_live_tabs_for_ram(total_mb: u64) -> usize {
        if total_mb <= 4096 {
            4
        } else if total_mb <= 8192 {
            6
        } else if total_mb <= 16384 {
            8
        } else {
            10
        }
    }
}

pub(crate) fn active_page_origin_for_reap(is_private: bool, uri: &str) -> String {
    if is_private {
        String::new()
    } else {
        takeweb_privacy::ext_protocol::extract_process_origin(uri)
    }
}

pub(crate) fn push_active_page_ref_for_context(
    is_private: bool,
    page_id: u64,
    uri: &str,
    normal_pages: &mut Vec<takeweb_privacy::ext_protocol::ActivePageRef>,
    private_pages: &mut Vec<takeweb_privacy::ext_protocol::ActivePageRef>,
) {
    let entry = takeweb_privacy::ext_protocol::ActivePageRef {
        page_id,
        origin: active_page_origin_for_reap(is_private, uri),
    };
    if is_private {
        private_pages.push(entry);
    } else {
        normal_pages.push(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::Inner;

    #[test]
    fn test_is_tab_evictable_guards() {
        assert!(Inner::is_tab_evictable(
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            "https://example.com/"
        ));

        // Selected, discarded, pinned, audio, and loading tabs stay live.
        assert!(!Inner::is_tab_evictable(
            true,
            false,
            false,
            false,
            false,
            false,
            false,
            "https://example.com/"
        ));
        assert!(!Inner::is_tab_evictable(
            false,
            true,
            false,
            false,
            false,
            false,
            false,
            "https://example.com/"
        ));
        assert!(!Inner::is_tab_evictable(
            false,
            false,
            true,
            false,
            false,
            false,
            false,
            "https://example.com/"
        ));
        assert!(!Inner::is_tab_evictable(
            false,
            false,
            false,
            true,
            false,
            false,
            false,
            "https://example.com/"
        ));
        assert!(!Inner::is_tab_evictable(
            false,
            false,
            false,
            false,
            true,
            false,
            false,
            "https://example.com/"
        ));

        // Dirty forms are spared in normal mode, allowed under low memory pressure.
        assert!(!Inner::is_tab_evictable(
            false,
            false,
            false,
            false,
            false,
            true,
            false,
            "https://example.com/"
        ));
        assert!(Inner::is_tab_evictable(
            false,
            false,
            false,
            false,
            false,
            true,
            true,
            "https://example.com/"
        ));

        // Internal, blank, and empty URLs are skipped.
        assert!(!Inner::is_tab_evictable(
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            "take://settings/"
        ));
        assert!(!Inner::is_tab_evictable(
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            "about:blank"
        ));
        assert!(!Inner::is_tab_evictable(
            false, false, false, false, false, false, false, ""
        ));
    }

    #[test]
    fn test_should_detach_process_group_for_origin() {
        // Different HTTP origins than all live peers -> detach into own WebProcess group.
        assert!(Inner::should_detach_process_group_for_origin(
            "https://other.example",
            ["https://parent.example".to_string()]
        ));

        // Same origin as any peer -> stay in shared group so opener/popup remain safe.
        assert!(!Inner::should_detach_process_group_for_origin(
            "https://parent.example",
            [
                "https://other.example".to_string(),
                "https://parent.example".to_string()
            ]
        ));

        // Empty origins (mid-load / internal) or no peers -> never detach.
        assert!(!Inner::should_detach_process_group_for_origin(
            "",
            ["https://parent.example".to_string()]
        ));
        assert!(!Inner::should_detach_process_group_for_origin(
            "https://other.example",
            [String::new()]
        ));
        assert!(!Inner::should_detach_process_group_for_origin(
            "https://other.example",
            std::iter::empty::<String>()
        ));
    }

    #[test]
    fn reap_active_page_origin_blanks_private_views() {
        use super::active_page_origin_for_reap;

        assert_eq!(
            active_page_origin_for_reap(true, "https://secret.example/path"),
            ""
        );
        assert_eq!(
            active_page_origin_for_reap(false, "https://Public.Example:8443/path"),
            "https://public.example:8443"
        );
        assert_eq!(
            active_page_origin_for_reap(false, "take://start/"),
            "take://start"
        );
        assert_eq!(active_page_origin_for_reap(false, "about:blank"), "");
        assert_eq!(active_page_origin_for_reap(true, "take://start/"), "");
    }

    #[test]
    fn reap_partition_routes_private_pages_without_id_table() {
        use super::push_active_page_ref_for_context;

        let mut normal_pages = Vec::new();
        let mut private_pages = Vec::new();

        push_active_page_ref_for_context(
            false,
            10,
            "https://Example.COM/home",
            &mut normal_pages,
            &mut private_pages,
        );
        push_active_page_ref_for_context(
            true,
            9001,
            "https://www.google.com/search?q=test",
            &mut normal_pages,
            &mut private_pages,
        );

        assert_eq!(normal_pages.len(), 1);
        assert_eq!(normal_pages[0].page_id, 10);
        assert_eq!(normal_pages[0].origin, "https://example.com");

        assert_eq!(private_pages.len(), 1);
        assert_eq!(private_pages[0].page_id, 9001);
        assert_eq!(private_pages[0].origin, "");
    }
}
