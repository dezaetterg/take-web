//! Industrial adblock & cosmetic filtering engine backed by `adblock-rust` (Brave Shields).

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use adblock::lists::{FilterSet, ParseOptions, RuleTypes};
use adblock::request::Request;
use adblock::resources::{MimeType, PermissionMask, Resource, ResourceType};
use adblock::Engine;
use base64::engine::Engine as _;
use base64::prelude::BASE64_STANDARD;

use crate::filter_lists::{
    compute_engine_cache_key, count_rule_lines, load_effective_list_text, FilterListId,
};

const MAX_ADBLOCK_URL_BYTES: usize = 16 * 1024;

pub fn network_dat_subdir(cache_dir: &Path) -> PathBuf {
    cache_dir.join("network")
}

fn truncate_url_for_adblock(s: &str) -> &str {
    if s.len() <= MAX_ADBLOCK_URL_BYTES {
        return s;
    }
    let mut end = MAX_ADBLOCK_URL_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn unique_tmp_suffix() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("tmp.{}.{n}", std::process::id())
}

fn ensure_private_dir_0700(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Failed to create dir {}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

fn write_private_file_atomic(
    tmp_path: &Path,
    final_path: &Path,
    bytes: &[u8],
) -> Result<(), String> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(tmp_path)
        .map_err(|e| format!("Failed to create temp file {}: {e}", tmp_path.display()))?;
    if let Err(e) = file.write_all(bytes) {
        let _ = std::fs::remove_file(tmp_path);
        return Err(format!("Failed to write {}: {e}", tmp_path.display()));
    }
    drop(file);
    if let Err(e) = std::fs::rename(tmp_path, final_path) {
        let _ = std::fs::remove_file(tmp_path);
        return Err(format!("Failed to rename to {}: {e}", final_path.display()));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkBlockDecision {
    pub blocked: bool,
    pub redirect_data_uri: Option<String>,
    pub exception_matched: bool,
    pub important: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CosmeticPlan {
    pub css: String,
    pub injected_script: String,
    pub generichide: bool,
    pub exceptions: Vec<String>,
}

pub struct AdblockEngine {
    engine: Engine,
    pub rule_count: usize,
}

const COMMON_AD_CLASSES: &[&str] = &[
    "adsbygoogle",
    "ad-placement",
    "ad-unit",
    "ad-banner",
    "ad-slot",
    "ad-container",
    "ad-wrapper",
    "ad-box",
    "adsbox",
    "textads",
    "banner-ads",
    "pub_300x250",
    "pub_300x250m",
    "pub_728x90",
    "text-ad",
    "text_ad",
    "text_ads",
    "ad-leaderboard",
    "sponsor-ad",
    "sponsored-ad",
    "ad-placeholder",
];

const COMMON_AD_IDS: &[&str] = &[
    "adblock-bait",
    "ad-banner",
    "ad-slot",
    "ad-container",
    "adsbox",
    "google_ads_iframe",
    "ad_unit",
    "banner-ad",
];

impl AdblockEngine {
    /// Builds a fresh [`AdblockEngine`] from raw filter list texts, attaching built-in redirect
    /// surrogates and scriptlet resources.
    pub fn from_filter_texts<'a>(lists: impl IntoIterator<Item = &'a str>) -> (Self, usize) {
        Self::from_filter_texts_with_rule_types(lists, RuleTypes::All)
    }

    /// Builds a fresh [`AdblockEngine`] keeping only `rule_types` (`All`, `NetworkOnly`, or `CosmeticOnly`).
    pub fn from_filter_texts_with_rule_types<'a>(
        lists: impl IntoIterator<Item = &'a str>,
        rule_types: RuleTypes,
    ) -> (Self, usize) {
        let mut filter_set = FilterSet::new(false);
        let mut rule_count = 0usize;
        let opts = ParseOptions {
            rule_types,
            ..ParseOptions::default()
        };
        for text in lists {
            rule_count += count_rule_lines(text);
            filter_set.add_filter_list(text.to_string(), opts);
        }
        let mut engine = Engine::new_with_filter_set(filter_set);
        engine.use_resources(builtin_resources());
        (Self { engine, rule_count }, rule_count)
    }

    /// Loads a serialized `.dat` engine from `path` and re-attaches built-in resources.
    pub fn from_dat_file(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("Failed to read adblock .dat {}: {e}", path.display()))?;
        let mut engine = Engine::default();
        engine
            .deserialize(&bytes)
            .map_err(|e| format!("Failed to deserialize adblock .dat: {e:?}"))?;
        engine.use_resources(builtin_resources());
        Ok(Self {
            engine,
            rule_count: 0,
        })
    }

    pub fn serialize(&self) -> Vec<u8> {
        self.engine.serialize()
    }

    /// Loads a cached `.dat` from `cache_dir` for the given enabled filter lists, or compiles
    /// from cached/bundled list texts and writes `engine-<hash>.dat` atomically.
    pub fn load_or_compile(
        cache_dir: &Path,
        lists_dir: Option<&Path>,
        enabled_lists: &[FilterListId],
    ) -> Result<(Self, PathBuf, usize), String> {
        ensure_private_dir_0700(cache_dir)?;
        let mut loaded_texts: Vec<(FilterListId, String)> = Vec::with_capacity(enabled_lists.len());
        for &id in enabled_lists {
            match load_effective_list_text(id, lists_dir) {
                Ok(text) => loaded_texts.push((id, text)),
                Err(err) => log::warn!("adblock: failed to load {}: {err}", id.as_str()),
            }
        }
        if loaded_texts.is_empty() {
            return Err("No adblock filter lists could be loaded".to_string());
        }

        let refs: Vec<(FilterListId, &str)> = loaded_texts
            .iter()
            .map(|(id, s)| (*id, s.as_str()))
            .collect();
        let key = compute_engine_cache_key(&refs);
        let dat_path = cache_dir.join(format!("engine-{key}.dat"));
        let count_path = cache_dir.join(format!("engine-{key}.count"));

        if dat_path.exists() {
            match Self::from_dat_file(&dat_path) {
                Ok(mut eng) => {
                    let rule_count = std::fs::read_to_string(&count_path)
                        .ok()
                        .and_then(|s| s.trim().parse::<usize>().ok())
                        .unwrap_or_else(|| refs.iter().map(|(_, t)| count_rule_lines(t)).sum());
                    eng.rule_count = rule_count;
                    return Ok((eng, dat_path, rule_count));
                }
                Err(err) => {
                    log::warn!("adblock: cached .dat load failed ({err}), recompiling");
                }
            }
        }

        let (eng, rule_count) = Self::from_filter_texts(refs.iter().map(|(_, t)| *t));
        let serialized = eng.serialize();
        let tmp_dat = cache_dir.join(format!("engine-{key}.dat.{}", unique_tmp_suffix()));
        write_private_file_atomic(&tmp_dat, &dat_path, &serialized)?;
        let tmp_count = cache_dir.join(format!("engine-{key}.count.{}", unique_tmp_suffix()));
        let _ =
            write_private_file_atomic(&tmp_count, &count_path, rule_count.to_string().as_bytes());
        prune_stale_dat_files(cache_dir, &key);
        Ok((eng, dat_path, rule_count))
    }

    /// Loads or compiles split engines for minimal memory footprint:
    /// - `engine-{key}-cosmetic.dat` (`RuleTypes::CosmeticOnly`) returned in-memory for the UI process
    /// - `engine-{key}-network.dat` (`RuleTypes::NetworkOnly`) path returned for WebProcess extensions
    pub fn load_or_compile_split(
        cache_dir: &Path,
        lists_dir: Option<&Path>,
        enabled_lists: &[FilterListId],
    ) -> Result<(Self, PathBuf, usize), String> {
        ensure_private_dir_0700(cache_dir)?;
        let mut loaded_texts: Vec<(FilterListId, String)> = Vec::with_capacity(enabled_lists.len());
        for &id in enabled_lists {
            match load_effective_list_text(id, lists_dir) {
                Ok(text) => loaded_texts.push((id, text)),
                Err(err) => log::warn!("adblock: failed to load {}: {err}", id.as_str()),
            }
        }
        if loaded_texts.is_empty() {
            return Err("No adblock filter lists could be loaded".to_string());
        }

        let refs: Vec<(FilterListId, &str)> = loaded_texts
            .iter()
            .map(|(id, s)| (*id, s.as_str()))
            .collect();
        let key = compute_engine_cache_key(&refs);
        let net_dir = network_dat_subdir(cache_dir);
        ensure_private_dir_0700(&net_dir)?;
        let cosmetic_dat = cache_dir.join(format!("engine-{key}-cosmetic.dat"));
        let network_dat = net_dir.join(format!("engine-{key}-network.dat"));
        let count_path = cache_dir.join(format!("engine-{key}.count"));

        if cosmetic_dat.exists() && network_dat.exists() {
            match (
                Self::from_dat_file(&cosmetic_dat),
                Self::from_dat_file(&network_dat),
            ) {
                (Ok(mut eng), Ok(_)) => {
                    let rule_count = std::fs::read_to_string(&count_path)
                        .ok()
                        .and_then(|s| s.trim().parse::<usize>().ok())
                        .unwrap_or_else(|| refs.iter().map(|(_, t)| count_rule_lines(t)).sum());
                    eng.rule_count = rule_count;
                    return Ok((eng, network_dat, rule_count));
                }
                (Err(err), _) | (_, Err(err)) => {
                    log::warn!("adblock: cached split .dat validation failed ({err}), recompiling");
                }
            }
        }

        let (cosmetic_eng, rule_count) = Self::from_filter_texts_with_rule_types(
            refs.iter().map(|(_, t)| *t),
            RuleTypes::CosmeticOnly,
        );
        let (network_eng, _) = Self::from_filter_texts_with_rule_types(
            refs.iter().map(|(_, t)| *t),
            RuleTypes::NetworkOnly,
        );

        let cosmetic_bytes = cosmetic_eng.serialize();
        let network_bytes = network_eng.serialize();

        let tmp_suffix = unique_tmp_suffix();
        let tmp_cos = cache_dir.join(format!("engine-{key}-cosmetic.dat.{tmp_suffix}"));
        let tmp_net = net_dir.join(format!("engine-{key}-network.dat.{tmp_suffix}"));
        let tmp_count = cache_dir.join(format!("engine-{key}.count.{tmp_suffix}"));
        if let Err(err) = write_private_file_atomic(&tmp_cos, &cosmetic_dat, &cosmetic_bytes) {
            log::warn!("adblock: failed to persist cosmetic .dat cache: {err}");
        }
        write_private_file_atomic(&tmp_net, &network_dat, &network_bytes)?;
        let _ =
            write_private_file_atomic(&tmp_count, &count_path, rule_count.to_string().as_bytes());
        prune_stale_dat_files(cache_dir, &key);
        Ok((cosmetic_eng, network_dat, rule_count))
    }

    /// Evaluates whether a network request should be blocked or redirected.
    pub fn check_request(
        &self,
        url: &str,
        source_url: &str,
        request_type: &str,
        method: &str,
    ) -> NetworkBlockDecision {
        let bounded_url = truncate_url_for_adblock(url);
        let bounded_source = truncate_url_for_adblock(source_url);
        let Ok(req) = Request::new(bounded_url, bounded_source, request_type, method) else {
            return NetworkBlockDecision {
                blocked: false,
                redirect_data_uri: None,
                exception_matched: false,
                important: false,
            };
        };
        let res = self.engine.check_network_request(&req);
        NetworkBlockDecision {
            blocked: res.should_block(),
            redirect_data_uri: res.redirect,
            exception_matched: res.exception.is_some(),
            important: res.important,
        }
    }

    /// Returns cosmetic scriptlets (`##+js(...)`) for `url` without computing full CSS plans.
    pub fn scriptlet_for_url(&self, url: &str) -> String {
        wrap_injected_script(self.engine.url_cosmetic_resources(url).injected_script)
    }

    /// Returns cosmetic CSS rules, exceptions, and scriptlets for `url`.
    pub fn cosmetic_plan_for_url(&self, url: &str) -> CosmeticPlan {
        let resources = self.engine.url_cosmetic_resources(url);
        let mut selectors: Vec<String> = resources.hide_selectors.into_iter().collect();
        if !resources.generichide {
            let common_classes: Vec<String> =
                COMMON_AD_CLASSES.iter().map(|s| (*s).to_string()).collect();
            let common_ids: Vec<String> = COMMON_AD_IDS.iter().map(|s| (*s).to_string()).collect();
            let generic_selectors = self.engine.hidden_class_id_selectors(
                &common_classes,
                &common_ids,
                &resources.exceptions,
            );
            selectors.extend(generic_selectors);
        }
        selectors.sort_unstable();
        selectors.dedup();
        let css = if selectors.is_empty() {
            String::new()
        } else {
            format!("{} {{ display: none !important; }}", selectors.join(", "))
        };
        let mut exceptions: Vec<String> = resources.exceptions.into_iter().collect();
        exceptions.sort_unstable();
        CosmeticPlan {
            css,
            injected_script: wrap_injected_script(resources.injected_script),
            generichide: resources.generichide,
            exceptions,
        }
    }

    /// Returns CSS selector rules for dynamically discovered DOM classes and IDs.
    pub fn hidden_class_id_css(
        &self,
        classes: &[String],
        ids: &[String],
        exceptions: &[String],
    ) -> String {
        if classes.is_empty() && ids.is_empty() {
            return String::new();
        }
        let exc_set: HashSet<String> = exceptions.iter().cloned().collect();
        let selectors = self
            .engine
            .hidden_class_id_selectors(classes, ids, &exc_set);
        if selectors.is_empty() {
            String::new()
        } else {
            format!("{} {{ display: none !important; }}", selectors.join(", "))
        }
    }
}

