use std::collections::HashMap;

use crate::ui::window::actions::privacy_presets::PrivacyState;
use crate::ui::window::Inner;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SettingsSection {
    General,
    Privacy,
    Appearance,
    Downloads,
    About,
}

impl SettingsSection {
    pub(crate) const ALL: [Self; 5] = [
        Self::General,
        Self::Privacy,
        Self::Appearance,
        Self::Downloads,
        Self::About,
    ];

    #[allow(dead_code)]
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Privacy => "privacy",
            Self::Appearance => "appearance",
            Self::Downloads => "downloads",
            Self::About => "about",
        }
    }

    #[allow(dead_code)]
    pub(crate) fn from_str_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "general" => Some(Self::General),
            "privacy" => Some(Self::Privacy),
            "appearance" => Some(Self::Appearance),
            "downloads" => Some(Self::Downloads),
            "about" => Some(Self::About),
            _ => None,
        }
    }

    pub(crate) fn nav_title(self) -> &'static str {
        match self {
            Self::General => crate::i18n::tr("settings.nav_general"),
            Self::Privacy => crate::i18n::tr("settings.nav_privacy"),
            Self::Appearance => crate::i18n::tr("settings.nav_appearance"),
            Self::Downloads => crate::i18n::tr("settings.nav_downloads"),
            Self::About => crate::i18n::tr("settings.nav_about"),
        }
    }

    pub(crate) fn page_title(self) -> &'static str {
        match self {
            Self::General => crate::i18n::tr("settings.section_general"),
            Self::Privacy => crate::i18n::tr("settings.section_privacy"),
            Self::Appearance => crate::i18n::tr("settings.section_appearance"),
            Self::Downloads => crate::i18n::tr("settings.section_downloads"),
            Self::About => crate::i18n::tr("settings.section_about"),
        }
    }

    pub(crate) fn icon_name(self) -> &'static str {
        match self {
            Self::General => "preferences-system-symbolic",
            Self::Privacy => "security-high-symbolic",
            Self::Appearance => "applications-graphics-symbolic",
            Self::Downloads => "folder-download-symbolic",
            Self::About => "help-about-symbolic",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct AdblockStatusSnapshot {
    pub(crate) rule_count: usize,
    pub(crate) active_lists: Vec<String>,
    #[allow(dead_code)]
    pub(crate) last_updated_unix: u64,
    pub(crate) updating: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct BergamotModelItem {
    pub(crate) pair: String,
    pub(crate) size_formatted: String,
}

#[derive(Debug, Clone)]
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
        let list_state = takeweb_privacy::filter_lists::read_lists_state(
            &crate::browser::adblock_updater::adblock_cache_root(),
        );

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

        let bergamot_models = crate::browser::translator::list_installed_models()
            .into_iter()
            .map(|m| BergamotModelItem {
                pair: m.pair,
                size_formatted: crate::browser::translator::format_bytes(m.size_bytes),
            })
            .collect();
        let bergamot_total_size = crate::browser::translator::format_bytes(
            crate::browser::translator::total_installed_bytes(),
        );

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
                last_updated_unix: list_state.last_updated_unix,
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
