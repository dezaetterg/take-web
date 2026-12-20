//! Background filter list auto-updater using `soup3::Session`.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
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

pub(crate) fn compute_auto_update_delay_secs(seed: u64) -> u32 {
    180 + (seed % 121) as u32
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

pub(crate) fn remaining_filter_list_budget(consumed: usize) -> usize {
    MAX_FILTER_LIST_BYTES.saturating_sub(consumed)
}

pub(crate) fn unique_temp_list_path(lists_dir: &Path, id: &str) -> PathBuf {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    lists_dir.join(format!("{id}.txt.tmp.{}.{seq}", std::process::id()))
}

pub(crate) fn write_private_list_file_0600(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    file.flush()
}

async fn download_text(
    session: &soup::Session,
    url: &str,
    max_bytes: usize,
) -> Result<String, String> {
    if max_bytes == 0 {
        return Err(format!("{url}: filter list size budget exhausted"));
    }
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
        if cl > max_bytes as i64 {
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
        if raw.len().saturating_add(chunk.len()) > max_bytes {
            cancellable.cancel();
            return Err(format!("{url}: response exceeded {max_bytes} bytes"));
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
    gio::spawn_blocking(move || -> std::io::Result<()> {
        std::fs::create_dir_all(&dir_to_create)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ =
                std::fs::set_permissions(&dir_to_create, std::fs::Permissions::from_mode(0o700));
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("spawn_blocking failed: {e:?}"))?
    .map_err(|e| format!("Failed to create {}: {e}", lists_dir.display()))?;

    let session = soup::Session::new();
    session.set_timeout(30);
    session.set_user_agent(crate::browser::network::HARDENED_USER_AGENT);

    let mut updated_count = 0usize;
    let mut last_err = None;

    for &id in enabled_lists {
        let mut combined = String::new();
        let mut ok = true;
        for url in id.source_urls() {
            let extra_nl = usize::from(!combined.is_empty());
            let budget = remaining_filter_list_budget(combined.len().saturating_add(extra_nl));
            match download_text(&session, url, budget).await {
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
        let tmp = unique_temp_list_path(&lists_dir, id.as_str());
        let write_res = gio::spawn_blocking(move || -> Result<(), String> {
            let sanitized = strip_scriptlet_rules(&combined);
            validate_filter_list_text(&sanitized)?;
            write_private_list_file_0600(&tmp, sanitized.as_bytes())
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
        let all_succeeded = updated_count == enabled_lists.len();
        let _ = gio::spawn_blocking(move || {
            let prev = read_lists_state(&cache_root_owned);
            let new_state = FilterListsState {
                last_updated_unix: if all_succeeded {
                    now_unix_secs()
                } else {
                    prev.last_updated_unix
                },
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

#[cfg(test)]
mod tests {
    use super::{
        compute_auto_update_delay_secs, remaining_filter_list_budget, unique_temp_list_path,
        write_private_list_file_0600,
    };
    use takeweb_privacy::filter_lists::MAX_FILTER_LIST_BYTES;

    #[test]
    fn auto_update_delay_stays_within_3_to_5_minutes() {
        assert_eq!(compute_auto_update_delay_secs(0), 180);
        assert_eq!(compute_auto_update_delay_secs(120), 300);
        assert_eq!(compute_auto_update_delay_secs(121), 180);
        for seed in [1u64, 42, 999, u64::MAX] {
            let d = compute_auto_update_delay_secs(seed);
            assert!((180..=300).contains(&d));
        }
    }

    #[test]
    fn adblock_updater_budget_and_atomic_0600_write() {
        assert_eq!(remaining_filter_list_budget(0), MAX_FILTER_LIST_BYTES);
        assert_eq!(
            remaining_filter_list_budget(1024),
            MAX_FILTER_LIST_BYTES - 1024
        );
        assert_eq!(remaining_filter_list_budget(MAX_FILTER_LIST_BYTES + 100), 0);

        let dir = std::env::temp_dir().join(format!("takeweb_ab_upd_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let p1 = unique_temp_list_path(&dir, "easylist");
        let p2 = unique_temp_list_path(&dir, "easylist");
        assert_ne!(p1, p2);
        write_private_list_file_0600(&p1, b"||ads.example^\n").expect("atomic write");
        assert!(write_private_list_file_0600(&p1, b"overwrite").is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p1).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
