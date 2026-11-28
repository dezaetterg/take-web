use std::cell::RefCell;
use std::rc::Rc;
use takeweb_privacy::adblock_engine::AdblockEngine;
use takeweb_privacy::filter_lists::{
    compute_engine_cache_key, count_rule_lines, lists_subdir, load_effective_list_text,
    read_lists_state, write_lists_state, FilterListId, FilterListsState,
};
use webkit6::prelude::*;
use webkit6::{UserContentFilter, UserContentFilterStore, UserContentManager};

use super::BrowserEngine;

#[derive(Clone)]
pub(super) struct FilterTarget {
    pub(super) slot: Rc<RefCell<Option<UserContentFilter>>>,
    pub(super) ucms: Vec<UserContentManager>,
    pub(super) adblock_on: bool,
    pub(super) pending: Rc<std::cell::Cell<usize>>,
}

impl FilterTarget {
    pub(super) fn attach(&self, filter: UserContentFilter) {
        if let Some(old_filter) = self.slot.borrow().as_ref() {
            for ucm in &self.ucms {
                ucm.remove_filter(old_filter);
            }
        }
        if self.adblock_on {
            for ucm in &self.ucms {
                ucm.add_filter(&filter);
            }
        }
        *self.slot.borrow_mut() = Some(filter);
    }
}

impl BrowserEngine {
    fn hash_fnv_pair(h1: &mut u64, h2: &mut u64, bytes: &[u8]) {
        for &b in bytes {
            *h1 ^= u64::from(b);
            *h1 = h1.wrapping_mul(0x100000001b3);
            *h2 = h2.wrapping_add(u64::from(b)).rotate_left(13);
            *h2 = h2.wrapping_mul(0xbf58476d1ce4e5b9);
        }
    }

    #[cfg(test)]
    pub(super) fn content_filter_signature(data: &[u8]) -> String {
        Self::content_filter_signature_with_exceptions(data, &[])
    }

    pub(super) fn content_filter_signature_with_exceptions(
        data: &[u8],
        exceptions: &[String],
    ) -> String {
        let mut h1: u64 = 0xcbf29ce484222325;
        let mut h2: u64 = 0x9e3779b97f4a7c15;
        Self::hash_fnv_pair(&mut h1, &mut h2, data);
        if exceptions.is_empty() {
            return format!("{h1:016x}-{h2:016x}-{}", data.len());
        }
        Self::hash_fnv_pair(&mut h1, &mut h2, b"\0");
        let mut extra_len = 0usize;
        for domain in exceptions {
            Self::hash_fnv_pair(&mut h1, &mut h2, domain.as_bytes());
            Self::hash_fnv_pair(&mut h1, &mut h2, b"\0");
            extra_len += domain.len() + 1;
        }
        format!("{h1:016x}-{h2:016x}-{}-{extra_len}", data.len())
    }

    pub(super) fn normalized_adblock_domains(domains: &[String]) -> Vec<String> {
        let mut out: Vec<String> = domains
            .iter()
            .map(|d| crate::storage::database::BrowserDatabase::normalize_exception_domain(d))
            .filter(|d| !d.is_empty() && d.is_ascii())
            .collect();
        out.sort();
        out.dedup();
        out
    }

    pub(super) fn build_content_filter_bytes(
        embedded_default_rules: &'static str,
        exception_domains: &[String],
    ) -> glib::Bytes {
        if exception_domains.is_empty() {
            return glib::Bytes::from_static(embedded_default_rules.as_bytes());
        }
        if let Ok(mut arr) = serde_json::from_str::<Vec<serde_json::Value>>(embedded_default_rules)
        {
            let if_domain: Vec<String> =
                exception_domains.iter().map(|d| format!("*{d}")).collect();
            arr.push(serde_json::json!({
                "trigger": {
                    "url-filter": ".*",
                    "if-domain": if_domain
                },
                "action": {
                    "type": "ignore-previous-rules"
                }
            }));
            if let Ok(serialized) = serde_json::to_vec(&arr) {
                return glib::Bytes::from_owned(serialized);
            }
        }
        glib::Bytes::from_static(embedded_default_rules.as_bytes())
    }