fn prune_dat_dir(dir: &Path, keep_names: &[&str]) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if name_str.starts_with("engine-")
                && (name_str.ends_with(".dat") || name_str.ends_with(".count"))
                && !keep_names.iter().any(|keep| name_str == *keep)
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

fn prune_stale_dat_files(cache_dir: &Path, active_key: &str) {
    let keep_dat = format!("engine-{active_key}.dat");
    let keep_cosmetic = format!("engine-{active_key}-cosmetic.dat");
    let keep_network = format!("engine-{active_key}-network.dat");
    let keep_cnt = format!("engine-{active_key}.count");
    prune_dat_dir(
        cache_dir,
        &[keep_dat.as_str(), keep_cosmetic.as_str(), keep_cnt.as_str()],
    );
    prune_dat_dir(&network_dat_subdir(cache_dir), &[keep_network.as_str()]);
}

fn wrap_injected_script(raw: String) -> String {
    if raw.trim().is_empty() {
        String::new()
    } else {
        format!("(function(){{\n'use strict';\n{raw}\n}})();")
    }
}

fn make_mime_resource(name: &str, aliases: &[&str], mime: MimeType, raw: &[u8]) -> Resource {
    Resource {
        name: name.to_string(),
        aliases: aliases.iter().map(|s| (*s).to_string()).collect(),
        kind: ResourceType::Mime(mime),
        content: BASE64_STANDARD.encode(raw),
        dependencies: Vec::new(),
        permission: PermissionMask::default(),
    }
}

