//! JSON payloads pushed into the internal pages. They only depend on a
//! `BrowserDatabase`, so they can be built on the background DB thread.

use serde_json::{json, Value};

use super::database::{BrowserDatabase, FAVORITES_FOLDER};

pub fn start_page_payload(db: &BrowserDatabase) -> Value {
    let tracker_count = db
        .get_privacy_summary(7)
        .map(|summary| summary.total_trackers_blocked)
        .unwrap_or_else(|err| {
            log::warn!("cannot read tracker stats: {err}");
            0
        });

    let fingerprint_count: u64 = db
        .get_fingerprint_stats()
        .map(|stats| stats.iter().map(|s| s.defended_count).sum())
        .unwrap_or(0);

    let reading_items: Vec<Value> = db
        .get_reading_list(true)
        .unwrap_or_default()
        .into_iter()
        .map(|item| {
            json!({
                "id": item.id,
                "title": item.title,
                "preview_text": item.preview_text,
                "domain": item.domain,
                "url": item.url,
            })
        })
        .collect();
    let reading_item = reading_items.first().cloned();

    let favorites: Vec<Value> = db
        .get_bookmarks(Some(FAVORITES_FOLDER))
        .unwrap_or_else(|err| {
            log::warn!("cannot read favorites: {err}");
            Vec::new()
        })
        .into_iter()
        .map(|b| {
            let domain = crate::browser::favicon::FaviconManager::extract_domain(&b.url);
            let favicon_url = crate::browser::favicon::FaviconManager::global()
                .cached_file_path(&domain)
                .and_then(|p| std::fs::metadata(&p).ok())
                .filter(|m| m.len() > 0)
                .map(|m| {
                    let v = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    format!("take://favicon/{domain}.png?v={v}")
                });
            json!({
                "id": b.id,
                "title": b.title,
                "url": b.url,
                "domain": domain,
                "favicon_url": favicon_url,
            })
        })
        .collect();

    json!({
        "tracker_count": tracker_count,
        "fingerprint_count": fingerprint_count,
        "total_privacy_defended": tracker_count + fingerprint_count,
        "reading_item": reading_item,
        "reading_items": reading_items,
        "favorites": favorites,
    })
}

pub fn trackers_page_payload(db: &BrowserDatabase) -> Value {
    let summary_7d = db.get_privacy_summary(7).unwrap_or_default();
    let summary_all = db.get_privacy_summary(36500).unwrap_or_default();
    let all_stats = db.get_all_tracker_stats().unwrap_or_default();

    let mut top_trackers: Vec<Value> = summary_7d
        .top_blocked_domains
        .iter()
        .map(|(domain, count)| json!({ "domain": domain, "count": count }))
        .collect();

    if top_trackers.is_empty() {
        top_trackers = summary_all
            .top_blocked_domains
            .iter()
            .map(|(domain, count)| json!({ "domain": domain, "count": count }))
            .collect();
    }

    let stats_list: Vec<Value> = all_stats
        .iter()
        .map(|s| {
            json!({
                "domain": s.domain,
                "rule": s.tracker_rule,
                "blocked_count": s.blocked_count,
                "last_blocked_at": s.last_blocked_at,
            })
        })
        .collect();

    let fp_stats = db.get_fingerprint_stats().unwrap_or_default();
    let total_fingerprint_defended: u64 = fp_stats.iter().map(|s| s.defended_count).sum();
    let mut fp_map = serde_json::Map::new();
    for s in &fp_stats {
        fp_map.insert(s.vector.clone(), json!(s.defended_count));
    }

    json!({
        "total_blocked_7d": summary_7d.total_trackers_blocked,
        "total_blocked_all": summary_all.total_trackers_blocked,
        "unique_trackers": all_stats.len(),
        "top_trackers": top_trackers,
        "all_stats": stats_list,
        "fingerprint_stats": Value::Object(fp_map),
        "fingerprint_total": total_fingerprint_defended,
    })
}

pub fn settings_page_payload(db: &BrowserDatabase) -> Value {
    let settings = db.get_all_settings().unwrap_or_default();
    let mut val = json!(settings);
    if let Some(map) = val.as_object_mut() {
        let installed = crate::browser::translator::list_installed_models();
        let models_json: Vec<Value> = installed
            .into_iter()
            .map(|m| {
                json!({
                    "pair": m.pair,
                    "source_lang": m.source_lang,
                    "target_lang": m.target_lang,
                    "size_bytes": m.size_bytes,
                    "size_formatted": crate::browser::translator::format_bytes(m.size_bytes),
                })
            })
            .collect();
        map.insert("bergamot_models".to_string(), Value::Array(models_json));
        map.insert(
            "bergamot_total_size".to_string(),
            Value::String(crate::browser::translator::format_bytes(
                crate::browser::translator::total_installed_bytes(),
            )),
        );
        let exceptions_json: Vec<Value> = db
            .get_all_site_privacy_exceptions()
            .unwrap_or_default()
            .into_iter()
            .map(|e| {
                json!({
                    "domain": e.domain,
                    "disable_adblock": e.disable_adblock,
                    "disable_fingerprint": e.disable_fingerprint,
                })
            })
            .collect();
        map.insert(
            "site_privacy_exceptions".to_string(),
            Value::Array(exceptions_json),
        );
        if !map.contains_key("graphics_backend") {
            map.insert(
                "graphics_backend".to_string(),
                Value::String("auto".to_string()),
            );
        }
    }
    val
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payloads_reflect_database_contents() {
        let db = BrowserDatabase::in_memory().unwrap();
        db.record_tracker_blocked_n("ads.example", "ads", 3)
            .unwrap();
        db.record_fingerprint_defended_n("canvas", 5).unwrap();
        db.record_fingerprint_defended_n("webgl", 2).unwrap();

        let start = start_page_payload(&db);
        assert_eq!(start["tracker_count"], 3);
        assert_eq!(start["fingerprint_count"], 7);
        assert_eq!(start["total_privacy_defended"], 10);
        assert!(start["favorites"].is_array());

        let trackers = trackers_page_payload(&db);
        assert_eq!(trackers["total_blocked_all"], 3);
        assert_eq!(trackers["unique_trackers"], 1);
        assert_eq!(trackers["fingerprint_total"], 7);
        assert_eq!(trackers["fingerprint_stats"]["canvas"], 5);
        assert_eq!(trackers["fingerprint_stats"]["webgl"], 2);

        let settings_default = settings_page_payload(&db);
        assert_eq!(settings_default["graphics_backend"], "auto");

        db.set_setting("graphics_backend", "wayland").unwrap();
        let settings_wayland = settings_page_payload(&db);
        assert_eq!(settings_wayland["graphics_backend"], "wayland");
    }
}