    pub(super) fn save_and_attach_filter<F: FnOnce() + 'static>(
        store: &UserContentFilterStore,
        rules_bytes: &glib::Bytes,
        sig_path: std::path::PathBuf,
        rules_sig: String,
        cancellable: &gio::Cancellable,
        target: FilterTarget,
        on_done: Option<F>,
    ) {
        target.pending.set(target.pending.get() + 1);
        store.save(
            "take_default_filters",
            rules_bytes,
            Some(cancellable),
            move |result| {
                target.pending.set(target.pending.get().saturating_sub(1));
                match result {
                    Ok(filter) => {
                        let _ = std::fs::write(&sig_path, &rules_sig);
                        target.attach(filter);
                        log::info!("Compiled and loaded WebKit content blocker rules");
                    }
                    Err(err) => {
                        log::warn!("Could not compile WebKit content blocker rules: {err}");
                    }
                }
                if let Some(done) = on_done {
                    done();
                }
            },
        );
    }

    pub fn initialize_adblock_engine(&self) {
        let enabled_lists = self.enabled_filter_lists.borrow().clone();
        if !self.adblock_enabled.get() || enabled_lists.is_empty() {
            *self.adblock_engine.write().unwrap() = None;
            *self.adblock_dat_path.borrow_mut() = None;
            self.adblock_rule_count.set(0);
            self.adblock_dat_version
                .set(self.adblock_dat_version.get() + 1);
            self.broadcast_extension_config();
            return;
        }

        let cache_dir = self.adblock_cache_dir.clone();
        let lists_dir = lists_subdir(&cache_dir);
        let lists_dir_opt = lists_dir.exists().then_some(lists_dir.as_path());

        // Fast-path: check if precompiled split `.dat` files (`-cosmetic.dat` + `-network.dat`) exist
        let mut loaded_texts: Vec<(FilterListId, String)> = Vec::with_capacity(enabled_lists.len());
        for &id in &enabled_lists {
            if let Ok(text) = load_effective_list_text(id, lists_dir_opt) {
                loaded_texts.push((id, text));
            }
        }
        if !loaded_texts.is_empty() {
            let refs: Vec<(FilterListId, &str)> = loaded_texts
                .iter()
                .map(|(id, s)| (*id, s.as_str()))
                .collect();
            let key = compute_engine_cache_key(&refs);
            let cosmetic_dat = cache_dir.join(format!("engine-{key}-cosmetic.dat"));
            let network_dat = cache_dir.join(format!("engine-{key}-network.dat"));
            let count_path = cache_dir.join(format!("engine-{key}.count"));
            if cosmetic_dat.exists() && network_dat.exists() {
                if let Ok(mut eng) = AdblockEngine::from_dat_file(&cosmetic_dat) {
                    let rule_count = std::fs::read_to_string(&count_path)
                        .ok()
                        .and_then(|s| s.trim().parse::<usize>().ok())
                        .unwrap_or_else(|| refs.iter().map(|(_, t)| count_rule_lines(t)).sum());
                    eng.rule_count = rule_count;
                    *self.adblock_engine.write().unwrap() = Some(eng);
                    *self.adblock_dat_path.borrow_mut() =
                        Some(network_dat.to_string_lossy().into_owned());
                    self.adblock_rule_count.set(rule_count);
                    self.adblock_dat_version
                        .set(self.adblock_dat_version.get() + 1);
                    self.broadcast_extension_config();
                    log::info!("adblock: loaded precompiled split engine ({rule_count} rules)");
                    return;
                }
            }
        }

        // Cold cache miss: compile off-thread so startup stays non-blocking
        self.reload_adblock_engine_async(None::<fn()>);
    }

    pub fn reload_adblock_engine_async<F: FnOnce() + 'static>(&self, on_done: Option<F>) {
        let enabled_lists = self.enabled_filter_lists.borrow().clone();
        if !self.adblock_enabled.get() || enabled_lists.is_empty() {
            *self.adblock_engine.write().unwrap() = None;
            *self.adblock_dat_path.borrow_mut() = None;
            self.adblock_rule_count.set(0);
            self.adblock_dat_version
                .set(self.adblock_dat_version.get() + 1);
            self.broadcast_extension_config();
            if let Some(done) = on_done {
                done();
            }
            return;
        }

        let cache_dir = self.adblock_cache_dir.clone();
        let ctx = self.shared_extension_ctx();
        let (tx, rx) = crate::browser::async_util::oneshot::channel();
        std::thread::spawn(move || {
            let lists_dir = lists_subdir(&cache_dir);
            let lists_opt = lists_dir.exists().then_some(lists_dir.as_path());
            let res = AdblockEngine::load_or_compile_split(&cache_dir, lists_opt, &enabled_lists);
            if let Ok((_, _, count)) = &res {
                let prev = read_lists_state(&cache_dir);
                write_lists_state(
                    &cache_dir,
                    &FilterListsState {
                        last_updated_unix: prev.last_updated_unix,
                        rule_count: *count,
                        active_lists: enabled_lists
                            .iter()
                            .map(|id| id.as_str().to_string())
                            .collect(),
                    },
                );
            }
            let _ = tx.send(res);
        });

        glib::spawn_future_local(async move {
            if let Ok(Ok((eng, network_dat_path, rule_count))) = rx.await {
                *ctx.adblock_engine.write().unwrap() = Some(eng);
                *ctx.adblock_dat_path.borrow_mut() =
                    Some(network_dat_path.to_string_lossy().into_owned());
                ctx.adblock_rule_count.set(rule_count);
                ctx.adblock_dat_version
                    .set(ctx.adblock_dat_version.get() + 1);
                ctx.broadcast();
                log::info!("adblock: compiled split engine ({rule_count} rules)");
            }
            if let Some(done) = on_done {
                done();
            }
        });
    }

    pub fn rebuild_content_filter<F: FnOnce() + 'static>(&self, on_done: Option<F>) {
        if self.web_extension_loaded {
            if let Some(old_filter) = self.content_filter.borrow_mut().take() {
                for ucm in self.all_ucms() {
                    ucm.remove_filter(&old_filter);
                }
            }
            self.broadcast_extension_config();
            if let Some(done) = on_done {
                done();
            }
            return;
        }

        let mut filter_dir = glib::user_cache_dir();
        filter_dir.push("takeweb");
        filter_dir.push("filters");
        if let Err(err) = std::fs::create_dir_all(&filter_dir) {
            log::warn!("could not create filter cache dir: {err}");
        }

        static EMBEDDED_DEFAULT_RULES: &str =
            include_str!("../../../resources/filters/default_rules.json");

        let exception_domains =
            Self::normalized_adblock_domains(&self.adblock_disabled_domains.borrow());

        if let Some(prev) = self.filter_cancellable.borrow_mut().take() {
            prev.cancel();
        }
        let cancellable = gio::Cancellable::new();
        *self.filter_cancellable.borrow_mut() = Some(cancellable.clone());

        let rules_sig = Self::content_filter_signature_with_exceptions(
            EMBEDDED_DEFAULT_RULES.as_bytes(),
            &exception_domains,
        );
        let sig_path = filter_dir.join("take_default_filters.sig");
        let sig_matches = std::fs::read_to_string(&sig_path)
            .map(|existing| existing == rules_sig)
            .unwrap_or(false);

        let store = UserContentFilterStore::new(&filter_dir.to_string_lossy());
        let has_private_adblock_override =
            !self.private_adblock_disabled_domains.borrow().is_empty();
        let target_ucms = if has_private_adblock_override {
            vec![
                self.work_user_content_manager.clone(),
                self.hardened_user_content_manager.clone(),
            ]
        } else {
            vec![
                self.work_user_content_manager.clone(),
                self.hardened_user_content_manager.clone(),
                self.private_work_user_content_manager.clone(),
                self.private_hardened_user_content_manager.clone(),
            ]
        };
        let target = FilterTarget {
            slot: self.content_filter.clone(),
            ucms: target_ucms,
            adblock_on: self.adblock_enabled.get(),
            pending: self.filter_saves_pending.clone(),
        };

        if sig_matches {
            let store_clone = store.clone();
            let cancel_clone = cancellable.clone();
            let target_load = target.clone();
            target.pending.set(target.pending.get() + 1);
            store.load("take_default_filters", Some(&cancellable), move |result| {
                target_load
                    .pending
                    .set(target_load.pending.get().saturating_sub(1));
                match result {
                    Ok(filter) => {
                        target_load.attach(filter);
                        log::info!("Loaded precompiled WebKit content blocker rules from cache");
                        if let Some(done) = on_done {
                            done();
                        }
                    }
                    Err(err) if !cancel_clone.is_cancelled() => {
                        log::debug!(
                            "Content filter cache miss ({err}); recompiling WebKit filter rules"
                        );
                        let rules_bytes = Self::build_content_filter_bytes(
                            EMBEDDED_DEFAULT_RULES,
                            &exception_domains,
                        );
                        Self::save_and_attach_filter(
                            &store_clone,
                            &rules_bytes,
                            sig_path,
                            rules_sig,
                            &cancel_clone,
                            target_load,
                            on_done,
                        );
                    }
                    Err(_) => {
                        if let Some(done) = on_done {
                            done();
                        }
                    }
                }
            });
        } else {
            let rules_bytes =
                Self::build_content_filter_bytes(EMBEDDED_DEFAULT_RULES, &exception_domains);
            Self::save_and_attach_filter(
                &store,
                &rules_bytes,
                sig_path,
                rules_sig,
                &cancellable,
                target,
                on_done,
            );
        }
    }

    pub(super) fn partition_privacy_exceptions(
        exceptions: &[crate::storage::models::SitePrivacyException],
    ) -> (Vec<String>, Vec<String>) {
        let mut fp_disabled = Vec::new();
        let mut adblock_disabled = Vec::new();
        for ex in exceptions {
            let norm =
                crate::storage::database::BrowserDatabase::normalize_exception_domain(&ex.domain);
            if norm.is_empty() {
                continue;
            }
            if ex.disable_fingerprint {
                fp_disabled.push(norm.clone());
            }
            if ex.disable_adblock {
                adblock_disabled.push(norm);
            }
        }
        (fp_disabled, adblock_disabled)
    }

    pub fn sync_site_privacy_exceptions<F: FnOnce() + 'static>(
        &self,
        exceptions: &[crate::storage::models::SitePrivacyException],
        on_done: Option<F>,
    ) {
        let (fp_disabled, adblock_disabled) = Self::partition_privacy_exceptions(exceptions);
        *self.fp_disabled_domains.borrow_mut() = fp_disabled;
        *self.adblock_disabled_domains.borrow_mut() = adblock_disabled;
        self.rebuild_user_scripts();
        self.broadcast_extension_config();
        self.rebuild_content_filter(on_done);
    }

    pub fn host_matches_list(host_or_url: &str, list: &[String]) -> bool {
        let norm =
            crate::storage::database::BrowserDatabase::normalize_exception_domain(host_or_url);
        if norm.is_empty() {
            return false;
        }
        list.iter().any(|d| {
            norm == *d
                || (norm.len() > d.len()
                    && norm.ends_with(d.as_str())
                    && norm.as_bytes()[norm.len() - d.len() - 1] == b'.')
        })
    }

    #[cfg(test)]
    pub fn is_adblock_disabled_for_url(&self, url_or_host: &str) -> bool {
        self.is_adblock_disabled_for_url_with_privacy(url_or_host, false)
    }

    pub fn is_adblock_disabled_for_url_with_privacy(
        &self,
        url_or_host: &str,
        is_private: bool,
    ) -> bool {
        if !self.adblock_enabled.get() {
            return true;
        }
        if Self::host_matches_list(url_or_host, &self.adblock_disabled_domains.borrow()) {
            return true;
        }
        is_private
            && Self::host_matches_list(url_or_host, &self.private_adblock_disabled_domains.borrow())
    }

    /// Returns per-site `(disable_adblock, disable_fingerprint)` exception flags purely from
    /// in-memory domain lists without hitting SQLite.
    pub fn site_exception_flags(&self, url_or_host: &str, is_private: bool) -> (bool, bool) {
        if url_or_host.is_empty() || Self::is_internal_uri(url_or_host) {
            return (false, false);
        }
        let disable_adblock =
            Self::host_matches_list(url_or_host, &self.adblock_disabled_domains.borrow())
                || (is_private
                    && Self::host_matches_list(
                        url_or_host,
                        &self.private_adblock_disabled_domains.borrow(),
                    ));
        let disable_fp = Self::host_matches_list(url_or_host, &self.fp_disabled_domains.borrow())
            || (is_private
                && Self::host_matches_list(
                    url_or_host,
                    &self.private_fp_disabled_domains.borrow(),
                ));
        (disable_adblock, disable_fp)
    }

    #[cfg(test)]
    pub fn is_fingerprint_disabled_for_url(&self, url_or_host: &str) -> bool {
        self.is_fingerprint_disabled_for_url_with_privacy(url_or_host, false)
    }

    pub fn is_fingerprint_disabled_for_url_with_privacy(
        &self,
        url_or_host: &str,
        is_private: bool,
    ) -> bool {
        if !self.anti_fp_enabled.get() || !self.current_profile().enables_anti_fingerprinting() {
            return true;
        }
        if Self::host_matches_list(url_or_host, &self.fp_disabled_domains.borrow()) {
            return true;
        }
        is_private
            && Self::host_matches_list(url_or_host, &self.private_fp_disabled_domains.borrow())
    }

    pub fn add_private_fp_exception(&self, domain: &str) {
        let norm = crate::storage::database::BrowserDatabase::normalize_exception_domain(domain);
        if norm.is_empty()
            || !crate::storage::database::BrowserDatabase::is_valid_exception_domain(&norm)
        {
            return;
        }
        {
            let mut list = self.private_fp_disabled_domains.borrow_mut();
            if !list.contains(&norm) {
                list.push(norm);
            }
        }
        self.rebuild_user_scripts();
        self.broadcast_extension_config();
    }

    /// Updates ephemeral (session-only) per-site Take Shield overrides for private browsing.
    /// Never writes to SQLite; cleared automatically on `wipe_ephemeral_network`.
    pub fn set_private_site_exception<F: FnOnce() + 'static>(
        &self,
        domain: &str,
        disable_adblock: bool,
        disable_fingerprint: bool,
        on_done: Option<F>,
    ) {
        let norm = crate::storage::database::BrowserDatabase::normalize_exception_domain(domain);
        if norm.is_empty()
            || !crate::storage::database::BrowserDatabase::is_valid_exception_domain(&norm)
        {
            if let Some(done) = on_done {
                done();
            }
            return;
        }

        {
            let mut fp_list = self.private_fp_disabled_domains.borrow_mut();
            if disable_fingerprint {
                if !fp_list.contains(&norm) {
                    fp_list.push(norm.clone());
                }
            } else {
                fp_list.retain(|d| d != &norm);
            }
        }

        {
            let mut ab_list = self.private_adblock_disabled_domains.borrow_mut();
            if disable_adblock {
                if !ab_list.contains(&norm) {
                    ab_list.push(norm);
                }
            } else {
                ab_list.retain(|d| d != &norm);
            }
        }

        self.rebuild_user_scripts();
        self.broadcast_extension_config();
        self.rebuild_private_content_filter(on_done);
    }

    /// Compiles and attaches a private-session-only content filter in a temporary directory
    /// so private site exceptions never leak to normal browsing or persist on disk.
    pub fn rebuild_private_content_filter<F: FnOnce() + 'static>(&self, on_done: Option<F>) {
        if self.web_extension_loaded {
            self.broadcast_extension_config();
            if let Some(done) = on_done {
                done();
            }
            return;
        }
        if self.private_adblock_disabled_domains.borrow().is_empty() {
            self.reset_private_content_filter();
            if let Some(done) = on_done {
                done();
            }
            return;
        }

        static EMBEDDED_DEFAULT_RULES: &str =
            include_str!("../../../resources/filters/default_rules.json");

        let mut merged = self.adblock_disabled_domains.borrow().clone();
        for dom in self.private_adblock_disabled_domains.borrow().iter() {
            if !merged.contains(dom) {
                merged.push(dom.clone());
            }
        }
        let exception_domains = Self::normalized_adblock_domains(&merged);

        if let Some(prev) = self.private_filter_cancellable.borrow_mut().take() {
            prev.cancel();
        }
        let cancellable = gio::Cancellable::new();
        *self.private_filter_cancellable.borrow_mut() = Some(cancellable.clone());

        let filter_dir =
            std::env::temp_dir().join(format!("takeweb-private-filters-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&filter_dir);
        let store = UserContentFilterStore::new(&filter_dir.to_string_lossy());
        let rules_bytes =
            Self::build_content_filter_bytes(EMBEDDED_DEFAULT_RULES, &exception_domains);

        // Detach shared normal filter from private UCMs before attaching private filter
        if let Some(shared) = self.content_filter.borrow().as_ref() {
            self.private_work_user_content_manager.remove_filter(shared);
            self.private_hardened_user_content_manager
                .remove_filter(shared);
        }

        let target = FilterTarget {
            slot: self.private_content_filter.clone(),
            ucms: vec![
                self.private_work_user_content_manager.clone(),
                self.private_hardened_user_content_manager.clone(),
            ],
            adblock_on: self.adblock_enabled.get(),
            pending: self.filter_saves_pending.clone(),
        };

        target.pending.set(target.pending.get() + 1);
        store.save(
            "take_private_filters",
            &rules_bytes,
            Some(&cancellable),
            move |result| {
                target.pending.set(target.pending.get().saturating_sub(1));
                match result {
                    Ok(filter) => {
                        target.attach(filter);
                    }
                    Err(err) => {
                        log::warn!("Could not compile private content blocker rules: {err}");
                    }
                }
                if let Some(done) = on_done {
                    done();
                }
            },
        );
    }

    pub(super) fn reset_private_content_filter(&self) {
        if let Some(prev) = self.private_filter_cancellable.borrow_mut().take() {
            prev.cancel();
        }
        if let Some(old_priv) = self.private_content_filter.borrow_mut().take() {
            self.private_work_user_content_manager
                .remove_filter(&old_priv);
            self.private_hardened_user_content_manager
                .remove_filter(&old_priv);
        }
        if self.adblock_enabled.get() {
            if let Some(shared) = self.content_filter.borrow().as_ref() {
                self.private_work_user_content_manager.add_filter(shared);
                self.private_hardened_user_content_manager
                    .add_filter(shared);
            }
        }
        let filter_dir =
            std::env::temp_dir().join(format!("takeweb-private-filters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&filter_dir);
    }
}
