use super::schema::DEFAULT_FAVORITES;
use super::*;
use crate::storage::models::OmniboxItemType;
use rusqlite::Result;

#[test]
fn domain_zoom_persistence_lifecycle() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    assert_eq!(db.get_domain_zoom("example.com")?, None);

    db.set_domain_zoom("example.com", 1.25)?;
    assert_eq!(db.get_domain_zoom("example.com")?, Some(1.25));

    // Case-insensitivity check
    assert_eq!(db.get_domain_zoom("EXAMPLE.COM")?, Some(1.25));

    // Update zoom
    db.set_domain_zoom("example.com", 1.50)?;
    assert_eq!(db.get_domain_zoom("example.com")?, Some(1.50));

    // Different domain
    db.set_domain_zoom("rust-lang.org", 0.9)?;
    assert_eq!(db.get_domain_zoom("rust-lang.org")?, Some(0.9));
    assert_eq!(db.get_domain_zoom("example.com")?, Some(1.50));
    let all_zooms = db.get_all_domain_zooms()?;
    assert_eq!(all_zooms.get("example.com"), Some(&1.50));
    assert_eq!(all_zooms.get("rust-lang.org"), Some(&0.9));

    db.clear_domain_zoom()?;
    assert_eq!(db.get_domain_zoom("example.com")?, None);
    assert_eq!(db.get_domain_zoom("rust-lang.org")?, None);
    Ok(())
}

#[test]
fn app_settings_storage_and_update() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    assert_eq!(db.get_setting("theme")?, None);

    db.set_setting("theme", "light")?;
    assert_eq!(db.get_setting("theme")?, Some("light".to_string()));

    db.set_setting("theme", "dark")?;
    assert_eq!(db.get_setting("theme")?, Some("dark".to_string()));

    // Test gtk_theme_mode persistence
    assert_eq!(db.get_setting("gtk_theme_mode")?, None);
    db.set_setting("gtk_theme_mode", "takeweb")?;
    assert_eq!(
        db.get_setting("gtk_theme_mode")?,
        Some("takeweb".to_string())
    );
    db.set_setting("gtk_theme_mode", "system")?;
    assert_eq!(
        db.get_setting("gtk_theme_mode")?,
        Some("system".to_string())
    );
    Ok(())
}

#[test]
fn history_visits_are_merged_by_url() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    db.record_history_visit("Example Site", "https://example.com")?;
    db.record_history_visit("Example Site 2", "https://example.com")?;

    let history = db.get_recent_history(10)?;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].visit_count, 2);
    assert_eq!(history[0].title, "Example Site 2");
    Ok(())
}

#[test]
fn tracker_summary_counts_domains() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    db.record_tracker_blocked("google-analytics.com", "EasyPrivacy")?;
    db.record_tracker_blocked("facebook.net", "EasyPrivacy")?;
    db.record_tracker_blocked("facebook.net", "EasyPrivacy")?;

    let privacy = db.get_privacy_summary(7)?;
    assert_eq!(privacy.total_trackers_blocked, 3);
    assert_eq!(privacy.unique_trackers_count, 2);
    assert_eq!(privacy.top_blocked_domains[0].0, "facebook.net");

    let all_stats = db.get_all_tracker_stats()?;
    assert_eq!(all_stats.len(), 2);

    db.clear_tracker_stats()?;
    assert!(db.get_all_tracker_stats()?.is_empty());
    assert_eq!(db.get_privacy_summary(7)?.total_trackers_blocked, 0);
    Ok(())
}

#[test]
fn fingerprint_stats_lifecycle() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    db.seed_defaults_once()?;
    // Verify default seeding does NOT insert fake trackers or fake fingerprint data
    assert!(db.get_all_tracker_stats()?.is_empty());
    assert!(db.get_fingerprint_stats()?.is_empty());

    db.record_fingerprint_defended("canvas")?;
    db.record_fingerprint_defended_n("canvas", 4)?;
    db.record_fingerprint_defended_n("webgl", 3)?;

    let stats = db.get_fingerprint_stats()?;
    assert_eq!(stats.len(), 2);
    let canvas = stats.iter().find(|s| s.vector == "canvas").unwrap();
    assert_eq!(canvas.defended_count, 5);
    let webgl = stats.iter().find(|s| s.vector == "webgl").unwrap();
    assert_eq!(webgl.defended_count, 3);

    db.clear_tracker_stats()?;
    assert!(db.get_fingerprint_stats()?.is_empty());
    Ok(())
}

