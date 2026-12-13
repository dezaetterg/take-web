use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PrivacyPresetLevel {
    Basic = 1,
    Balanced = 2,
    Strict = 3,
    Maximum = 4,
}

impl PrivacyPresetLevel {
    pub(crate) const ALL: [Self; 4] = [Self::Basic, Self::Balanced, Self::Strict, Self::Maximum];

    pub(crate) fn from_u8(val: u8) -> Option<Self> {
        match val {
            1 => Some(Self::Basic),
            2 => Some(Self::Balanced),
            3 => Some(Self::Strict),
            4 => Some(Self::Maximum),
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn from_str_setting(val: &str) -> Option<Self> {
        match val.trim() {
            "1" => Some(Self::Basic),
            "2" => Some(Self::Balanced),
            "3" => Some(Self::Strict),
            "4" => Some(Self::Maximum),
            _ => None,
        }
    }

    pub(crate) fn as_u8(self) -> u8 {
        self as u8
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Basic => "1",
            Self::Balanced => "2",
            Self::Strict => "3",
            Self::Maximum => "4",
        }
    }

    pub(crate) fn name_key(self) -> &'static str {
        match self {
            Self::Basic => "settings.privacy_preset_basic_name",
            Self::Balanced => "settings.privacy_preset_balanced_name",
            Self::Strict => "settings.privacy_preset_strict_name",
            Self::Maximum => "settings.privacy_preset_max_name",
        }
    }

