use super::super::Inner;
use crate::browser::BrowserEngine;
use std::rc::Rc;
use webkit6::prelude::*;

pub(super) fn connect_engine_ipc(inner: &Rc<Inner>) {
    let weak_tracker = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_tracker_block_listener(move |domain, rule, is_private, page_id| {
            if let Some(this) = weak_tracker.upgrade() {
                this.record_tracker_blocked(domain, rule, is_private, page_id);
                if !is_private {
                    this.privacy_stats_changed();
                }
            }
        });

    let weak_fp = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_fingerprint_listener(move |vector, count, is_private| {
            if let Some(this) = weak_fp.upgrade() {
                this.record_fingerprint_defended(vector, count, is_private);
                if !is_private {
                    this.privacy_stats_changed();
                }
            }
        });

    let weak_theme_color = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_theme_color_listener(move |color, href, is_private| {
            let Some(this) = weak_theme_color.upgrade() else {
                return;
            };
            let matched_tabs: Vec<_> = this
                .tabs
                .borrow()
                .iter()
                .filter(|t| {
                    t.is_private == is_private
                        && !t.is_discarded()
                        && !t.is_error_page.get()
                        && t.view()
                            .and_then(|v| v.uri())
                            .is_some_and(|u| u.as_str().split('#').next() == href.split('#').next())
                })
                .cloned()
                .collect();
            let current = this.current_tab();
            let mut sync_needed = false;
            for tab in matched_tabs {
                tab.theme_color.set(color);
                if current.as_ref().is_some_and(|cur| Rc::ptr_eq(cur, &tab)) {
                    sync_needed = true;
                }
            }
            if sync_needed {
                this.sync_adaptive_chrome_color();
            }
        });

    let weak_settings = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_settings_change_listener(move |key, value| {
            if let Some(this) = weak_settings.upgrade() {
                this.on_setting_changed(key, value);
            }
        });

    let weak_translate_ipc = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_translate_listener(move |json_str| {
            let Some(this) = weak_translate_ipc.upgrade() else {
                return;
            };
            let Ok(payload) = serde_json::from_str::<serde_json::Value>(json_str) else {
                return;
            };
            let nonce = payload.get("nonce").and_then(|v| v.as_str()).unwrap_or("");
            if nonce.is_empty() {
                log::warn!("Blocked takeTranslate IPC without tab nonce");
                return;
            }
            let verified_tab = {
                let mut nonces = this.translator.nonces.borrow_mut();
                nonces.retain(|_, weak| weak.strong_count() > 0);
                nonces
                    .get(nonce)
                    .and_then(|weak| weak.upgrade())
                    .filter(|t| this.tabs.borrow().iter().any(|live| Rc::ptr_eq(live, t)))
            };
            let Some(verified_tab) = verified_tab else {
                log::warn!("Blocked takeTranslate IPC with unknown or stale tab nonce");
                return;
            };
            let msg_type = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match msg_type {
                "ensureModels" => {
                    let source_lang = payload
                        .get("sourceLang")
                        .and_then(|v| v.as_str())
                        .unwrap_or("en")
                        .to_string();
                    let target_lang = payload
                        .get("targetLang")
                        .and_then(|v| v.as_str())
                        .unwrap_or("ru")
                        .to_string();
                    let action = payload
                        .get("action")
                        .and_then(|v| v.as_str())
                        .unwrap_or("page")
                        .to_string();
                    let request_id = payload
                        .get("requestId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("req")
                        .to_string();
                    let user_initiated = verified_tab.translator_user_initiated.get();
                    this.start_bergamot_translation_flow_for_tab(
                        Some(verified_tab),
                        &source_lang,
                        &target_lang,
                        &action,
                        &request_id,
                        user_initiated,
                    );
                }
                "translateBatch" => {
                    let request_id = payload
                        .get("requestId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    if request_id.is_empty() || request_id.len() > 64 {
                        return;
                    }
                    {
                        let mut rates = this.translator.tab_rate_limits.borrow_mut();
                        let now = std::time::Instant::now();
                        let entry = rates.entry(verified_tab.id).or_insert((now, 0));
                        if now.duration_since(entry.0) >= std::time::Duration::from_secs(2) {
                            *entry = (now, 1);
                        } else if entry.1 >= 20 {
                            log::warn!("Rate-limited translateBatch from tab #{}", verified_tab.id);
                            return;
                        } else {
                            entry.1 += 1;
                        }
                    }
                    let is_pivot = payload
                        .get("isPivot")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let is_html = payload
                        .get("isHtml")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let pairs: Vec<String> = payload
                        .get("pairs")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if pairs.is_empty()
                        || pairs.len() > 4
                        || !pairs
                            .iter()
                            .all(|p| crate::browser::translator::find_model_spec(p).is_some())
                    {
                        log::warn!("Blocked translateBatch with invalid pairs");
                        return;
                    }
                    let texts: Vec<String> = payload
                        .get("texts")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    let total_text_bytes: usize = texts.iter().map(|s| s.len()).sum();
                    if texts.is_empty() || texts.len() > 64 || total_text_bytes > 65_536 {
                        log::warn!(
                            "Blocked translateBatch exceeding batch limits (count={}, bytes={})",
                            texts.len(),
                            total_text_bytes
                        );
                        return;
                    }
                    if let Some(view) = verified_tab.view() {
                        let current_uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
                        let expected_origin =
                            takeweb_privacy::ext_protocol::extract_http_origin(&current_uri);
                        if expected_origin.is_empty() {
                            return;
                        }
                        let composite_id = format!("{}:{request_id}", verified_tab.id);
                        {
                            let mut inflight = this.translator.inflight_requests.borrow_mut();
                            let tab_inflight = inflight
                                .values()
                                .filter(|req| req.tab_id == verified_tab.id)
                                .count();
                            if inflight.len() >= 256 || tab_inflight >= 32 {
                                log::warn!("Blocked translateBatch: too many inflight requests");
                                return;
                            }
                            inflight.insert(
                                composite_id.clone(),
                                super::super::InflightTranslateRequest {
                                    tab_id: verified_tab.id,
                                    is_private: verified_tab.is_private,
                                    nav_id: verified_tab.navigation_id.get(),
                                    expected_origin,
                                    orig_request_id: request_id.clone(),
                                    tab: Rc::downgrade(&verified_tab),
                                    view,
                                },
                            );
                        }
                        let js = crate::browser::translator::build_host_run_job_js(
                            &composite_id,
                            &pairs,
                            is_pivot,
                            is_html,
                            &texts,
                        );
                        this.dispatch_to_translator_host(verified_tab.is_private, js);
                    }
                }
                "pageLanguageDetected" => {
                    let raw_lang = payload.get("lang").and_then(|v| v.as_str()).unwrap_or("en");
                    let Some(lang) = normalize_detected_page_lang(raw_lang) else {
                        return;
                    };
                    let url = verified_tab.logical_url();
                    *verified_tab.detected_lang.borrow_mut() = Some(lang.clone());
                    if this
                        .current_tab()
                        .is_some_and(|cur| Rc::ptr_eq(&cur, &verified_tab))
                    {
                        this.translator.popover.set_detected_language(Some(&lang));
                    }
                    this.maybe_trigger_auto_translate(&verified_tab, &lang, &url);
                }
                "translationFinished"
                    if this
                        .current_tab()
                        .is_some_and(|cur| Rc::ptr_eq(&cur, &verified_tab)) =>
                {
                    this.translator.popover.mark_translated();
                    this.toast(crate::i18n::tr("translate_status_done"));
                }
                _ => {}
            }
        });

    let weak_host_ipc = Rc::downgrade(inner);
    inner.engine.borrow().setup_translator_host_listener(
        move |json_str, host_is_private, host_page_id| {
            let Some(this) = weak_host_ipc.upgrade() else {
                return;
            };
            let active_host_view = {
                let slot = this.host_slot(host_is_private);
                slot.view.borrow().clone()
            };
            let Some(active_view) = active_host_view else {
                return;
            };
            if active_view.page_id() != host_page_id {
                return;
            }
            let Ok(payload) = serde_json::from_str::<serde_json::Value>(json_str) else {
                return;
            };
            let msg_type = payload.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match msg_type {
                "hostReady" => {
                    let slot = this.host_slot(host_is_private);
                    slot.host_ready.set(true);
                    let jobs: Vec<String> = slot.pending_jobs.borrow_mut().drain(..).collect();
                    for js in jobs {
                        active_view.evaluate_javascript(
                            &js,
                            None,
                            None,
                            None::<&gio::Cancellable>,
                            |_| {},
                        );
                    }
                }
                "jobDone" => {
                    let request_id = payload
                        .get("requestId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let translations: Vec<String> = payload
                        .get("translations")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(req) = this
                        .translator
                        .inflight_requests
                        .borrow_mut()
                        .remove(request_id)
                    {
                        if req.is_private == host_is_private
                            && req.tab.upgrade().is_some_and(|t| {
                                super::super::translation::is_translate_callback_valid(
                                    &t,
                                    req.nav_id,
                                    &req.view,
                                    &req.expected_origin,
                                )
                            })
                        {
                            let js = crate::browser::translator::build_batch_result_js(
                                &req.orig_request_id,
                                Some(&translations),
                                None,
                            );
                            req.view.evaluate_javascript(
                                &js,
                                Some(crate::browser::engine::IPC_WORLD),
                                None,
                                None::<&gio::Cancellable>,
                                |_| {},
                            );
                        }
                    }
                }
                "jobError" => {
                    let request_id = payload
                        .get("requestId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let err_msg = payload
                        .get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Bergamot WASM error");
                    if this.is_private_mode.get() == host_is_private {
                        this.translator.popover.show_download_error(err_msg);
                    }
                    if let Some(req) = this
                        .translator
                        .inflight_requests
                        .borrow_mut()
                        .remove(request_id)
                    {
                        if req.is_private == host_is_private
                            && req.tab.upgrade().is_some_and(|t| {
                                super::super::translation::is_translate_callback_valid(
                                    &t,
                                    req.nav_id,
                                    &req.view,
                                    &req.expected_origin,
                                )
                            })
                        {
                            let js = crate::browser::translator::build_batch_result_js(
                                &req.orig_request_id,
                                None,
                                Some(err_msg),
                            );
                            req.view.evaluate_javascript(
                                &js,
                                Some(crate::browser::engine::IPC_WORLD),
                                None,
                                None::<&gio::Cancellable>,
                                |_| {},
                            );
                        }
                    }
                }
                _ => {}
            }
        },
    );

    let weak_reader_ipc = Rc::downgrade(inner);
    inner.engine.borrow().setup_reader_mode_listener(
        move |active, url, theme, font_size, is_private| {
            if let Some(this) = weak_reader_ipc.upgrade() {
                this.on_reader_mode_changed(active, url, theme, font_size, is_private);
            }
        },
    );

    let weak_action_ipc = Rc::downgrade(inner);
    inner
        .engine
        .borrow()
        .setup_action_listener(move |json_str, is_private| {
            let Some(this) = weak_action_ipc.upgrade() else {
                return;
            };
            let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
                return;
            };
            let action = val.get("action").and_then(|v| v.as_str()).unwrap_or("");
            let private_active = is_private || this.is_private_mode.get();
            if action == "add_favorite" {
                if private_active {
                    return;
                }
                let title = val
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let url = val.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
                if !title.is_empty() && !url.is_empty() && title.len() <= 512 && url.len() <= 2048 {
                    let full_url = if !url.contains("://") {
                        format!("https://{url}")
                    } else {
                        url.to_string()
                    };
                    if full_url.len() > 2048
                        || crate::storage::database::BrowserDatabase::validate_http_url(&full_url)
                            .is_none()
                    {
                        log::warn!("SECURITY: Rejected non-http/https favorite URL: {full_url}");
                        return;
                    }
                    if let Err(err) = this.db.add_bookmark(
                        title,
                        &full_url,
                        Some(crate::storage::database::FAVORITES_FOLDER),
                    ) {
                        log::warn!("failed to add favorite bookmark: {err}");
                    } else {
                        this.toast(crate::i18n::tr("app.bookmark_added"));
                        this.library_changed();
                    }
                }
            } else if action == "delete_favorite" {
                if private_active {
                    return;
                }
                let id = val.get("id").and_then(|v| v.as_i64());
                let url = val.get("url").and_then(|v| v.as_str()).unwrap_or("").trim();
                if url.len() > 2048 {
                    return;
                }
                let mut deleted = false;
                if let Some(bookmark_id) = id {
                    if let Ok(count) = this.db.delete_favorite_bookmark(bookmark_id) {
                        if count > 0 {
                            deleted = true;
                        }
                    }
                }
                if !deleted && !url.is_empty() {
                    let trimmed = url.trim_end_matches('/');
                    let with_slash = format!("{trimmed}/");
                    let c1 = this.db.delete_favorite_bookmark_by_url(url).unwrap_or(0);
                    let c2 = this
                        .db
                        .delete_favorite_bookmark_by_url(trimmed)
                        .unwrap_or(0);
                    let c3 = this
                        .db
                        .delete_favorite_bookmark_by_url(&with_slash)
                        .unwrap_or(0);
                    if c1 > 0 || c2 > 0 || c3 > 0 {
                        deleted = true;
                    }
                }
                if deleted {
                    this.toast(crate::i18n::tr("app.bookmark_deleted"));
                    this.library_changed();
                }
            } else if action == "reorder_favorites" {
                if private_active {
                    return;
                }
                let ids: Vec<i64> = val
                    .get("ids")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_i64())
                            .filter(|&id| id > 0)
                            .collect()
                    })
                    .unwrap_or_default();
                if !ids.is_empty() && ids.len() <= 500 {
                    if let Err(err) = this.db.reorder_favorite_bookmarks(&ids) {
                        log::warn!("failed to reorder favorite bookmarks: {err}");
                    } else {
                        this.library_changed();
                    }
                }
            } else if action == "clear_trackers" {
                if private_active {
                    return;
                }
                let focused_view = if this.split.active.get() && this.split.focused.get() {
                    this.split.web_view.borrow().clone()
                } else {
                    this.current_tab().and_then(|t| t.view())
                };
                let is_trackers_page = focused_view
                    .and_then(|v| v.uri())
                    .map(|u| crate::browser::BrowserEngine::logical_url(&u))
                    .is_some_and(|u| {
                        u == super::super::TRACKERS_URL || u == super::super::PRIVACY_URL
                    });
                if is_trackers_page {
                    this.clear_tracker_stats();
                    this.refresh_privacy_pages();
                }
            } else if action == "pick_custom_wallpaper" {
                this.open_custom_wallpaper_picker();
            } else if action == "delete_custom_wallpaper" {
                this.delete_custom_wallpaper();
            }
        });

    let weak_media_ipc = Rc::downgrade(inner);
    inner.engine.borrow().setup_media_listener(
        move |event, title, artist, url, position, dirty, is_private| {
            if let Some(this) = weak_media_ipc.upgrade() {
                if event == "form_state" {
                    if let Some(is_dirty) = dirty {
                        let logical_target = BrowserEngine::logical_url(url);
                        let tabs = this.tabs.borrow();
                        for tab in tabs.iter() {
                            let tab_url = tab.logical_url();
                            let view_uri = tab.view().and_then(|v| v.uri());
                            if matches_media_tab(
                                tab.is_private,
                                is_private,
                                &tab_url,
                                view_uri.as_deref(),
                                url,
                                &logical_target,
                            ) {
                                tab.has_dirty_form.set(is_dirty);
                                break;
                            }
                        }
                    }
                    return;
                }

                if event == "ended" {
                    let logical_target = BrowserEngine::logical_url(url);
                    let tabs = this.tabs.borrow();
                    for tab in tabs.iter() {
                        let tab_url = tab.logical_url();
                        let view_uri = tab.view().and_then(|v| v.uri());
                        if matches_media_tab(
                            tab.is_private,
                            is_private,
                            &tab_url,
                            view_uri.as_deref(),
                            url,
                            &logical_target,
                        ) {
                            tab.last_media_position.set(None);
                            tab.last_media_url.borrow_mut().clear();
                            break;
                        }
                    }
                } else if let Some(pos) = position {
                    if pos > 0.0 {
                        let logical_target = BrowserEngine::logical_url(url);
                        let tabs = this.tabs.borrow();
                        for tab in tabs.iter() {
                            let tab_url = tab.logical_url();
                            let view_uri = tab.view().and_then(|v| v.uri());
                            if matches_media_tab(
                                tab.is_private,
                                is_private,
                                &tab_url,
                                view_uri.as_deref(),
                                url,
                                &logical_target,
                            ) {
                                tab.last_media_position.set(Some(pos));
                                *tab.last_media_url.borrow_mut() = url.to_string();
                                break;
                            }
                        }
                    }
                }

                if !crate::browser::mpris::should_publish_mpris(
                    is_private,
                    this.is_private_mode.get(),
                ) {
                    return;
                }
                if let Some(ref mpris) = *this.mpris_controller.borrow() {
                    let status = match event {
                        "play" | "timeupdate" => crate::browser::mpris::PlaybackStatus::Playing,
                        "pause" => crate::browser::mpris::PlaybackStatus::Paused,
                        _ => crate::browser::mpris::PlaybackStatus::Stopped,
                    };
                    let clean_url = crate::browser::mpris::sanitize_mpris_url(url);
                    mpris.update_playback(status, title, artist, &clean_url);
                }
            }
        },
    );
}