#[test]
fn bookmarks_crud_and_folder_filter() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    let apple = db.add_bookmark("Apple", "https://apple.com", Some(FAVORITES_FOLDER))?;
    db.add_bookmark("Rust", "https://rust-lang.org", None)?;

    assert_eq!(db.get_bookmarks(None)?.len(), 2);
    let favorites = db.get_bookmarks(Some(FAVORITES_FOLDER))?;
    assert_eq!(favorites.len(), 1);
    assert_eq!(favorites[0].id, apple);

    // Legacy Russian folder name queries map to favorites
    let legacy = db.get_bookmarks(Some(LEGACY_FAVORITES_FOLDER))?;
    assert_eq!(legacy.len(), 1);
    assert_eq!(legacy[0].id, apple);

    let same = db.add_bookmark(
        "Apple Inc.",
        "https://apple.com",
        Some(LEGACY_FAVORITES_FOLDER),
    )?;
    assert_eq!(same, apple);
    assert_eq!(db.get_bookmarks(None)?.len(), 2);

    assert!(db.is_bookmarked("https://apple.com")?);
    db.delete_bookmark(apple)?;
    assert!(!db.is_bookmarked("https://apple.com")?);
    db.delete_bookmark_by_url("https://rust-lang.org")?;
    assert!(db.get_bookmarks(None)?.is_empty());

    // Validate scheme allowlist: javascript:, data:, file: must be rejected
    assert!(db
        .add_bookmark("Evil", "javascript:alert(1)", None)
        .is_err());
    assert!(db
        .add_bookmark("Data", "data:text/html,test", None)
        .is_err());
    assert!(db.add_bookmark("File", "file:///etc/passwd", None).is_err());

    // Test delete_favorite_bookmark isolation
    let regular = db.add_bookmark("General", "https://general.org", None)?;
    let fav = db.add_bookmark("Fav", "https://favorite.org", Some(FAVORITES_FOLDER))?;
    let urls = db.get_all_bookmark_urls()?;
    assert!(urls.contains("https://general.org"));
    assert!(urls.contains("https://favorite.org"));
    assert_eq!(db.delete_favorite_bookmark(regular)?, 0);
    assert!(db.is_bookmarked("https://general.org")?);
    assert_eq!(db.delete_favorite_bookmark(fav)?, 1);
    assert!(!db.is_bookmarked("https://favorite.org")?);

    Ok(())
}

#[test]
fn reading_list_unread_filter_and_cleanup() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    let first = db.add_reading_item("A", "https://a.test/post", "a.test", Some("preview"))?;
    db.add_reading_item("B", "https://b.test/post", "b.test", None)?;
    assert_eq!(db.get_reading_list(false)?.len(), 2);

    db.mark_reading_item_read(first, true)?;
    let unread = db.get_reading_list(true)?;
    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0].domain, "b.test");

    db.mark_reading_item_read(first, false)?;
    assert_eq!(db.get_reading_list(true)?.len(), 2);

    let removed_path = db.delete_reading_item(first)?;
    assert_eq!(removed_path, None);
    assert_eq!(db.get_reading_list(false)?.len(), 1);

    let remaining = &db.get_reading_list(false)?[0];
    db.set_reading_item_offline_path(remaining.id, Some("/tmp/offline.mht"))?;
    let with_offline = &db.get_reading_list(false)?[0];
    assert_eq!(
        with_offline.offline_path.as_deref(),
        Some("/tmp/offline.mht")
    );

    let deleted = db.delete_reading_item(remaining.id)?;
    assert_eq!(deleted.as_deref(), Some("/tmp/offline.mht"));
    assert_eq!(db.get_reading_list(false)?.len(), 0);
    Ok(())
}

