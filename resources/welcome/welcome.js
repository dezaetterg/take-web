// welcome.js - TakeWeb First-Run Setup Controller

(function () {
    'use strict';

    const TOTAL_STEPS = 4;
    let currentStep = 1;
    let isHydrating = false;
    let isApplyingPreset = false;
    let hasHydratedOnce = false;
    let lastAppliedPresetLevel = null;

    function readJsonEl(id) {
        try {
            const el = document.getElementById(id);
            if (el && el.textContent) {
                return JSON.parse(el.textContent);
            }
        } catch (_) { }
        return null;
    }

    const localeBundles = {
        en: readJsonEl('takeweb-i18n-en'),
        ru: readJsonEl('takeweb-i18n-ru')
    };

    const sysLangMeta = document.querySelector('meta[name="take-system-lang"]');
    const systemLang = (sysLangMeta && sysLangMeta.getAttribute('content') === 'ru') ? 'ru' : 'en';

    let i18nData = localeBundles[document.documentElement.lang === 'ru' ? 'ru' : 'en'] || localeBundles.en;

    function tr(key, fallback, vars) {
        let out = fallback;
        if (i18nData && key) {
            const parts = key.split('.');
            let cur = i18nData;
            for (const p of parts) {
                if (!cur || typeof cur !== 'object') {
                    cur = null;
                    break;
                }
                cur = cur[p];
            }
            if (typeof cur === 'string') {
                out = cur;
            }
        }
        if (vars && typeof out === 'string') {
            for (const [k, v] of Object.entries(vars)) {
                out = out.replaceAll(`{${k}}`, String(v));
            }
        }
        return out;
    }

    function applyTranslations() {
        document.querySelectorAll('[data-i18n]').forEach(el => {
            const key = el.getAttribute('data-i18n');
            if (!key) return;
            const val = tr(key, '');
            if (val) {
                el.textContent = val;
            }
        });
        const pageTitle = tr('tab.welcome_title', 'Welcome');
        document.title = `${pageTitle} — TakeWeb`;
        updateFooterButtons();
        const slider = document.getElementById('privacy-level-slider');
        if (slider) {
            updatePrivacySliderUI(parseInt(slider.value, 10) || 2, state.privacy_level === 'custom');
        }
    }

    function switchLocaleSync(langPref) {
        const resolved = langPref === 'ru' ? 'ru' : (langPref === 'en' ? 'en' : systemLang);
        if (localeBundles[resolved]) {
            i18nData = localeBundles[resolved];
            document.documentElement.lang = resolved;
            applyTranslations();
        }
    }

    function notifySettingChanged(key, value) {
        if (isHydrating) return;
        try {
            const token = window.__TAKE_IPC_TOKEN__ || '';
            const payload = JSON.stringify({
                token: token,
                key: key,
                value: String(value)
            });
            if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.settingsChange) {
                window.webkit.messageHandlers.settingsChange.postMessage(payload);
            } else {
                window.dispatchEvent(new CustomEvent('__take_internal_ipc', {
                    detail: { channel: 'settingsChange', payload: payload }
                }));
            }
        } catch (err) {
            console.warn('welcome: IPC settingsChange failed', err);
        }
    }

    // Exact match to PRIVACY_PRESETS in src/ui/window/actions/privacy_presets.rs
    const PRIVACY_PRESETS = {
        1: {
            id: 1,
            nameKey: 'settings.privacy_preset_basic_name',
            nameFallback: 'Basic',
            descKey: 'settings.privacy_preset_basic_desc',
            descFallback: 'Minimal filtering. Maximum compatibility with all websites.',
            settings: {
                'shield_adblock': true,
                'shield_https_only': false,
                'shield_fingerprint': false,
                'shield_strict_fingerprint': false,
                'shield_letterboxing': false,
                'shield_standardize_language': false,
                'shield_itp': false,
                'cookie_policy': 'always',
                'block_autoplay': false,
                'webrtc_protection': false,
                'enable_javascript': true
            }
        },
        2: {
            id: 2,
            nameKey: 'settings.privacy_preset_balanced_name',
            nameFallback: 'Balanced',
            descKey: 'settings.privacy_preset_balanced_desc',
            descFallback: 'Optimal balance of tracker protection without breaking websites.',
            settings: {
                'shield_adblock': true,
                'shield_https_only': true,
                'shield_fingerprint': true,
                'shield_strict_fingerprint': false,
                'shield_letterboxing': false,
                'shield_standardize_language': false,
                'shield_itp': true,
                'cookie_policy': 'no_third_party',
                'block_autoplay': false,
                'webrtc_protection': false,
                'enable_javascript': true
            }
        },
        3: {
            id: 3,
            nameKey: 'settings.privacy_preset_strict_name',
            nameFallback: 'Strict',
            descKey: 'settings.privacy_preset_strict_desc',
            descFallback: 'Enhanced defense: strict font shield, en-US, WebRTC, 20 ms timer, and autoplay block.',
            settings: {
                'shield_adblock': true,
                'shield_https_only': true,
                'shield_fingerprint': true,
                'shield_strict_fingerprint': true,
                'shield_letterboxing': true,
                'shield_standardize_language': true,
                'shield_itp': true,
                'cookie_policy': 'no_third_party',
                'block_autoplay': true,
                'webrtc_protection': true,
                'enable_javascript': true
            }
        },
        4: {
            id: 4,
            nameKey: 'settings.privacy_preset_max_name',
            nameFallback: 'Maximum',
            descKey: 'settings.privacy_preset_max_desc',
            descFallback: 'Maximum anonymity: block all cookies and disable JavaScript.',
            settings: {
                'shield_adblock': true,
                'shield_https_only': true,
                'shield_fingerprint': true,
                'shield_strict_fingerprint': true,
                'shield_letterboxing': true,
                'shield_standardize_language': true,
                'shield_itp': true,
                'cookie_policy': 'never',
                'block_autoplay': true,
                'webrtc_protection': true,
                'enable_javascript': false
            }
        }
    };

    const state = {
        ui_language: 'auto',
        default_search_engine: 'duckduckgo',
        privacy_level: '2',
        shield_adblock: true,
        adblock_auto_update: false,
        shield_https_only: true,
        shield_fingerprint: true,
        shield_strict_fingerprint: false,
        shield_letterboxing: false,
        shield_standardize_language: false,
        shield_itp: true,
        cookie_policy: 'no_third_party',
        block_autoplay: false,
        webrtc_protection: false,
        enable_javascript: true,
        theme: document.documentElement.getAttribute('data-theme') || 'dark',
        gtk_theme_mode: 'takeweb',
        adaptive_chrome_color: 'full',
        tab_bar_mode: 'auto',
        sidebar_default_visible: true,
        hardware_acceleration: true,
        smooth_scrolling: true
    };

    const PRIVACY_SWITCH_IDS = [
        ['shield-adblock', 'shield_adblock'],
        ['shield-https-only', 'shield_https_only'],
        ['shield-fingerprint', 'shield_fingerprint'],
        ['shield-strict-fingerprint', 'shield_strict_fingerprint'],
        ['webrtc-protection', 'webrtc_protection'],
        ['shield-itp', 'shield_itp']
    ];

    function setGroupActive(containerId, value) {
        const container = document.getElementById(containerId);
        if (!container) return;
        container.querySelectorAll('[data-value]').forEach(btn => {
            btn.classList.toggle('active', btn.dataset.value === value);
        });
    }

    function setCheckbox(id, value) {
        const cb = document.getElementById(id);
        if (cb) cb.checked = !!value;
    }

    function updateSliderFill(level, isCustom) {
        const slider = document.getElementById('privacy-level-slider');
        if (!slider) return;
        const area = slider.closest('.slider-control-area') || slider;
        const lvl = Math.min(4, Math.max(1, level || 2));
        const pct = ((lvl - 1) / 3) * 100;
        area.style.setProperty('--slider-pct', `${pct}%`);
        area.dataset.level = isCustom ? 'custom' : String(lvl);
    }

    function syncControlsFromState() {
        setGroupActive('lang-options', state.ui_language);
        setGroupActive('search-options', state.default_search_engine);
        setGroupActive('cookie-policy-options', state.cookie_policy);
        setGroupActive('theme-options', state.theme);
        setGroupActive('gtk-theme-options', state.gtk_theme_mode);
        setGroupActive('adaptive-color-options', state.adaptive_chrome_color);
        setGroupActive('tab-bar-options', state.tab_bar_mode);

        for (const [elId, key] of PRIVACY_SWITCH_IDS) {
            setCheckbox(elId, state[key]);
        }
        setCheckbox('sidebar-default-visible', state.sidebar_default_visible);
        setCheckbox('hardware-acceleration', state.hardware_acceleration);
        setCheckbox('smooth-scrolling', state.smooth_scrolling);
        setCheckbox('block-autoplay', state.block_autoplay);
        setCheckbox('adblock-auto-update', state.adblock_auto_update);

        const slider = document.getElementById('privacy-level-slider');
        if (state.privacy_level === 'custom') {
            const closest = computeClosestPresetLevel();
            if (slider) slider.value = closest;
            updatePrivacySliderUI(closest, true);
        } else {
            const lvl = Math.min(4, Math.max(1, parseInt(state.privacy_level, 10) || 2));
            if (slider) slider.value = lvl;
            updatePrivacySliderUI(lvl, false);
        }
    }

    function computeClosestPresetLevel() {
        let score = 0;
        if (state.shield_adblock) score++;
        if (state.shield_https_only) score++;
        if (state.shield_fingerprint) score++;
        if (state.shield_strict_fingerprint) score++;
        if (state.shield_letterboxing) score++;
        if (state.shield_standardize_language) score++;
        if (state.shield_itp) score++;
        if (state.cookie_policy === 'never') score += 2;
        else if (state.cookie_policy === 'no_third_party') score += 1;
        if (state.block_autoplay) score++;
        if (state.webrtc_protection) score++;
        if (!state.enable_javascript) score += 2;

        if (score <= 2) return 1;
        if (score <= 5) return 2;
        if (score <= 10) return 3;
        return 4;
    }

    function updatePrivacySliderUI(level, isCustom) {
        const titleEl = document.getElementById('privacy-level-badge-text');
        const descEl = document.getElementById('privacy-level-desc');
        const stopLabels = document.querySelectorAll('.slider-stop-label');
        const preset = PRIVACY_PRESETS[level] || PRIVACY_PRESETS[2];

        updateSliderFill(level, isCustom);

        if (titleEl) {
            titleEl.textContent = isCustom
                ? tr('settings.privacy_level_custom_name', 'Custom')
                : tr(preset.nameKey, preset.nameFallback);
        }

        if (descEl) {
            descEl.textContent = isCustom
                ? tr('settings.privacy_level_custom_desc', 'Custom configuration of protection settings.')
                : tr(preset.descKey, preset.descFallback);
        }

        stopLabels.forEach(lbl => {
            const lblLevel = parseInt(lbl.dataset.level, 10);
            lbl.classList.toggle('active', !isCustom && lblLevel === level);
        });
    }

    function checkCurrentPrivacyMatch() {
        if (isApplyingPreset || isHydrating) return;

        let matchedLevel = null;
        for (let lvl = 1; lvl <= 4; lvl++) {
            const p = PRIVACY_PRESETS[lvl].settings;
            let allMatch = true;
            for (const key of Object.keys(p)) {
                if (state[key] !== p[key]) {
                    allMatch = false;
                    break;
                }
            }
            if (allMatch) {
                matchedLevel = lvl;
                break;
            }
        }

        const slider = document.getElementById('privacy-level-slider');
        if (matchedLevel !== null) {
            state.privacy_level = String(matchedLevel);
            lastAppliedPresetLevel = matchedLevel;
            if (slider) slider.value = matchedLevel;
            notifySettingChanged('privacy_level', String(matchedLevel));
            updatePrivacySliderUI(matchedLevel, false);
        } else {
            const closest = computeClosestPresetLevel();
            state.privacy_level = 'custom';
            lastAppliedPresetLevel = null;
            if (slider) slider.value = closest;
            notifySettingChanged('privacy_level', 'custom');
            updatePrivacySliderUI(closest, true);
        }
    }

    function applyPrivacyPreset(level) {
        const preset = PRIVACY_PRESETS[level];
        if (!preset) return;

        isApplyingPreset = true;
        lastAppliedPresetLevel = level;
        const slider = document.getElementById('privacy-level-slider');
        if (slider) slider.value = level;

        for (const [key, val] of Object.entries(preset.settings)) {
            state[key] = val;
        }
        state.privacy_level = String(level);
        notifySettingChanged('privacy_preset', String(level));

        syncControlsFromState();
        isApplyingPreset = false;
    }

    function updateFooterButtons() {
        const skipBtn = document.getElementById('btn-skip');
        const backBtn = document.getElementById('btn-back');
        const nextBtn = document.getElementById('btn-next');

        if (skipBtn) skipBtn.classList.toggle('hidden', currentStep === TOTAL_STEPS);
        if (backBtn) backBtn.classList.toggle('hidden', currentStep === 1);
        if (nextBtn) {
            nextBtn.textContent = currentStep === TOTAL_STEPS
                ? tr('welcome.finish', 'Start Browsing')
                : tr('welcome.next', 'Continue');
        }
    }

    function goToStep(step) {
        const clamped = Math.min(TOTAL_STEPS, Math.max(1, step));
        currentStep = clamped;

        document.querySelectorAll('.step-panel').forEach(panel => {
            panel.classList.toggle('active', parseInt(panel.dataset.step, 10) === clamped);
        });
        document.querySelectorAll('.hero-item').forEach(hero => {
            hero.classList.toggle('active', parseInt(hero.dataset.hero, 10) === clamped);
        });
        document.querySelectorAll('.step-dot').forEach(dot => {
            const s = parseInt(dot.dataset.step, 10);
            dot.classList.toggle('active', s === clamped);
            dot.classList.toggle('done', s < clamped);
        });

        updateFooterButtons();
    }

    function bindRadioGroup(containerId, stateKey, onChange) {
        const container = document.getElementById(containerId);
        if (!container) return;
        container.querySelectorAll('[data-value]').forEach(btn => {
            btn.addEventListener('click', () => {
                const val = btn.dataset.value;
                if (!val) return;
                state[stateKey] = val;
                setGroupActive(containerId, val);
                notifySettingChanged(stateKey, val);
                if (onChange) onChange(val);
            });
        });
    }

    function initEvents() {
        document.querySelectorAll('.step-dot').forEach(dot => {
            dot.addEventListener('click', () => {
                const target = parseInt(dot.dataset.step, 10);
                if (target) goToStep(target);
            });
        });

        // Step 1: instant synchronous locale switch + persistence
        bindRadioGroup('lang-options', 'ui_language', (lang) => {
            switchLocaleSync(lang);
        });
        bindRadioGroup('search-options', 'default_search_engine');

        // Step 2: responsive privacy slider (both input and change apply preset cleanly)
        const slider = document.getElementById('privacy-level-slider');
        if (slider) {
            slider.addEventListener('input', (e) => {
                const lvl = parseInt(e.target.value, 10) || 2;
                if (lvl !== lastAppliedPresetLevel) {
                    applyPrivacyPreset(lvl);
                } else {
                    updatePrivacySliderUI(lvl, false);
                }
            });
            slider.addEventListener('change', (e) => {
                const lvl = parseInt(e.target.value, 10) || 2;
                applyPrivacyPreset(lvl);
            });
        }
        document.querySelectorAll('.slider-stop-label').forEach(lbl => {
            lbl.addEventListener('click', () => {
                const lvl = parseInt(lbl.dataset.level, 10);
                if (lvl >= 1 && lvl <= 4) applyPrivacyPreset(lvl);
            });
        });

        // Expandable fine-grained privacy controls
        const accBtn = document.getElementById('privacy-accordion-btn');
        const accBody = document.getElementById('privacy-accordion-body');
        if (accBtn && accBody) {
            accBtn.addEventListener('click', () => {
                const open = accBody.classList.toggle('open');
                accBtn.setAttribute('aria-expanded', open ? 'true' : 'false');
            });
        }

        for (const [elId, stateKey] of PRIVACY_SWITCH_IDS) {
            const cb = document.getElementById(elId);
            if (!cb) continue;
            cb.addEventListener('change', () => {
                if (isApplyingPreset || isHydrating) return;
                state[stateKey] = cb.checked;
                notifySettingChanged(stateKey, cb.checked ? 'true' : 'false');
                checkCurrentPrivacyMatch();
            });
        }

        const autoUpdateCb = document.getElementById('adblock-auto-update');
        if (autoUpdateCb) {
            autoUpdateCb.addEventListener('change', () => {
                if (isHydrating) return;
                state.adblock_auto_update = autoUpdateCb.checked;
                notifySettingChanged('adblock_auto_update', autoUpdateCb.checked ? 'true' : 'false');
            });
        }

        bindRadioGroup('cookie-policy-options', 'cookie_policy', () => {
            checkCurrentPrivacyMatch();
        });

        // Step 3: appearance & tabs (with immediate optimistic theme feedback)
        bindRadioGroup('theme-options', 'theme', (val) => {
            if (val === 'light' || val === 'dark') {
                document.documentElement.setAttribute('data-theme', val);
            }
        });
        bindRadioGroup('gtk-theme-options', 'gtk_theme_mode');
        bindRadioGroup('adaptive-color-options', 'adaptive_chrome_color');
        bindRadioGroup('tab-bar-options', 'tab_bar_mode');

        const sidebarCb = document.getElementById('sidebar-default-visible');
        if (sidebarCb) {
            sidebarCb.addEventListener('change', () => {
                state.sidebar_default_visible = sidebarCb.checked;
                notifySettingChanged('sidebar_default_visible', sidebarCb.checked ? 'true' : 'false');
            });
        }

        // Step 4: performance & comfort
        const hwCb = document.getElementById('hardware-acceleration');
        if (hwCb) {
            hwCb.addEventListener('change', () => {
                state.hardware_acceleration = hwCb.checked;
                notifySettingChanged('hardware_acceleration', hwCb.checked ? 'true' : 'false');
            });
        }

        const smoothCb = document.getElementById('smooth-scrolling');
        if (smoothCb) {
            smoothCb.addEventListener('change', () => {
                state.smooth_scrolling = smoothCb.checked;
                notifySettingChanged('smooth_scrolling', smoothCb.checked ? 'true' : 'false');
            });
        }

        const autoplayCb = document.getElementById('block-autoplay');
        if (autoplayCb) {
            autoplayCb.addEventListener('change', () => {
                if (isApplyingPreset || isHydrating) return;
                state.block_autoplay = autoplayCb.checked;
                notifySettingChanged('block_autoplay', autoplayCb.checked ? 'true' : 'false');
                checkCurrentPrivacyMatch();
            });
        }

        // Bottom actions
        const skipBtn = document.getElementById('btn-skip');
        const backBtn = document.getElementById('btn-back');
        const nextBtn = document.getElementById('btn-next');

        if (skipBtn) {
            skipBtn.addEventListener('click', () => {
                notifySettingChanged('onboarding_completed', 'skip');
            });
        }
        if (backBtn) {
            backBtn.addEventListener('click', () => {
                goToStep(currentStep - 1);
            });
        }
        if (nextBtn) {
            nextBtn.addEventListener('click', () => {
                if (currentStep < TOTAL_STEPS) {
                    goToStep(currentStep + 1);
                } else {
                    notifySettingChanged('onboarding_completed', 'finish');
                }
            });
        }

        document.addEventListener('keydown', (e) => {
            const tag = document.activeElement ? document.activeElement.tagName : '';
            if (tag === 'INPUT' && document.activeElement.type === 'range') return;
            if (e.key === 'ArrowRight') {
                if (currentStep < TOTAL_STEPS) goToStep(currentStep + 1);
            } else if (e.key === 'ArrowLeft') {
                if (currentStep > 1) goToStep(currentStep - 1);
            }
        });
    }

    function readBool(payload, key, fallback) {
        if (payload[key] === 'true') return true;
        if (payload[key] === 'false') return false;
        return fallback;
    }

    window.updateSettingsPageData = function (payload) {
        if (!payload || typeof payload !== 'object' || hasHydratedOnce) return;
        hasHydratedOnce = true;
        isHydrating = true;

        if (payload.ui_language) state.ui_language = payload.ui_language;
        if (payload.default_search_engine) state.default_search_engine = payload.default_search_engine;
        if (payload.privacy_level) state.privacy_level = payload.privacy_level;
        state.shield_adblock = readBool(payload, 'shield_adblock', state.shield_adblock);
        state.adblock_auto_update = readBool(payload, 'adblock_auto_update', state.adblock_auto_update);
        state.shield_https_only = readBool(payload, 'shield_https_only', state.shield_https_only);
        state.shield_fingerprint = readBool(payload, 'shield_fingerprint', state.shield_fingerprint);
        state.shield_strict_fingerprint = readBool(payload, 'shield_strict_fingerprint', state.shield_strict_fingerprint);
        state.shield_letterboxing = readBool(payload, 'shield_letterboxing', state.shield_letterboxing);
        state.shield_standardize_language = readBool(payload, 'shield_standardize_language', state.shield_standardize_language);
        state.shield_itp = readBool(payload, 'shield_itp', state.shield_itp);
        if (payload.cookie_policy) state.cookie_policy = payload.cookie_policy;
        state.block_autoplay = readBool(payload, 'block_autoplay', state.block_autoplay);
        state.webrtc_protection = readBool(payload, 'webrtc_protection', state.webrtc_protection);
        state.enable_javascript = readBool(payload, 'enable_javascript', state.enable_javascript);
        if (payload.theme) {
            state.theme = payload.theme;
            if (payload.theme === 'light' || payload.theme === 'dark') {
                document.documentElement.setAttribute('data-theme', payload.theme);
            }
        }
        if (payload.gtk_theme_mode) state.gtk_theme_mode = payload.gtk_theme_mode;
        if (payload.adaptive_chrome_color) state.adaptive_chrome_color = payload.adaptive_chrome_color;
        if (payload.tab_bar_mode) state.tab_bar_mode = payload.tab_bar_mode;
        state.sidebar_default_visible = readBool(payload, 'sidebar_default_visible', state.sidebar_default_visible);
        state.hardware_acceleration = readBool(payload, 'hardware_acceleration', state.hardware_acceleration);
        state.smooth_scrolling = readBool(payload, 'smooth_scrolling', state.smooth_scrolling);

        if (state.privacy_level !== 'custom') {
            lastAppliedPresetLevel = parseInt(state.privacy_level, 10) || 2;
        }
        switchLocaleSync(state.ui_language);
        syncControlsFromState();
        isHydrating = false;
    };

    initEvents();
    syncControlsFromState();
    updateFooterButtons();
})();