fn make_template_resource(name: &str, aliases: &[&str], js: &str) -> Resource {
    Resource {
        name: name.to_string(),
        aliases: aliases.iter().map(|s| (*s).to_string()).collect(),
        kind: ResourceType::Template,
        content: BASE64_STANDARD.encode(js.as_bytes()),
        dependencies: Vec::new(),
        permission: PermissionMask::default(),
    }
}

/// Built-in non-empty surrogates (`$redirect`) and minimal safe scriptlets (`##+js(...)`).
pub fn builtin_resources() -> Vec<Resource> {
    const GIF_1X1: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\xff\xff\x00\x00\x00!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
    const PNG_2X2: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x00\x00\x00\x02\x00\x00\x00\x02\x08\x06\x00\x00\x00\x72\xb6\x0d\x24\x00\x00\x00\x0bIDATx\x9cc`\x00\x02\x00\x00\x05\x00\x01\r\n-\xb4\x00\x00\x00\x00IEND\xaeB`\x82";

    vec![
        make_mime_resource("noop.js", &["noopjs", "empty"], MimeType::ApplicationJavascript, b"(()=>{})();"),
        make_mime_resource("noop.txt", &["nooptext"], MimeType::TextPlain, b""),
        make_mime_resource("noop.css", &["noopcss"], MimeType::TextCss, b""),
        make_mime_resource("noop.html", &["noopframe"], MimeType::TextHtml, b"<!DOCTYPE html><html></html>"),
        make_mime_resource("1x1.gif", &["1x1-transparent.gif"], MimeType::ImageGif, GIF_1X1),
        make_mime_resource("2x2.png", &["2x2-transparent.png", "32x32.png"], MimeType::ImagePng, PNG_2X2),
        make_mime_resource(
            "google-analytics_analytics.js",
            &["ubo-google-analytics_analytics.js"],
            MimeType::ApplicationJavascript,
            b"(()=>{const n=()=>{};const ga=function(){const l=arguments.length;if(l>0&&typeof arguments[l-1]==='function')try{arguments[l-1]();}catch(_){}};ga.create=()=>({});ga.getByName=()=>({get:n,set:n,send:n});ga.getAll=()=>[];ga.q=[];window[window.GoogleAnalyticsObject||'ga']=ga;})();",
        ),
        make_mime_resource(
            "google-analytics_ga.js",
            &["ubo-google-analytics_ga.js"],
            MimeType::ApplicationJavascript,
            b"(()=>{window._gaq={push:()=>{}};window._gat={_getTracker:()=>({_trackPageview:()=>{},_trackEvent:()=>{}})};})();",
        ),
        make_mime_resource(
            "googletagmanager_gtm.js",
            &["ubo-googletagmanager_gtm.js"],
            MimeType::ApplicationJavascript,
            b"(()=>{const dl=window.dataLayer=window.dataLayer||[];if(Array.isArray(dl)){const p=dl.push.bind(dl);dl.push=(...a)=>{for(const x of a){if(x&&typeof x.eventCallback==='function')try{x.eventCallback();}catch(_){}}return p(...a);};}})();",
        ),
        make_mime_resource(
            "googlesyndication_adsbygoogle.js",
            &["ubo-googlesyndication_adsbygoogle.js"],
            MimeType::ApplicationJavascript,
            b"(()=>{window.adsbygoogle=window.adsbygoogle||[];window.adsbygoogle.loaded=true;window.adsbygoogle.push=()=>{};})();",
        ),
        make_mime_resource(
            "scorecardresearch_beacon.js",
            &[],
            MimeType::ApplicationJavascript,
            b"(()=>{window.COMSCORE={beacon:()=>{},purge:()=>{}};})();",
        ),
        make_mime_resource(
            "outbrain-widget.js",
            &[],
            MimeType::ApplicationJavascript,
            b"(()=>{window.OBR=window.OBR||{extern:{researchWidget:()=>{}}};})();",
        ),
        make_mime_resource(
            "hd-main.js",
            &[],
            MimeType::ApplicationJavascript,
            b"(()=>{})();",
        ),
        make_template_resource(
            "set-constant.js",
            &["set.js", "ubo-set-constant.js"],
            "function setConstant(p=\"\",v=\"\"){const parts=String(p).split('.');const valStr=String(v);const map={undefined:undefined,false:false,true:true,null:null,noopFunc:()=>{},trueFunc:()=>true,falseFunc:()=>false,'':''};const val=Object.prototype.hasOwnProperty.call(map,valStr)?map[valStr]:(/^-?\\d+$/.test(valStr)?Number(valStr):valStr);let o=window;for(let i=0;i<parts.length-1;i++){if(!o[parts[i]]||typeof o[parts[i]]!=='object')return;o=o[parts[i]];}try{Object.defineProperty(o,parts[parts.length-1],{get:()=>val,set:()=>{},configurable:true});}catch(_){}}",
        ),
        make_template_resource(
            "abort-on-property-read.js",
            &["aopr.js", "ubo-abort-on-property-read.js"],
            "function abortOnPropertyRead(p=\"\"){const parts=String(p).split('.');const n=String.fromCharCode(65+Math.floor(Math.random()*26))+Math.random().toString(36).slice(2,8);let o=window;for(let i=0;i<parts.length-1;i++){if(!o[parts[i]])return;o=o[parts[i]];}try{Object.defineProperty(o,parts[parts.length-1],{get:()=>{throw new ReferenceError(n);},set:()=>{},configurable:true});}catch(_){}}",
        ),
        make_template_resource(
            "abort-on-property-write.js",
            &["aopw.js", "ubo-abort-on-property-write.js"],
            "function abortOnPropertyWrite(p=\"\"){const parts=String(p).split('.');const n=String.fromCharCode(65+Math.floor(Math.random()*26))+Math.random().toString(36).slice(2,8);let o=window;for(let i=0;i<parts.length-1;i++){if(!o[parts[i]])return;o=o[parts[i]];}try{Object.defineProperty(o,parts[parts.length-1],{get:()=>undefined,set:()=>{throw new ReferenceError(n);},configurable:true});}catch(_){}}",
        ),
        make_template_resource(
            "nowoif.js",
            &["no-window-open-if.js", "ubo-nowoif.js"],
            "function nowoif(needle=\"\"){const n=String(needle);const orig=window.open;window.open=function(u){if(!n||String(u||'').includes(n))return null;return orig.apply(this,arguments);};}",
        ),
        make_template_resource(
            "noeval.js",
            &["noeval-if.js", "ubo-noeval-if.js"],
            "function noeval(needle=\"\"){const n=String(needle);const orig=window.eval;window.eval=function(s){if(!n||String(s||'').includes(n))return;return orig.call(this,s);};}",
        ),
        make_template_resource(
            "no-setTimeout-if.js",
            &["nostif.js", "ubo-no-setTimeout-if.js"],
            "function noSetTimeoutIf(needle=\"\"){const n=String(needle);const orig=window.setTimeout;window.setTimeout=function(fn){if(n&&String(fn||'').includes(n))return 0;return orig.apply(this,arguments);};}",
        ),
        make_template_resource(
            "no-setInterval-if.js",
            &["nosiif.js", "ubo-no-setInterval-if.js"],
            "function noSetIntervalIf(needle=\"\"){const n=String(needle);const orig=window.setInterval;window.setInterval=function(fn){if(n&&String(fn||'').includes(n))return 0;return orig.apply(this,arguments);};}",
        ),
        make_template_resource(
            "addEventListener-defuser.js",
            &["aeld.js", "ubo-addEventListener-defuser.js"],
            "function addEventListenerDefuser(t=\"\",p=\"\"){const ev=String(t);const pat=String(p);const orig=EventTarget.prototype.addEventListener;EventTarget.prototype.addEventListener=function(type,fn){if((!ev||type===ev)&&(!pat||String(fn||'').includes(pat)))return;return orig.apply(this,arguments);};}",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_adblock_blocking_exceptions_redirect_and_cosmetic() {
        let list = "\
||ads.example.com^\n\
@@||allowed.ads.example.com^\n\
||analytics.example.net/ga.js$script,redirect=google-analytics_analytics.js\n\
example.org##.ad-banner\n\
example.org##+js(set-constant, adsBlocked, true)\n";
        let (eng, count) = AdblockEngine::from_filter_texts([list]);
        assert_eq!(count, 5);

        let blocked = eng.check_request(
            "https://ads.example.com/banner.js",
            "https://news.site/article",
            "script",
            "GET",
        );
        assert!(blocked.blocked);

        let exc = eng.check_request(
            "https://allowed.ads.example.com/ok.js",
            "https://news.site/article",
            "script",
            "GET",
        );
        assert!(!exc.blocked);
        assert!(exc.exception_matched);

        let redir = eng.check_request(
            "https://analytics.example.net/ga.js",
            "https://news.site/article",
            "script",
            "GET",
        );
        assert!(redir.blocked);
        assert!(redir
            .redirect_data_uri
            .as_deref()
            .is_some_and(|u| u.starts_with("data:application/javascript;base64,")));

        let cos = eng.cosmetic_plan_for_url("https://example.org/page");
        assert!(cos.css.contains(".ad-banner"));
        assert!(cos.css.contains("display: none !important"));
        assert!(cos.injected_script.contains("adsBlocked"));

        // .dat round-trip
        let bytes = eng.serialize();
        let mut restored = Engine::default();
        restored.deserialize(&bytes).unwrap();
        restored.use_resources(builtin_resources());
        let restored_wrap = AdblockEngine {
            engine: restored,
            rule_count: count,
        };
        let blocked2 = restored_wrap.check_request(
            "https://ads.example.com/banner.js",
            "https://news.site/article",
            "script",
            "GET",
        );
        assert!(blocked2.blocked);
    }

    #[test]
    fn test_bundled_lists_compile_and_block_common_trackers() {
        let dir = std::env::temp_dir().join(format!("takeweb-adblock-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (eng, dat_path, rule_count) = AdblockEngine::load_or_compile(
            &dir,
            None,
            &[
                FilterListId::EasyList,
                FilterListId::EasyPrivacy,
                FilterListId::PeterLowe,
                FilterListId::Ublock,
            ],
        )
        .expect("compile bundled lists");
        assert!(rule_count > 50_000, "expected >50k rules, got {rule_count}");
        assert!(dat_path.exists());

        let ga = eng.check_request(
            "https://www.google-analytics.com/analytics.js",
            "https://example.com/",
            "script",
            "GET",
        );
        assert!(ga.blocked, "google-analytics.com must be blocked");

        let dc = eng.check_request(
            "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js",
            "https://example.com/",
            "script",
            "GET",
        );
        assert!(dc.blocked, "googlesyndication.com must be blocked");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_cosmetic_plan_preseeds_generic_ad_selectors_and_respects_generichide() {
        let list = "\
##.adsbygoogle\n\
##.ad-placement\n\
###adblock-bait\n\
@@||allowed.org^$generichide\n\
example.org#@#.ad-placement\n";
        let (eng, _) = AdblockEngine::from_filter_texts([list]);

        let normal = eng.cosmetic_plan_for_url("https://news.site/article");
        assert!(!normal.generichide);
        assert!(normal.css.contains(".adsbygoogle"));
        assert!(normal.css.contains(".ad-placement"));
        assert!(normal.css.contains("#adblock-bait"));
        assert!(normal.css.contains("display: none !important"));

        let excepted_sel = eng.cosmetic_plan_for_url("https://example.org/page");
        assert!(!excepted_sel.generichide);
        assert!(excepted_sel.css.contains(".adsbygoogle"));
        assert!(!excepted_sel.css.contains(".ad-placement"));
        assert!(excepted_sel.css.contains("#adblock-bait"));

        let generic_hidden = eng.cosmetic_plan_for_url("https://allowed.org/page");
        assert!(generic_hidden.generichide);
        assert!(!generic_hidden.css.contains(".adsbygoogle"));
        assert!(!generic_hidden.css.contains(".ad-placement"));
        assert!(!generic_hidden.css.contains("#adblock-bait"));
    }

    #[test]
    fn test_split_network_and_cosmetic_engines() {
        let dir = std::env::temp_dir().join(format!("takeweb-split-ab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lists = [
            FilterListId::EasyList,
            FilterListId::EasyPrivacy,
            FilterListId::PeterLowe,
            FilterListId::Ublock,
        ];
        let (cosmetic_eng, net_dat_path, rule_count) =
            AdblockEngine::load_or_compile_split(&dir, None, &lists)
                .expect("split adblock compile");
        assert!(rule_count > 50_000);
        assert!(net_dat_path.exists());
        assert_eq!(
            net_dat_path.parent(),
            Some(network_dat_subdir(&dir).as_path())
        );
        let cos_dat_path = dir.join(
            net_dat_path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .replace("-network.dat", "-cosmetic.dat"),
        );
        assert!(cos_dat_path.exists());

        // Verify network-only engine blocks trackers + supports $redirect surrogates
        let net_eng = AdblockEngine::from_dat_file(&net_dat_path).expect("load network.dat");
        assert!(
            net_eng
                .check_request(
                    "https://www.google-analytics.com/analytics.js",
                    "https://example.com/",
                    "script",
                    "GET"
                )
                .blocked
        );

        // Verify cosmetic-only engine still returns CSS selectors
        let plan = cosmetic_eng.cosmetic_plan_for_url("https://example.com/");
        assert!(plan.css.contains(".adsbygoogle"));

        // Verify huge padded URLs remain bounded yet still blocked fail-closed
        let mut huge_tracker = "https://www.google-analytics.com/analytics.js?pad=".to_string();
        huge_tracker.push_str(&"a".repeat(100_000));
        assert!(
            net_eng
                .check_request(&huge_tracker, "https://example.com/", "script", "GET")
                .blocked
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_scriptlet_arguments_are_safely_quoted_and_iife_scoped() {
        let list = "\
example.org##+js(set-constant, foo'bar\";globalThis.__pwn=1;//, baz'qux)\n\
example.org##+js(nowoif)\n";
        let (eng, _) = AdblockEngine::from_filter_texts([list]);
        let script = eng.scriptlet_for_url("https://example.org/page");
        assert!(script.starts_with("(function(){"));
        assert!(script.ends_with("})();"));
        assert!(!script.contains("{{1}}"));
        assert!(!script.contains("{{2}}"));
        assert!(script.contains(r#"setConstant("foo'bar\";globalThis.__pwn=1;//", "baz'qux")"#));
        assert!(script.contains("nowoif()"));

        if let Ok(out) = std::process::Command::new("node").arg("--version").output() {
            if out.status.success() {
                let tmp = std::env::temp_dir()
                    .join(format!("takeweb-scriptlet-{}.js", std::process::id()));
                let harness = format!(
                    "globalThis.window = globalThis; globalThis.__pwn = 0;\n{script}\nif (globalThis.__pwn !== 0) process.exit(2);\nif (typeof globalThis.setConstant !== 'undefined') process.exit(3);\n"
                );
                std::fs::write(&tmp, harness).unwrap();
                let res = std::process::Command::new("node")
                    .arg(&tmp)
                    .output()
                    .unwrap();
                let _ = std::fs::remove_file(&tmp);
                assert!(
                    res.status.success(),
                    "scriptlet JS check failed (status {:?}): {}",
                    res.status.code(),
                    String::from_utf8_lossy(&res.stderr)
                );
            }
        }
    }
}