#[test]
fn tab_groups_store_ordered_tabs_and_cascade_on_delete() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    db.create_tab_group("work", "Работа", None, Some("blue"))?;
    db.create_tab_group("home", "Личное", Some("go-home-symbolic"), None)?;

    let tabs = vec![
        ("Docs".to_string(), "https://docs.rs".to_string(), true),
        ("Crates".to_string(), "https://crates.io".to_string(), false),
    ];
    db.save_group_tabs("work", &tabs)?;

    let stored = db.get_group_tabs("work")?;
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].url, "https://docs.rs");
    assert!(stored[0].is_pinned);
    assert_eq!(stored[1].position, 1);

    db.save_group_tabs("work", &tabs[1..])?;
    assert_eq!(db.get_group_tabs("work")?.len(), 1);
    let counts = db.get_tab_group_counts()?;
    assert_eq!(
        counts,
        vec![
            ("work".to_string(), "Работа".to_string(), 1),
            ("home".to_string(), "Личное".to_string(), 0),
        ]
    );

    let new_tab_id = db.add_tab_to_group("work", "GitHub", "https://github.com", false)?;
    let updated = db.get_group_tabs("work")?;
    assert_eq!(updated.len(), 2);
    assert_eq!(updated[1].title, "GitHub");
    assert_eq!(updated[1].url, "https://github.com");

    db.delete_tab_from_group(new_tab_id)?;
    assert_eq!(db.get_group_tabs("work")?.len(), 1);

    db.rename_tab_group("work", "Проекты")?;
    let groups = db.get_tab_groups()?;
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].name, "Проекты");

    db.delete_tab_group("work")?;
    assert!(db.get_group_tabs("work")?.is_empty());
    assert_eq!(db.get_tab_groups()?.len(), 1);
    Ok(())
}

#[test]
fn default_favorites_are_seeded_only_once() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    db.seed_defaults_once()?;
    let favorites = db.get_bookmarks(Some(FAVORITES_FOLDER))?;
    assert_eq!(favorites.len(), DEFAULT_FAVORITES.len());

    for bookmark in favorites {
        db.delete_bookmark(bookmark.id)?;
    }
    db.seed_defaults_once()?;
    assert!(db.get_bookmarks(Some(FAVORITES_FOLDER))?.is_empty());
    Ok(())
}

#[test]
fn omnibox_fts_search_finds_bookmarks_and_history() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    db.add_bookmark(
        "Rust Programming Language",
        "https://www.rust-lang.org",
        None,
    )?;
    db.add_bookmark(
        "GitHub Repository",
        "https://github.com/rust-lang/rust",
        None,
    )?;
    db.record_history_visit("Arch Linux Documentation", "https://wiki.archlinux.org")?;
    db.record_history_visit("Hacker News", "https://news.ycombinator.com")?;

    // 1. Search for "rust" should find both bookmark entries
    let results = db.search_omnibox("rust", 10)?;
    assert_eq!(results.len(), 2);
    assert!(results
        .iter()
        .all(|r| r.item_type == OmniboxItemType::Bookmark));

    // 2. Search for "arch" should find history entry
    let results = db.search_omnibox("arch", 10)?;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "Arch Linux Documentation");
    assert_eq!(results[0].item_type, OmniboxItemType::History);

    // 3. Search for "ycombinator" should find by partial URL
    let results = db.search_omnibox("ycombinator", 10)?;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "Hacker News");

    // 4. Empty query returns recent items
    let all = db.search_omnibox("", 10)?;
    assert_eq!(all.len(), 4);

    Ok(())
}

#[test]
fn omnibox_fts_sanitization_and_deduplication() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    // Same URL in both history and bookmark: bookmark should be prioritized
    db.record_history_visit("Old History Title", "https://example.com/item")?;
    db.add_bookmark("Starred Item Title", "https://example.com/item", None)?;

    let results = db.search_omnibox("item", 10)?;
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].title, "Starred Item Title");
    assert_eq!(results[0].item_type, OmniboxItemType::Bookmark);

    // Special characters should not crash FTS5
    let safe = db.search_omnibox("item: \"*() AND OR NOT", 10)?;
    assert_eq!(safe.len(), 1);

    Ok(())
}