    pub(crate) fn desc_key(self) -> &'static str {
        match self {
            Self::Basic => "settings.privacy_preset_basic_desc",
            Self::Balanced => "settings.privacy_preset_balanced_desc",
            Self::Strict => "settings.privacy_preset_strict_desc",
            Self::Maximum => "settings.privacy_preset_max_desc",
        }
    }

    pub(crate) fn state(self) -> PrivacyState {
        match self {
            Self::Basic => PrivacyState {
                shield_adblock: true,
                shield_https_only: false,
                shield_fingerprint: false,
                shield_strict_fingerprint: false,
                shield_letterboxing: false,
                shield_standardize_language: false,
                shield_itp: false,
                cookie_policy: "always".to_string(),
                block_autoplay: false,
                webrtc_protection: false,
                enable_javascript: true,
            },
            Self::Balanced => PrivacyState {
                shield_adblock: true,
                shield_https_only: true,
                shield_fingerprint: true,
                shield_strict_fingerprint: false,
                shield_letterboxing: false,
                shield_standardize_language: false,
                shield_itp: true,
                cookie_policy: "no_third_party".to_string(),
                block_autoplay: false,
                webrtc_protection: false,
                enable_javascript: true,
            },
            Self::Strict => PrivacyState {
                shield_adblock: true,
                shield_https_only: true,
                shield_fingerprint: true,
                shield_strict_fingerprint: true,
                shield_letterboxing: true,
                shield_standardize_language: true,
                shield_itp: true,
                cookie_policy: "no_third_party".to_string(),
                block_autoplay: true,
                webrtc_protection: true,
                enable_javascript: true,
            },
            Self::Maximum => PrivacyState {
                shield_adblock: true,
                shield_https_only: true,
                shield_fingerprint: true,
                shield_strict_fingerprint: true,
                shield_letterboxing: true,
                shield_standardize_language: true,
                shield_itp: true,
                cookie_policy: "never".to_string(),
                block_autoplay: true,
                webrtc_protection: true,
                enable_javascript: false,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PrivacyState {
    pub(crate) shield_adblock: bool,
    pub(crate) shield_https_only: bool,
    pub(crate) shield_fingerprint: bool,
    pub(crate) shield_strict_fingerprint: bool,
    pub(crate) shield_letterboxing: bool,
    pub(crate) shield_standardize_language: bool,
    pub(crate) shield_itp: bool,
    pub(crate) cookie_policy: String,
    pub(crate) block_autoplay: bool,
    pub(crate) webrtc_protection: bool,
    pub(crate) enable_javascript: bool,
}

impl Default for PrivacyState {
    fn default() -> Self {
        PrivacyPresetLevel::Balanced.state()
    }
}

impl PrivacyState {
    pub(crate) fn from_settings_map(map: &HashMap<String, String>) -> Self {
        let bool_val = |key: &str, default: bool| -> bool {
            map.get(key)
                .map(|v| match v.as_str() {
                    "true" | "1" => true,
                    "false" | "0" => false,
                    _ => default,
                })
                .unwrap_or(default)
        };
        let high_level_default = matches!(
            map.get("privacy_level").map(String::as_str),
            Some("3") | Some("4")
        );
        let strict_fp = bool_val("shield_strict_fingerprint", high_level_default);
        let letterboxing = bool_val("shield_letterboxing", strict_fp);

        let cookie_policy = match map.get("cookie_policy").map(String::as_str) {
            Some("always") => "always",
            Some("never") => "never",
            _ => "no_third_party",
        }
        .to_string();

        Self {
            shield_adblock: bool_val("shield_adblock", true),
            shield_https_only: bool_val("shield_https_only", true),
            shield_fingerprint: bool_val("shield_fingerprint", true),
            shield_strict_fingerprint: strict_fp,
            shield_letterboxing: letterboxing,
            shield_standardize_language: bool_val("shield_standardize_language", false),
            shield_itp: bool_val("shield_itp", true),
            cookie_policy,
            block_autoplay: bool_val("block_autoplay", false),
            webrtc_protection: bool_val("webrtc_protection", false),
            enable_javascript: bool_val("enable_javascript", true),
        }
    }

    pub(crate) fn to_kv_pairs(&self) -> Vec<(&'static str, String)> {
        let b = |v: bool| if v { "true" } else { "false" }.to_string();
        vec![
            ("shield_adblock", b(self.shield_adblock)),
            ("shield_https_only", b(self.shield_https_only)),
            ("shield_fingerprint", b(self.shield_fingerprint)),
            (
                "shield_strict_fingerprint",
                b(self.shield_strict_fingerprint),
            ),
            ("shield_letterboxing", b(self.shield_letterboxing)),
            (
                "shield_standardize_language",
                b(self.shield_standardize_language),
            ),
            ("shield_itp", b(self.shield_itp)),
            ("cookie_policy", self.cookie_policy.clone()),
            ("block_autoplay", b(self.block_autoplay)),
            ("webrtc_protection", b(self.webrtc_protection)),
            ("enable_javascript", b(self.enable_javascript)),
        ]
    }

    pub(crate) fn matched_preset(&self) -> Option<PrivacyPresetLevel> {
        PrivacyPresetLevel::ALL
            .into_iter()
            .find(|level| &level.state() == self)
    }

    pub(crate) fn closest_slider_level(&self) -> PrivacyPresetLevel {
        if let Some(exact) = self.matched_preset() {
            return exact;
        }
        let mut score: u8 = 0;
        if self.shield_adblock {
            score += 1;
        }
        if self.shield_https_only {
            score += 1;
        }
        if self.shield_fingerprint {
            score += 1;
        }
        if self.shield_strict_fingerprint {
            score += 1;
        }
        if self.shield_letterboxing {
            score += 1;
        }
        if self.shield_standardize_language {
            score += 1;
        }
        if self.shield_itp {
            score += 1;
        }
        match self.cookie_policy.as_str() {
            "never" => score += 2,
            "no_third_party" => score += 1,
            _ => {}
        }
        if self.block_autoplay {
            score += 1;
        }
        if self.webrtc_protection {
            score += 1;
        }
        if !self.enable_javascript {
            score += 2;
        }

        if score <= 2 {
            PrivacyPresetLevel::Basic
        } else if score <= 5 {
            PrivacyPresetLevel::Balanced
        } else if score <= 10 {
            PrivacyPresetLevel::Strict
        } else {
            PrivacyPresetLevel::Maximum
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_round_trip_matches_exactly() {
        for level in PrivacyPresetLevel::ALL {
            let state = level.state();
            assert_eq!(state.matched_preset(), Some(level));
            assert_eq!(state.closest_slider_level(), level);

            let map: HashMap<String, String> = state
                .to_kv_pairs()
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect();
            assert_eq!(PrivacyState::from_settings_map(&map), state);
        }
    }

    #[test]
    fn custom_configuration_is_not_matched_as_preset() {
        let mut state = PrivacyPresetLevel::Balanced.state();
        state.webrtc_protection = true;
        assert_eq!(state.matched_preset(), None);
        // Balanced score (5) + webrtc (1) = 6 -> closest is Strict.
        assert_eq!(state.closest_slider_level(), PrivacyPresetLevel::Strict);

        let mut max_plus_js = PrivacyPresetLevel::Maximum.state();
        max_plus_js.enable_javascript = true;
        assert_eq!(max_plus_js.matched_preset(), None);
        assert_eq!(
            max_plus_js.closest_slider_level(),
            PrivacyPresetLevel::Maximum
        );
    }

    #[test]
    fn default_empty_map_resolves_to_balanced() {
        let state = PrivacyState::from_settings_map(&HashMap::new());
        assert_eq!(state, PrivacyPresetLevel::Balanced.state());
        assert_eq!(state.matched_preset(), Some(PrivacyPresetLevel::Balanced));
    }
}
