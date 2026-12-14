//! Background filter list auto-updater using `soup3::Session`.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gtk4::gio;
use gtk4::glib;
use soup::prelude::*;
use takeweb_privacy::filter_lists::{
    lists_subdir, read_lists_state, strip_scriptlet_rules, validate_filter_list_text,
    write_lists_state, FilterListId, FilterListsState, MAX_FILTER_LIST_BYTES,
};

pub const AUTO_UPDATE_INTERVAL_SECS: u64 = 48 * 3600;

pub fn adblock_cache_root() -> PathBuf {
    glib::user_cache_dir().join("takeweb").join("adblock")
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn should_auto_update(cache_root: &Path, auto_update_enabled: bool) -> bool {
    if !auto_update_enabled {
        return false;
    }
    let state = read_lists_state(cache_root);
    if state.last_updated_unix == 0 {
        return true;
    }
    now_unix_secs().saturating_sub(state.last_updated_unix) >= AUTO_UPDATE_INTERVAL_SECS
}

fn is_https_scheme(uri: Option<&glib::Uri>) -> bool {
    uri.is_some_and(|u| u.scheme().eq_ignore_ascii_case("https"))
}

async fn download_text(session: &soup::Session, url: &str) -> Result<String, String> {
    if !url
        .trim_start()
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    {
        return Err(format!("{url}: non-HTTPS source URL rejected"));
    }
    let msg = soup::Message::new("GET", url).map_err(|e| format!("{url}: {e}"))?;
    let cancellable = gio::Cancellable::new();
    let cancel_on_redirect = cancellable.clone();
    msg.connect_restarted(move |m| {
        if !is_https_scheme(m.uri().as_ref()) {
            cancel_on_redirect.cancel();
        }
    });
    let (tx, rx) = crate::browser::async_util::oneshot::channel();
    let cancel_clone = cancellable.clone();
    session.send_async(&msg, glib::Priority::LOW, Some(&cancel_clone), move |res| {
        let _ = tx.send(res);
    });
    let stream = rx
        .await
        .map_err(|_| format!("{url}: cancelled"))?
        .map_err(|e| format!("{url}: {e}"))?;
    if !is_https_scheme(msg.uri().as_ref()) {
        cancellable.cancel();
        return Err(format!("{url}: redirected to non-HTTPS URI"));
    }
    if msg.status() != soup::Status::Ok {
        return Err(format!("{url}: HTTP {:?}", msg.status()));
    }
    if let Some(headers) = msg.response_headers() {
        let cl = headers.content_length();
        if cl > MAX_FILTER_LIST_BYTES as i64 {
            cancellable.cancel();
            return Err(format!("{url}: Content-Length too large ({cl} bytes)"));
        }
    }

    let mut raw = Vec::new();
    loop {
        let (chunk_tx, chunk_rx) = crate::browser::async_util::oneshot::channel();
        stream.read_bytes_async(
            65_536,
            glib::Priority::LOW,
            Some(&cancellable),
            move |res| {
                let _ = chunk_tx.send(res);
            },
        );
        let chunk = chunk_rx
            .await
            .map_err(|_| format!("{url}: cancelled"))?
            .map_err(|e| format!("{url}: {e}"))?;
        if chunk.is_empty() {
            break;
        }
        if raw.len().saturating_add(chunk.len()) > MAX_FILTER_LIST_BYTES {
            cancellable.cancel();
            return Err(format!(
                "{url}: response exceeded {MAX_FILTER_LIST_BYTES} bytes"
            ));
        }
        raw.extend_from_slice(&chunk);
    }
    String::from_utf8(raw).map_err(|e| format!("{url}: invalid UTF-8: {e}"))
}

/// Downloads enabled filter lists into `<cache_root>/lists/<id>.txt`, validates them,
/// and updates `state.json`. Returns `true` if at least one list updated successfully.
pub async fn update_enabled_lists(
    cache_root: &Path,
    enabled_lists: &[FilterListId],
) -> Result<usize, String> {
    let lists_dir = lists_subdir(cache_root);
    let dir_to_create = lists_dir.clone();
    gio::spawn_blocking(move || std::fs::create_dir_all(&dir_to_create))
        .await
        .map_err(|e| format!("spawn_blocking failed: {e:?}"))?
        .map_err(|e| format!("Failed to create {}: {e}", lists_dir.display()))?;

    let session = soup::Session::new();
    session.set_timeout(30);
    session.set_user_agent(&format!("TakeWeb/{}", env!("CARGO_PKG_VERSION")));

    let mut updated_count = 0usize;
    let mut last_err = None;

    for &id in enabled_lists {
        let mut combined = String::new();
        let mut ok = true;
        for url in id.source_urls() {
            match download_text(&session, url).await {
                Ok(part) => {
                    if !combined.is_empty() {
                        combined.push('\n');
                    }
                    combined.push_str(&part);
                }
                Err(err) => {
                    log::debug!("adblock_updater: failed to fetch {}: {err}", id.as_str());
                    last_err = Some(err);
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let target = lists_dir.join(format!("{}.txt", id.as_str()));
        let tmp = lists_dir.join(format!("{}.txt.tmp.{}", id.as_str(), std::process::id()));
        let write_res = gio::spawn_blocking(move || -> Result<(), String> {
            let sanitized = strip_scriptlet_rules(&combined);
            validate_filter_list_text(&sanitized)?;
            std::fs::write(&tmp, sanitized.as_bytes())
                .map_err(|err| format!("write failed: {err}"))?;
            if let Err(err) = std::fs::rename(&tmp, &target) {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("rename failed: {err}"));
            }
            Ok(())
        })
        .await;
        match write_res {
            Ok(Ok(())) => updated_count += 1,
            Ok(Err(err)) => {
                log::warn!("adblock_updater: failed to store {}: {err}", id.as_str());
                last_err = Some(err);
            }
            Err(err) => {
                last_err = Some(format!("write task panicked: {err:?}"));
            }
        }
    }

    if updated_count > 0 {
        let cache_root_owned = cache_root.to_path_buf();
        let active_lists: Vec<String> = enabled_lists
            .iter()
            .map(|id| id.as_str().to_string())
            .collect();
        let _ = gio::spawn_blocking(move || {
            let prev = read_lists_state(&cache_root_owned);
            let new_state = FilterListsState {
                last_updated_unix: now_unix_secs(),
                rule_count: prev.rule_count,
                active_lists,
            };
            write_lists_state(&cache_root_owned, &new_state);
        })
        .await;
        Ok(updated_count)
    } else {
        Err(last_err.unwrap_or_else(|| "No filter lists could be updated".to_string()))
    }
}