#[test]
fn history_clear_and_search() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    db.record_history_visit("First Page", "https://first.org")?;
    db.record_history_visit("Second Page", "https://second.org")?;
    db.record_history_visit("Third Page", "https://third.org")?;

    let recent = db.get_recent_history(10)?;
    assert_eq!(recent.len(), 3);

    let search_res = db.search_history("second", 10)?;
    assert_eq!(search_res.len(), 1);
    assert_eq!(search_res[0].url, "https://second.org");

    db.clear_history()?;
    let after_clear = db.get_recent_history(10)?;
    assert!(after_clear.is_empty());

    let fts_after_clear = db.search_omnibox("first", 10)?;
    assert!(fts_after_clear.is_empty());

    // Verify bookmark update (upsert) & delete keep external-content FTS5 in sync with zero stale rows
    let bm_id = db.add_bookmark("Old Title", "https://fts-sync.example", None)?;
    assert_eq!(db.search_omnibox("Old", 10)?.len(), 1);
    let updated_id = db.add_bookmark("Renamed Alpha", "https://fts-sync.example", None)?;
    assert_eq!(updated_id, bm_id);
    assert!(db.search_omnibox("Old", 10)?.is_empty());
    assert_eq!(db.search_omnibox("Renamed", 10)?.len(), 1);
    db.delete_bookmark(bm_id)?;
    assert!(db.search_omnibox("Renamed", 10)?.is_empty());

    Ok(())
}

#[test]
fn site_permissions_lifecycle() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    let origin = "https://example.com";
    let perm = "camera";

    // 1. Initial state is None
    assert_eq!(db.get_site_permission(origin, perm)?, None);

    // 2. Set to allow
    db.set_site_permission(origin, perm, "allow")?;
    assert_eq!(
        db.get_site_permission(origin, perm)?,
        Some("allow".to_string())
    );

    // 3. Update to deny
    db.set_site_permission(origin, perm, "deny")?;
    assert_eq!(
        db.get_site_permission(origin, perm)?,
        Some("deny".to_string())
    );

    // 4. Add another permission
    db.set_site_permission(origin, "microphone", "allow")?;
    let all = db.get_all_site_permissions()?;
    assert_eq!(all.len(), 2);

    // 5. Delete specific permission
    db.delete_site_permission(origin, perm)?;
    assert_eq!(db.get_site_permission(origin, perm)?, None);
    assert_eq!(
        db.get_site_permission(origin, "microphone")?,
        Some("allow".to_string())
    );

    // 6. Clear all permissions
    db.clear_site_permissions()?;
    assert!(db.get_all_site_permissions()?.is_empty());

    Ok(())
}

#[test]
fn protection_exceptions_lifecycle() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    let domain = "deepseek.com";

    assert!(!db.is_protection_exception(domain)?);

    db.set_protection_exception(domain, true)?;
    assert!(db.is_protection_exception(domain)?);

    db.set_protection_exception(domain, false)?;
    assert!(!db.is_protection_exception(domain)?);

    // Granular per-site exception flags and subdomain matching
    db.set_site_privacy_exception("https://www.reddit.com/login", true, false)?;
    let exc = db
        .get_site_privacy_exception("old.reddit.com")?
        .expect("should match subdomain");
    assert_eq!(exc.domain, "reddit.com");
    assert!(exc.disable_adblock);
    assert!(!exc.disable_fingerprint);

    db.set_site_privacy_exception("reddit.com", false, true)?;
    let exc2 = db
        .get_site_privacy_exception("reddit.com")?
        .expect("should update");
    assert!(!exc2.disable_adblock);
    assert!(exc2.disable_fingerprint);

    db.set_site_privacy_exception("reddit.com", false, false)?;
    assert!(db.get_site_privacy_exception("reddit.com")?.is_none());

    // Bare TLDs and invalid domains without dot must be rejected
    assert!(!BrowserDatabase::is_valid_exception_domain("com"));
    assert!(!BrowserDatabase::is_valid_exception_domain("org"));
    assert!(!BrowserDatabase::is_valid_exception_domain("co.uk"));
    assert!(!BrowserDatabase::is_valid_exception_domain("localhost"));
    assert!(BrowserDatabase::is_valid_exception_domain("example.com"));
    assert!(BrowserDatabase::is_valid_exception_domain(
        "sub.example.co.uk"
    ));

    db.set_site_privacy_exception("com", true, true)?;
    assert!(db.get_site_privacy_exception("com")?.is_none());
    assert!(db.get_site_privacy_exception("google.com")?.is_none());

    // Normalization matches the browser's WHATWG host parsing and rejects non-host schemes.
    assert_eq!(
        BrowserDatabase::normalize_exception_domain("https://www.reddit.com/login"),
        "reddit.com"
    );
    assert_eq!(
        BrowserDatabase::normalize_exception_domain("*.REDDIT.com."),
        "reddit.com"
    );
    assert_eq!(
        BrowserDatabase::normalize_exception_domain("https://example.com\\@evil.com/"),
        "example.com"
    );
    assert_eq!(
        BrowserDatabase::normalize_exception_domain("javascript:alert(1)"),
        ""
    );
    assert_eq!(
        BrowserDatabase::normalize_exception_domain("https://münchen.de/"),
        "xn--mnchen-3ya.de"
    );

    Ok(())
}

