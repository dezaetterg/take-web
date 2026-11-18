use rusqlite::{params, Connection, OptionalExtension, Result};
use std::path::Path;

#[cfg(test)]
use super::super::models::SitePermissionEntry;
use super::super::models::SitePrivacyException;
use super::BrowserDatabase;

impl BrowserDatabase {
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value FROM app_settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
    }

    /// Reads a single setting without opening a read-write connection or running `init_schema`.
    /// Intended for fast early startup checks (e.g. UI language before GTK initialization).
    pub fn read_setting_readonly<P: AsRef<Path>>(path: P, key: &str) -> Result<Option<String>> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
    }

    pub fn get_all_settings(&self) -> Result<std::collections::HashMap<String, String>> {
        let mut stmt = self.conn.prepare("SELECT key, value FROM app_settings")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map = std::collections::HashMap::new();
        for r in rows {
            let (k, v) = r?;
            map.insert(k, v);
        }
        Ok(map)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            r#"
            INSERT INTO app_settings (key, value)
            VALUES (?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value = excluded.value
            "#,
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_auto_translate_languages(
        &self,
    ) -> Result<std::collections::HashMap<String, String>> {
        if let Some(json_str) = self.get_setting("translate_auto_languages")? {
            if let Ok(map) =
                serde_json::from_str::<std::collections::HashMap<String, String>>(&json_str)
            {
                return Ok(map);
            }
        }
        Ok(std::collections::HashMap::new())
    }

    #[cfg(test)]
    pub fn is_auto_translate_enabled(&self, source_lang: &str) -> Option<String> {
        let global_enabled = self
            .get_setting("translate_auto_enabled")
            .ok()
            .flatten()
            .map(|v| v == "true")
            .unwrap_or(false);

        let target_lang = self
            .get_setting("translate_auto_target_lang")
            .ok()
            .flatten()
            .unwrap_or_else(|| "ru".to_string());

        if global_enabled && source_lang != target_lang {
            return Some(target_lang);
        }

        let map = self.get_auto_translate_languages().ok()?;
        if let Some(target) = map.get(source_lang) {
            if source_lang != target {
                return Some(target.clone());
            }
        }
        if let Some(target) = map.get("auto") {
            if source_lang != target {
                return Some(target.clone());
            }
        }

        None
    }

    #[cfg(test)]
    pub fn is_any_auto_translate_enabled(&self) -> bool {
        if let Ok(Some(v)) = self.get_setting("translate_auto_enabled") {
            if v == "true" {
                return true;
            }
        }
        if let Ok(map) = self.get_auto_translate_languages() {
            if !map.is_empty() {
                return true;
            }
        }
        false
    }

    pub fn set_auto_translate_language(
        &self,
        source_lang: &str,
        target_lang: Option<&str>,
    ) -> Result<()> {
        let mut map = self.get_auto_translate_languages().unwrap_or_default();
        if let Some(tgt) = target_lang {
            map.insert(source_lang.to_string(), tgt.to_string());
        } else {
            map.remove(source_lang);
        }
        let json_str = serde_json::to_string(&map).unwrap_or_else(|_| "{}".to_string());
        self.set_setting("translate_auto_languages", &json_str)?;
        Ok(())
    }

    pub fn get_site_permission(&self, origin: &str, perm_type: &str) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT state FROM site_permissions WHERE origin = ?1 AND permission_type = ?2",
                params![origin, perm_type],
                |row| row.get(0),
            )
            .optional()
    }

    pub fn set_site_permission(&self, origin: &str, perm_type: &str, state: &str) -> Result<()> {
        let now = Self::now_ts();
        self.conn.execute(
            r#"
            INSERT INTO site_permissions (origin, permission_type, state, updated_at)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(origin, permission_type) DO UPDATE SET
                state = excluded.state,
                updated_at = excluded.updated_at
            "#,
            params![origin, perm_type, state, now],
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub fn delete_site_permission(&self, origin: &str, perm_type: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM site_permissions WHERE origin = ?1 AND permission_type = ?2",
            params![origin, perm_type],
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub fn get_all_site_permissions(&self) -> Result<Vec<SitePermissionEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT origin, permission_type, state, updated_at FROM site_permissions ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(SitePermissionEntry {
                origin: row.get(0)?,
                permission_type: row.get(1)?,
                state: row.get(2)?,
                updated_at: row.get(3)?,
            })
        })?;
        let mut entries = Vec::new();
        for r in rows {
            entries.push(r?);
        }
        Ok(entries)
    }

    pub fn clear_site_permissions(&self) -> Result<()> {
        self.conn.execute("DELETE FROM site_permissions", [])?;
        Ok(())
    }

    pub fn normalize_exception_domain(input: &str) -> String {
        let mut s = input.trim().to_ascii_lowercase();
        if s.contains("://") {
            if let Ok(parsed) = url::Url::parse(&s) {
                if let Some(host) = parsed.host_str() {
                    s = host.to_ascii_lowercase();
                }
            }
        }
        if let Some(idx) = s.find('/') {
            s.truncate(idx);
        }
        if let Some(idx) = s.find(':') {
            s.truncate(idx);
        }
        let s = s
            .trim_start_matches("*.")
            .trim_start_matches('.')
            .trim_start_matches("www.")
            .trim_end_matches('.');
        s.chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
            .collect()
    }

    /// Validates that an exception domain is at least a registrable domain with a valid TLD (domain.tld).
    /// Forbids adding bare top-level domains like "com" or "org", which would disable protection globally (M6).
    pub fn is_valid_exception_domain(norm: &str) -> bool {
        if !norm.contains('.') {
            return false;
        }
        let parts: Vec<&str> = norm.split('.').collect();
        if parts.len() < 2 {
            return false;
        }
        for part in &parts {
            if part.is_empty() || part.starts_with('-') || part.ends_with('-') {
                return false;
            }
        }
        let tld = parts.last().unwrap();
        if tld.len() < 2 || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
            return false;
        }
        // Known multi-part TLD suffixes alone (like co.uk) without a domain prefix must be rejected
        const KNOWN_SECOND_LEVEL_TLDS: &[&str] = &[
            "co.uk", "org.uk", "gov.uk", "ac.uk", "com.au", "net.au", "org.au", "co.nz", "co.jp",
            "com.br", "co.za", "com.tr", "co.in", "com.mx", "com.ru", "net.ru", "org.ru",
        ];
        !KNOWN_SECOND_LEVEL_TLDS.contains(&norm)
    }

    pub fn get_all_site_privacy_exceptions(&self) -> Result<Vec<SitePrivacyException>> {
        let mut stmt = self.conn.prepare(
            "SELECT domain, disable_adblock, disable_fingerprint, created_at FROM protection_exceptions ORDER BY domain ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(SitePrivacyException {
                domain: row.get(0)?,
                disable_adblock: row.get::<_, i64>(1).unwrap_or(1) != 0,
                disable_fingerprint: row.get::<_, i64>(2).unwrap_or(1) != 0,
                created_at: row.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn get_site_privacy_exception(&self, domain: &str) -> Result<Option<SitePrivacyException>> {
        let norm = Self::normalize_exception_domain(domain);
        if norm.is_empty() {
            return Ok(None);
        }
        let all = self.get_all_site_privacy_exceptions()?;
        for entry in all {
            let entry_norm = Self::normalize_exception_domain(&entry.domain);
            if !entry_norm.is_empty()
                && (norm == entry_norm || norm.ends_with(&format!(".{entry_norm}")))
            {
                return Ok(Some(SitePrivacyException {
                    domain: entry_norm,
                    disable_adblock: entry.disable_adblock,
                    disable_fingerprint: entry.disable_fingerprint,
                    created_at: entry.created_at,
                }));
            }
        }
        Ok(None)
    }

    pub fn set_site_privacy_exception(
        &self,
        domain: &str,
        disable_adblock: bool,
        disable_fingerprint: bool,
    ) -> Result<()> {
        let norm = Self::normalize_exception_domain(domain);
        if norm.is_empty() || !Self::is_valid_exception_domain(&norm) {
            log::warn!("SECURITY: Rejected invalid exception domain without valid domain.tld: {domain} (normalized: {norm})");
            return Ok(());
        }
        let raw_trimmed = domain.trim().to_ascii_lowercase();
        if !disable_adblock && !disable_fingerprint {
            self.conn.execute(
                "DELETE FROM protection_exceptions WHERE domain = ?1 OR domain = ?2",
                params![norm, raw_trimmed],
            )?;
        } else {
            let now = Self::now_ts();
            if raw_trimmed != norm {
                let _ = self.conn.execute(
                    "DELETE FROM protection_exceptions WHERE domain = ?1",
                    params![raw_trimmed],
                );
            }
            self.conn.execute(
                r#"
                INSERT INTO protection_exceptions (domain, created_at, disable_adblock, disable_fingerprint)
                VALUES (?1, ?2, ?3, ?4)
                ON CONFLICT(domain) DO UPDATE SET
                    disable_adblock = excluded.disable_adblock,
                    disable_fingerprint = excluded.disable_fingerprint
                "#,
                params![
                    norm,
                    now,
                    i64::from(disable_adblock),
                    i64::from(disable_fingerprint)
                ],
            )?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn is_protection_exception(&self, domain: &str) -> Result<bool> {
        Ok(self
            .get_site_privacy_exception(domain)?
            .map(|e| e.disable_adblock || e.disable_fingerprint)
            .unwrap_or(false))
    }

    #[cfg(test)]
    pub fn set_protection_exception(&self, domain: &str, is_exception: bool) -> Result<()> {
        self.set_site_privacy_exception(domain, is_exception, is_exception)
    }

    pub fn set_domain_zoom(&self, domain: &str, zoom: f64) -> Result<()> {
        let domain_lower = domain.trim().to_lowercase();
        self.conn.execute(
            "INSERT INTO domain_zoom (domain, zoom) VALUES (?1, ?2)
             ON CONFLICT(domain) DO UPDATE SET zoom = excluded.zoom",
            params![domain_lower, zoom],
        )?;
        Ok(())
    }

    pub fn get_all_domain_zooms(&self) -> Result<std::collections::HashMap<String, f64>> {
        let mut stmt = self.conn.prepare("SELECT domain, zoom FROM domain_zoom")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })?;
        let mut map = std::collections::HashMap::new();
        for row in rows {
            let (domain, zoom) = row?;
            map.insert(domain, zoom);
        }
        Ok(map)
    }

    #[cfg(test)]
    pub fn get_domain_zoom(&self, domain: &str) -> Result<Option<f64>> {
        let domain_lower = domain.trim().to_lowercase();
        let mut stmt = self
            .conn
            .prepare("SELECT zoom FROM domain_zoom WHERE domain = ?1")?;
        let mut rows = stmt.query(params![domain_lower])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }

    #[cfg(test)]
    pub fn clear_domain_zoom(&self) -> Result<()> {
        self.conn.execute("DELETE FROM domain_zoom", [])?;
        Ok(())
    }
}