pub(crate) fn normalize_detected_page_lang(raw_lang: &str) -> Option<String> {
    let lang = crate::browser::translator::sanitize_lang_code(raw_lang, "");
    if crate::browser::translator::SUPPORTED_TARGET_LANGS
        .iter()
        .any(|(code, _)| *code == lang)
    {
        Some(lang)
    } else {
        None
    }
}

pub(crate) fn matches_media_tab(
    tab_is_private: bool,
    msg_is_private: bool,
    tab_logical: &str,
    tab_view_uri: Option<&str>,
    msg_url: &str,
    logical_target: &str,
) -> bool {
    if tab_is_private != msg_is_private {
        return false;
    }
    tab_logical == logical_target || tab_view_uri == Some(msg_url)
}

#[cfg(test)]
mod tests {
    use super::{matches_media_tab, normalize_detected_page_lang};

    #[test]
    fn detected_page_lang_is_sanitized_against_supported_targets() {
        assert_eq!(normalize_detected_page_lang("EN-us"), None);
        assert_eq!(normalize_detected_page_lang(" en ").as_deref(), Some("en"));
        assert_eq!(
            normalize_detected_page_lang("zh-Hans").as_deref(),
            Some("zh")
        );
        assert_eq!(normalize_detected_page_lang("RU").as_deref(), Some("ru"));
        assert_eq!(normalize_detected_page_lang("xx-bad"), None);
        assert_eq!(normalize_detected_page_lang(""), None);
    }

    #[test]
    fn media_tab_matching_isolates_private_mode_and_query_urls() {
        assert!(!matches_media_tab(
            false,
            true,
            "https://video.example/watch?v=1",
            Some("https://video.example/watch?v=1"),
            "https://video.example/watch?v=1",
            "https://video.example/watch?v=1",
        ));
        assert!(!matches_media_tab(
            false,
            false,
            "https://video.example/watch?v=public",
            Some("https://video.example/watch?v=public"),
            "https://video.example/watch?v=secret",
            "https://video.example/watch?v=secret",
        ));
        assert!(matches_media_tab(
            true,
            true,
            "https://video.example/watch?v=secret",
            Some("https://video.example/watch?v=secret"),
            "https://video.example/watch?v=secret",
            "https://video.example/watch?v=secret",
        ));
    }
}
