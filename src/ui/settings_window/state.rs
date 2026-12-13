use std::collections::HashMap;

use crate::ui::window::actions::privacy_presets::PrivacyState;
use crate::ui::window::Inner;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SettingsSection {
    General,
    Privacy,
    Appearance,
    About,
}

impl SettingsSection {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Privacy => "privacy",
            Self::Appearance => "appearance",
            Self::About => "about",
        }
    }

    pub(crate) fn from_str_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "general" => Some(Self::General),
            "privacy" => Some(Self::Privacy),
            "appearance" => Some(Self::Appearance),
            "about" => Some(Self::About),
            "downloads" => Some(Self::General),
            _ => None,
        }
    }
}

/// Parses `take://settings` URLs (including `#privacy`, `/#about`, etc.) into a settings window target.
/// Returns `None` for non-settings URLs, `Some(None)` when no specific section is requested,
/// or `Some(Some(section))` when a known fragment is present.
pub(crate) fn parse_settings_target(url: &str) -> Option<Option<SettingsSection>> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    let is_settings = lower == "take://settings"
        || lower.starts_with("take://settings/")
        || lower.starts_with("take://settings#")
        || lower.starts_with("take://settings?");
    if !is_settings {
        return None;
    }
    let section = trimmed
        .split_once('#')
        .and_then(|(_, frag)| SettingsSection::from_str_id(frag));
    Some(section)
}

#[derive(Debug, Clone)]
pub(crate) struct AdblockStatusSnapshot {
    pub(crate) rule_count: usize,
    pub(crate) active_lists: Vec<String>,
    pub(crate) updating: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BergamotModelItem {
    pub(crate) pair: String,
    pub(crate) size_formatted: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SiteExceptionItem {
    pub(crate) domain: String,
    pub(crate) disable_adblock: bool,
    pub(crate) disable_fingerprint: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct UpdateBannerInfo {
    pub(crate) tag_name: String,
    pub(crate) release_url: String,
}

#[derive(Debug, Clone)]
pub(crate) struct SettingsSnapshot {
    pub(crate) settings: HashMap<String, String>,
    pub(crate) download_dir: String,
    pub(crate) adblock: AdblockStatusSnapshot,
    pub(crate) site_exceptions: Vec<SiteExceptionItem>,
    pub(crate) bergamot_models: Vec<BergamotModelItem>,
    pub(crate) bergamot_total_size: String,
    pub(crate) update_available: Option<UpdateBannerInfo>,
}

impl SettingsSnapshot {
    pub(crate) fn capture(inner: &Inner) -> Self {
        let settings = inner.db.get_all_settings().unwrap_or_default();
        let download_dir = inner
            .download_manager
            .active_download_dir()
            .to_string_lossy()
            .to_string();

        let (rule_count, active_lists, updating) = {
            let eng = inner.engine.borrow();
            (
                eng.adblock_rule_count(),
                eng.enabled_filter_lists()
                    .into_iter()
                    .map(|id| id.as_str().to_string())
                    .collect::<Vec<_>>(),
                eng.is_adblock_updating(),
            )
        };

        let site_exceptions = inner
            .db
            .get_all_site_privacy_exceptions()
            .unwrap_or_default()
            .into_iter()
            .map(|e| SiteExceptionItem {
                domain: e.domain,
                disable_adblock: e.disable_adblock,
                disable_fingerprint: e.disable_fingerprint,
            })
            .collect();

        let (installed_models, total_bytes) =
            crate::browser::translator::installed_models_summary();
        let bergamot_models = installed_models
            .into_iter()
            .map(|m| BergamotModelItem {
                pair: m.pair,
                size_formatted: m.formatted_size,
            })
            .collect();
        let bergamot_total_size = crate::browser::translator::format_bytes(total_bytes);

        let update_available = inner.latest_update.borrow().as_ref().and_then(|info| {
            if info.is_newer {
                Some(UpdateBannerInfo {
                    tag_name: info.tag_name.clone(),
                    release_url: info.release_url.clone(),
                })
            } else {
                None
            }
        });

        Self {
            settings,
            download_dir,
            adblock: AdblockStatusSnapshot {
                rule_count,
                active_lists,
                updating,
            },
            site_exceptions,
            bergamot_models,
            bergamot_total_size,
            update_available,
        }
    }

    pub(crate) fn str_or<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.settings
            .get(key)
            .map(String::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(default)
    }

    pub(crate) fn raw_str(&self, key: &str) -> &str {
        self.settings.get(key).map(String::as_str).unwrap_or("")
    }

    pub(crate) fn bool_or(&self, key: &str, default: bool) -> bool {
        self.settings
            .get(key)
            .map(|v| match v.as_str() {
                "true" | "1" => true,
                "false" | "0" => false,
                _ => default,
            })
            .unwrap_or(default)
    }

    pub(crate) fn privacy_state(&self) -> PrivacyState {
        PrivacyState::from_settings_map(&self.settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_settings_target_extracts_sections_and_rejects_other_urls() {
        assert_eq!(parse_settings_target("take://settings"), Some(None));
        assert_eq!(parse_settings_target("take://settings/"), Some(None));
        assert_eq!(
            parse_settings_target("take://settings#privacy"),
            Some(Some(SettingsSection::Privacy))
        );
        assert_eq!(
            parse_settings_target("take://settings/#about"),
            Some(Some(SettingsSection::About))
        );
        assert_eq!(
            parse_settings_target("take://settings#appearance"),
            Some(Some(SettingsSection::Appearance))
        );
        assert_eq!(
            parse_settings_target("take://settings#downloads"),
            Some(Some(SettingsSection::General))
        );
        assert_eq!(parse_settings_target("take://start"), None);
        assert_eq!(parse_settings_target("https://example.com/#about"), None);
    }
}