#[test]
fn auto_translate_languages_lifecycle() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;
    assert!(db.get_auto_translate_languages()?.is_empty());
    assert_eq!(db.is_auto_translate_enabled("en"), None);

    db.set_auto_translate_language("en", Some("ru"))?;
    assert_eq!(db.is_auto_translate_enabled("en"), Some("ru".to_string()));
    assert_eq!(db.is_auto_translate_enabled("de"), None);

    db.set_auto_translate_language("de", Some("ru"))?;
    let all = db.get_auto_translate_languages()?;
    assert_eq!(all.len(), 2);
    assert_eq!(all.get("en").map(String::as_str), Some("ru"));
    assert_eq!(all.get("de").map(String::as_str), Some("ru"));

    db.set_auto_translate_language("en", None)?;
    assert_eq!(db.is_auto_translate_enabled("en"), None);
    assert_eq!(db.is_auto_translate_enabled("de"), Some("ru".to_string()));

    // Test global enable
    db.set_auto_translate_language("de", None)?;
    assert!(!db.is_any_auto_translate_enabled());

    db.set_setting("translate_auto_enabled", "true")?;
    assert!(db.is_any_auto_translate_enabled());
    assert_eq!(db.is_auto_translate_enabled("en"), Some("ru".to_string()));
    assert_eq!(db.is_auto_translate_enabled("fr"), Some("ru".to_string()));
    assert_eq!(db.is_auto_translate_enabled("ru"), None);

    Ok(())
}

#[test]
fn read_setting_readonly_works_without_schema_init() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("takeweb_db_test_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    let db_path = dir.join("readonly_check.db");
    {
        let db = BrowserDatabase::open(&db_path)?;
        db.set_setting("ui_language", "ru")?;
    }
    assert_eq!(
        BrowserDatabase::read_setting_readonly(&db_path, "ui_language")?,
        Some("ru".to_string())
    );
    assert_eq!(
        BrowserDatabase::read_setting_readonly(&db_path, "missing_key")?,
        None
    );
    assert!(BrowserDatabase::read_setting_readonly(dir.join("nope.db"), "k").is_err());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn deleted_default_site_exceptions_do_not_resurrect_on_reopen() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("takeweb_db_exc_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    let db_path = dir.join("exceptions_persist.db");
    {
        let db = BrowserDatabase::open(&db_path)?;
        db.seed_defaults_once()?;
        assert!(db
            .get_site_privacy_exception("accounts.google.com")?
            .is_some());
        // User explicitly deletes the seeded OAuth exception
        db.set_site_privacy_exception("accounts.google.com", false, false)?;
        assert!(db
            .get_site_privacy_exception("accounts.google.com")?
            .is_none());
    }
    // Reopen database (runs init_schema + seed_defaults_once again)
    {
        let db = BrowserDatabase::open(&db_path)?;
        db.seed_defaults_once()?;
        assert!(db
            .get_site_privacy_exception("accounts.google.com")?
            .is_none());
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn database_reorder_persists_across_bookmarks_reading_list_and_groups() -> Result<()> {
    let db = BrowserDatabase::in_memory()?;

    let f1 = db.add_bookmark("One", "https://one.example", Some(FAVORITES_FOLDER))?;
    let f2 = db.add_bookmark("Two", "https://two.example", Some(FAVORITES_FOLDER))?;
    let f3 = db.add_bookmark("Three", "https://three.example", Some(FAVORITES_FOLDER))?;
    let loose = db.add_bookmark("Loose", "https://loose.example", None)?;

    // reorder_favorite_bookmarks only updates Favorites, never touching loose bookmarks
    db.reorder_favorite_bookmarks(&[f3, f1, f2, loose])?;
    let favs = db.get_bookmarks(Some(FAVORITES_FOLDER))?;
    assert_eq!(
        favs.iter().map(|b| b.id).collect::<Vec<_>>(),
        vec![f3, f1, f2]
    );

    db.reorder_bookmarks(&[loose, f2, f3, f1])?;
    let all = db.get_bookmarks(None)?;
    assert_eq!(
        all.iter().map(|b| b.id).collect::<Vec<_>>(),
        vec![loose, f2, f3, f1]
    );

    let r1 = db.add_reading_item("R1", "https://r1.example", "r1.example", None)?;
    let r2 = db.add_reading_item("R2", "https://r2.example", "r2.example", None)?;
    let r3 = db.add_reading_item("R3", "https://r3.example", "r3.example", None)?;
    assert_eq!(
        db.get_reading_list(false)?
            .iter()
            .map(|i| i.id)
            .collect::<Vec<_>>(),
        vec![r3, r2, r1]
    );
    db.reorder_reading_list(&[r1, r3, r2])?;
    assert_eq!(
        db.get_reading_list(false)?
            .iter()
            .map(|i| i.id)
            .collect::<Vec<_>>(),
        vec![r1, r3, r2]
    );

    db.create_tab_group("g1", "Alpha", None, None)?;
    db.create_tab_group("g2", "Beta", None, None)?;
    db.create_tab_group("g3", "Gamma", None, None)?;
    db.reorder_tab_groups(&["g3".into(), "g1".into(), "g2".into()])?;
    assert_eq!(
        db.get_tab_groups()?
            .iter()
            .map(|g| g.id.as_str())
            .collect::<Vec<_>>(),
        vec!["g3", "g1", "g2"]
    );
    assert_eq!(
        db.get_tab_group_counts()?
            .iter()
            .map(|(id, _, _)| id.as_str())
            .collect::<Vec<_>>(),
        vec!["g3", "g1", "g2"]
    );

    Ok(())
}

fn unique_test_dir(label: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let id = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("takeweb_db_{label}_{}_{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create test dir");
    dir
}

#[test]
fn quick_check_backup_and_recovery_from_backup() -> Result<()> {
    let dir = unique_test_dir("recover_bak");
    let db_path = dir.join("browser.db");

    {
        let db = BrowserDatabase::open(&db_path)?;
        assert!(db.quick_check()?);
        db.add_bookmark("Saved", "https://example.org", Some(FAVORITES_FOLDER))?;
        assert!(db.backup_if_due(&db_path, 3)?);
        // Second call within 24h is a no-op
        assert!(!db.backup_if_due(&db_path, 3)?);
    }

    std::fs::write(&db_path, b"not a valid sqlite file").expect("corrupt db");

    let (recovered, outcome) = BrowserDatabase::open_with_recovery(&db_path);
    assert_eq!(outcome, DbStartupOutcome::RecoveredFromBackup);
    let db = recovered.expect("recovered db");
    let bms = db.get_bookmarks(Some(FAVORITES_FOLDER))?;
    assert!(bms.iter().any(|b| b.url == "https://example.org"));

    let quarantined = std::fs::read_dir(&dir)
        .expect("read dir")
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("browser.db.corrupt-")
        })
        .count();
    assert_eq!(quarantined, 1);

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn recovery_starts_fresh_without_backup_and_rotates_backups() -> Result<()> {
    let dir = unique_test_dir("fresh");
    let db_path = dir.join("browser.db");
    std::fs::write(&db_path, b"garbage bytes").expect("write corrupt");

    let (fresh, outcome) = BrowserDatabase::open_with_recovery(&db_path);
    assert_eq!(outcome, DbStartupOutcome::StartedFreshAfterCorruption);
    assert!(fresh.expect("fresh db").quick_check()?);

    let quarantined = std::fs::read_dir(&dir)
        .expect("read dir")
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("browser.db.corrupt-")
        })
        .count();
    assert_eq!(quarantined, 1);

    let backup_dir = dir.join("backups");
    std::fs::create_dir_all(&backup_dir).expect("mkdir backups");
    let old_time = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 3600);
    for i in 1..=4 {
        let p = backup_dir.join(format!("browser.db.bak-{i}"));
        std::fs::write(&p, b"old").expect("write old backup");
        let f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
        let _ = f.set_modified(old_time);
    }

    let db = BrowserDatabase::open(&db_path)?;
    assert!(db.backup_if_due(&db_path, 3)?);
    let kept: Vec<_> = std::fs::read_dir(&backup_dir)
        .expect("read backups")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("browser.db.bak-"))
        .collect();
    assert_eq!(kept.len(), 3);
    assert!(kept.iter().any(|n| !matches!(
        n.as_str(),
        "browser.db.bak-1" | "browser.db.bak-2" | "browser.db.bak-3" | "browser.db.bak-4"
    )));

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn v3_fixture_migrates_to_v4_preserving_data_and_defaults_seeded() -> Result<()> {
    let dir = unique_test_dir("v3_migrate");
    let db_path = dir.join("browser.db");
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/browser_v3.db");
    std::fs::copy(&fixture, &db_path).expect("copy v3 fixture");

    let db = BrowserDatabase::open(&db_path)?;
    db.seed_defaults_once()?;

    let user_ver: i64 = db.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    assert_eq!(user_ver, 4);
    assert_eq!(db.get_setting("defaults_seeded")?, Some("1".to_string()));
    assert_eq!(db.get_setting("theme")?, Some("dark".to_string()));

    let favs = db.get_bookmarks(Some(FAVORITES_FOLDER))?;
    assert_eq!(favs.len(), 3);
    assert!(favs.iter().any(|b| b.url == "https://rust-lang.org"));
    assert!(favs.iter().any(|b| b.url == "https://github.com"));
    assert!(favs.iter().any(|b| b.url == "https://example.org"));

    let history = db.get_recent_history(10)?;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].url, "https://kernel.org");

    let reading = db.get_reading_list(false)?;
    assert_eq!(reading.len(), 1);
    assert_eq!(reading[0].url, "https://lwn.net");

    let groups = db.get_tab_groups()?;
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].id, "g1");

    let exceptions = db.get_all_site_privacy_exceptions()?;
    assert!(exceptions.iter().any(|e| e.domain == "example.com"));

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn seed_defaults_once_does_not_reinsert_after_delete_and_preserves_legacy_bookmarks() -> Result<()>
{
    let dir = unique_test_dir("seed_once");
    let db_path = dir.join("browser.db");

    {
        let db = BrowserDatabase::open(&db_path)?;
        db.seed_defaults_once()?;
        assert_eq!(db.get_bookmarks(Some(FAVORITES_FOLDER))?.len(), 4);

        let all = db.get_bookmarks(Some(FAVORITES_FOLDER))?;
        db.delete_bookmark(all[0].id)?;

        // Insert a legacy non-HTTP bookmark directly to verify init_schema no longer deletes it
        db.conn.execute(
            "INSERT INTO bookmarks (title, url, folder, created_at, position) VALUES ('Legacy', 'about:blank', 'Other', 1, 99)",
            [],
        )?;
    }

    let reopened = BrowserDatabase::open(&db_path)?;
    reopened.seed_defaults_once()?;
    assert_eq!(reopened.get_bookmarks(Some(FAVORITES_FOLDER))?.len(), 3);
    let legacy_count: i64 = reopened.conn.query_row(
        "SELECT COUNT(*) FROM bookmarks WHERE url = 'about:blank'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(legacy_count, 1);

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn required_backup_bytes_accounts_for_vacuum_overhead() {
    let margin = 16 * 1024 * 1024;
    assert_eq!(required_backup_bytes(0), margin);
    assert_eq!(
        required_backup_bytes(10 * 1024 * 1024),
        20 * 1024 * 1024 + margin
    );
    assert_eq!(required_backup_bytes(u64::MAX), u64::MAX);
}

#[test]
fn restore_database_from_backup_validates_and_creates_pre_restore_copy() -> Result<()> {
    let dir = unique_test_dir("ui_restore");
    let db_path = dir.join("browser.db");
    let bad_backup = dir.join("corrupt.bak");
    std::fs::write(&bad_backup, b"not sqlite").expect("write bad backup");

    let foreign_db = dir.join("other.db");
    {
        let conn = Connection::open(&foreign_db)?;
        conn.execute_batch(
            "CREATE TABLE unrelated (id INTEGER PRIMARY KEY); PRAGMA user_version = 4;",
        )?;
    }

    {
        let db = BrowserDatabase::open(&db_path)?;
        db.add_bookmark(
            "Original",
            "https://original.example",
            Some(FAVORITES_FOLDER),
        )?;
        assert!(db.backup_if_due(&db_path, 3)?);
        db.add_bookmark("Later", "https://later.example", Some(FAVORITES_FOLDER))?;
    }

    // Corrupt and unrelated SQLite files must be rejected without touching live DB
    assert!(BrowserDatabase::stage_database_restore(&db_path, &bad_backup).is_err());
    assert!(BrowserDatabase::stage_database_restore(&db_path, &foreign_db).is_err());
    assert!(!BrowserDatabase::pending_restore_path(&db_path).exists());

    let backups = BrowserDatabase::list_available_backups(&db_path);
    assert_eq!(backups.len(), 1);
    let pending =
        BrowserDatabase::stage_database_restore(&db_path, &backups[0]).expect("stage valid backup");
    assert!(pending.exists());

    // Live DB remains untouched until next startup applies the staged restore
    {
        let live = BrowserDatabase::open(&db_path)?;
        assert!(live
            .get_bookmarks(Some(FAVORITES_FOLDER))?
            .iter()
            .any(|b| b.url == "https://later.example"));
    }

    let (restored_opt, outcome) = BrowserDatabase::open_with_recovery(&db_path);
    assert_eq!(outcome, DbStartupOutcome::Ok);
    let restored = restored_opt.expect("restored db");
    let bms = restored.get_bookmarks(Some(FAVORITES_FOLDER))?;
    assert!(bms.iter().any(|b| b.url == "https://original.example"));
    assert!(!bms.iter().any(|b| b.url == "https://later.example"));
    assert!(!pending.exists());
    let has_pre_restore = std::fs::read_dir(&dir)
        .expect("read dir")
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains(".pre-restore-"));
    assert!(has_pre_restore);

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[test]
fn clear_history_and_rotate_backups_scrubs_old_backups_and_preserves_bookmarks() -> Result<()> {
    let dir = unique_test_dir("clear_history_rotate");
    let db_path = dir.join("browser.db");
    let db = BrowserDatabase::open(&db_path)?;
    db.add_bookmark("KeepMe", "https://keep.example", Some(FAVORITES_FOLDER))?;
    db.record_history_visit("Secret", "https://secret.example/path")?;
    assert!(db.backup_if_due(&db_path, 3)?);

    let old_backups = BrowserDatabase::list_available_backups(&db_path);
    assert_eq!(old_backups.len(), 1);
    {
        let old_db = BrowserDatabase::open(&old_backups[0])?;
        assert_eq!(old_db.get_recent_history(10)?.len(), 1);
    }

    db.clear_history_and_rotate_backups(Some(&db_path))?;

    assert!(db.get_recent_history(10)?.is_empty());
    let new_backups = BrowserDatabase::list_available_backups(&db_path);
    assert_eq!(new_backups.len(), 1);
    {
        let fresh_backup = BrowserDatabase::open(&new_backups[0])?;
        assert!(fresh_backup.get_recent_history(10)?.is_empty());
        assert!(fresh_backup
            .get_bookmarks(Some(FAVORITES_FOLDER))?
            .iter()
            .any(|b| b.url == "https://keep.example"));
    }

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
