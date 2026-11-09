// settings.js - Take Web Browser Settings Page Controller

(function () {
    'use strict';

    function getTabTitle(tabId) {
        const item = document.querySelector(`.nav-item[data-tab="${tabId}"] span`);
        return item ? item.textContent.trim() : '';
    }

    const navItems = document.querySelectorAll('.nav-item');
    const sections = document.querySelectorAll('.settings-section');
    const sectionTitle = document.getElementById('section-title');
    const searchInput = document.getElementById('settings-search');
    const toast = document.getElementById('settings-toast');
    let toastTimeout = null;

    const SETTINGS_KEY = 'takeweb_settings';

    function showToast(message) {
        if (!toast) return;
        toast.textContent = message;
        toast.classList.add('show');
        if (toastTimeout) {
            clearTimeout(toastTimeout);
        }
        toastTimeout = setTimeout(() => {
            toast.classList.remove('show');
        }, 2500);
    }

    function notifySettingChanged(key, value) {
        try {
            const token = window.__TAKE_IPC_TOKEN__ || '';
            if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.settingsChange) {
                window.webkit.messageHandlers.settingsChange.postMessage(JSON.stringify({
                    token: token,
                    key: key,
                    value: String(value)
                }));
            }
        } catch (e) {
            console.warn('IPC settingsChange failed:', e);
        }
    }

    function switchTab(tabId) {
        navItems.forEach(item => {
            item.classList.toggle('active', item.dataset.tab === tabId);
        });

        sections.forEach(sec => {
            sec.classList.toggle('active', sec.id === `${tabId}-section`);
        });

        const title = getTabTitle(tabId);
        if (sectionTitle && title) {
            sectionTitle.textContent = title;
        }

        // Close any open dropdowns when switching tabs
        closeAllSelects();

        // Clear search on tab change
        if (searchInput && searchInput.value) {
            searchInput.value = '';
            filterSettings('');
        }

        try {
            window.location.hash = tabId;
        } catch (_) { }
    }

    // Attach tab click events
    navItems.forEach(item => {
        item.addEventListener('click', () => {
            const tabId = item.dataset.tab;
            if (tabId) {
                switchTab(tabId);
            }
        });
    });

    // Check initial hash
    const initialHash = (window.location.hash || '').replace('#', '');
    if (initialHash && document.querySelector(`.nav-item[data-tab="${initialHash}"]`)) {
        switchTab(initialHash);
    }

    // -------------------------------------------------------------------------
    // Custom Select Component Logic (Zero native popups, 100% theme adaptive)
    // -------------------------------------------------------------------------

    function closeAllSelects() {
        document.querySelectorAll('.custom-select.open').forEach(el => {
            el.classList.remove('open');
            const trigger = el.querySelector('.custom-select-trigger');
            if (trigger) trigger.setAttribute('aria-expanded', 'false');
            const card = el.closest('.settings-card');
            if (card) {
                card.classList.remove('has-open-select');
                card.style.zIndex = '';
            }
            const row = el.closest('.setting-row');
            if (row) {
                row.classList.remove('has-open-select');
                row.style.zIndex = '';
            }
        });
    }

    function openSelect(selectEl, trigger) {
        closeAllSelects();
        selectEl.classList.add('open');
        if (trigger) trigger.setAttribute('aria-expanded', 'true');
        const card = selectEl.closest('.settings-card');
        if (card) {
            card.classList.add('has-open-select');
            card.style.zIndex = '500';
        }
        const row = selectEl.closest('.setting-row');
        if (row) {
            row.classList.add('has-open-select');
            row.style.zIndex = '500';
        }
    }

    function updateTriggerDisplay(selectEl, optionEl) {
        if (!selectEl || !optionEl) return;
        const trigger = selectEl.querySelector('.custom-select-trigger');
        const display = trigger ? trigger.querySelector('.select-selected-content') : null;
        if (!display) return;

        let icon = null;
        // User requested removing search engine icons completely
        if (selectEl.id !== 'select-default-search-engine') {
            icon = optionEl.querySelector('.theme-icon') ||
                optionEl.querySelector('.startup-icon') ||
                optionEl.querySelector('.dns-icon') ||
                optionEl.querySelector('.cookie-icon');
        }
        const nameEl = optionEl.querySelector('.option-name') || optionEl.querySelector('.option-title');
        const text = nameEl ? nameEl.textContent.trim() : optionEl.textContent.trim();

        display.innerHTML = '';
        if (icon) {
            display.appendChild(icon.cloneNode(true));
        }
        const textSpan = document.createElement('span');
        textSpan.className = 'selected-text';
        textSpan.textContent = text;
        display.appendChild(textSpan);
    }

    function initCustomSelects() {
        const selects = document.querySelectorAll('.custom-select');

        selects.forEach(selectEl => {
            const settingKey = selectEl.dataset.settingKey;
            const trigger = selectEl.querySelector('.custom-select-trigger');
            const menu = selectEl.querySelector('.custom-select-menu');
            const options = selectEl.querySelectorAll('.custom-select-option');

            // 1. Determine initial value
            let savedVal = null;
            try {
                savedVal = localStorage.getItem(settingKey);
                if (!savedVal) {
                    const rawAll = localStorage.getItem(SETTINGS_KEY);
                    if (rawAll) {
                        const parsed = JSON.parse(rawAll);
                        savedVal = parsed[settingKey] || parsed[selectEl.id];
                    }
                }
            } catch (_) { }

            if (!savedVal) {
                savedVal = selectEl.dataset.value || (options[0] ? options[0].dataset.value : '');
            }

            // Sync initial state
            selectEl.dataset.value = savedVal;
            let activeOption = null;
            options.forEach(opt => {
                if (opt.dataset.value === savedVal) {
                    opt.classList.add('selected');
                    activeOption = opt;
                } else {
                    opt.classList.remove('selected');
                }
            });

            if (!activeOption && options.length > 0) {
                activeOption = options[0];
                activeOption.classList.add('selected');
                selectEl.dataset.value = activeOption.dataset.value;
            }

            updateTriggerDisplay(selectEl, activeOption);

            // 2. Trigger click handler
            if (trigger) {
                trigger.addEventListener('click', (e) => {
                    e.stopPropagation();
                    const isOpen = selectEl.classList.contains('open');
                    if (isOpen) {
                        closeAllSelects();
                    } else {
                        openSelect(selectEl, trigger);
                    }
                });

                trigger.addEventListener('keydown', (e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        const isOpen = selectEl.classList.contains('open');
                        if (isOpen) {
                            closeAllSelects();
                        } else {
                            openSelect(selectEl, trigger);
                        }
                    } else if (e.key === 'Escape') {
                        closeAllSelects();
                    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                        e.preventDefault();
                        if (!selectEl.classList.contains('open')) {
                            openSelect(selectEl, trigger);
                        }
                    }
                });
            }

            // 3. Option click handler
            options.forEach(opt => {
                opt.addEventListener('click', (e) => {
                    e.stopPropagation();
                    const val = opt.dataset.value;
                    selectEl.dataset.value = val;

                    options.forEach(o => o.classList.remove('selected'));
                    opt.classList.add('selected');
                    updateTriggerDisplay(selectEl, opt);
                    closeAllSelects();

                    // Persist
                    try {
                        localStorage.setItem(settingKey, val);
                        let settingsMap = {};
                        const raw = localStorage.getItem(SETTINGS_KEY);
                        if (raw) settingsMap = JSON.parse(raw);
                        settingsMap[settingKey] = val;
                        settingsMap[selectEl.id] = val;
                        localStorage.setItem(SETTINGS_KEY, JSON.stringify(settingsMap));
                    } catch (err) {
                        console.error('Failed to save custom select setting:', err);
                    }

                    // Send IPC to Rust
                    notifySettingChanged(settingKey, val);

                    // Special handlers
                    if (settingKey === 'ui_language') {
                        showToast(tr('settings.restart_required', 'Language changed. Please restart TakeWeb for all changes to take full effect.'));
                        setTimeout(() => {
                            window.location.reload();
                        }, 500);
                    }
                    if (settingKey === 'default_search_engine') {
                        const customRow = document.getElementById('row-custom-search-url');
                        if (customRow) {
                            customRow.style.display = val === 'custom' ? 'flex' : 'none';
                        }
                    }
                    if (settingKey === 'theme') {
                        handleThemeChange(val);
                    }
                    if (settingKey === 'cookie_policy' && !isApplyingPrivacyPreset) {
                        checkCurrentPrivacyMatch();
                    }

                    const nameEl = opt.querySelector('.option-name') || opt.querySelector('.option-title');
                    const label = nameEl ? nameEl.textContent.trim() : val;
                    const toastMsg = document.getElementById('settings-toast');
                    showToast(toastMsg ? `${toastMsg.textContent}: ${label}` : label);
                });
            });
        });
    }

    function setCustomSelectValue(selectElOrId, val) {
        const selectEl = typeof selectElOrId === 'string' ? document.getElementById(selectElOrId) : selectElOrId;
        if (!selectEl) return;
        const strVal = String(val);
        selectEl.dataset.value = strVal;
        let activeOption = null;
        const options = selectEl.querySelectorAll('.custom-select-option');
        options.forEach(opt => {
            if (opt.dataset.value === strVal) {
                opt.classList.add('selected');
                activeOption = opt;
            } else {
                opt.classList.remove('selected');
            }
        });
        if (activeOption) {
            updateTriggerDisplay(selectEl, activeOption);
        }
    }

    // Dismiss custom dropdowns whenever window loses focus (Alt-Tab, window change) or clicks outside
    window.addEventListener('blur', closeAllSelects);
    document.addEventListener('visibilitychange', () => {
        if (document.hidden) closeAllSelects();
    });
    document.addEventListener('click', (e) => {
        if (!e.target.closest('.custom-select')) {
            closeAllSelects();
        }
    });
    document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape') {
            closeAllSelects();
        }
    });

    // -------------------------------------------------------------------------
    // Theme Management
    // -------------------------------------------------------------------------

    function handleThemeChange(val) {
        if (val === 'purple') {
            document.documentElement.setAttribute('data-theme', 'purple');
            document.body.classList.remove('light-mode');
        } else if (val === 'light') {
            document.documentElement.setAttribute('data-theme', 'light');
            document.body.classList.add('light-mode');
        } else if (val === 'dark') {
            document.documentElement.setAttribute('data-theme', 'dark');
            document.body.classList.remove('light-mode');
        } else {
            // System: determine from matchMedia
            document.documentElement.removeAttribute('data-theme');
            const isDark = window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches;
            if (isDark) {
                document.body.classList.remove('light-mode');
            } else {
                document.body.classList.add('light-mode');
            }
        }
    }

    function initTheme() {
        const savedTheme = localStorage.getItem('theme') || 'system';
        handleThemeChange(savedTheme);
    }

    // -------------------------------------------------------------------------
    // Privacy Level Stepped Slider Controller
    // -------------------------------------------------------------------------

    let isApplyingPrivacyPreset = false;

    const PRIVACY_PRESETS = {
        1: {
            id: 1,
            name: 'Базовый',
            badgeClass: 'level-1',
            desc: 'Минимальная фильтрация. Максимальная совместимость со всеми сайтами.',
            settings: {
                'shield-adblock': true,
                'shield-https-only': false,
                'shield-fingerprint': false,
                'shield-itp': false,
                'select-cookie-policy': 'always',
                'block-autoplay': false,
                'webrtc-protection': false,
                'enable-javascript': true
            }
        },
        2: {
            id: 2,
            name: 'Баланс',
            badgeClass: 'level-2',
            desc: 'Оптимальный баланс защиты от трекеров без нарушения работы сайтов.',
            settings: {
                'shield-adblock': true,
                'shield-https-only': true,
                'shield-fingerprint': true,
                'shield-itp': true,
                'select-cookie-policy': 'no_third_party',
                'block-autoplay': false,
                'webrtc-protection': false,
                'enable-javascript': true
            }
        },
        3: {
            id: 3,
            name: 'Строгий',
            badgeClass: 'level-3',
            desc: 'Усиленная защита: изоляция WebRTC и блокировка автовоспроизведения.',
            settings: {
                'shield-adblock': true,
                'shield-https-only': true,
                'shield-fingerprint': true,
                'shield-itp': true,
                'select-cookie-policy': 'no_third_party',
                'block-autoplay': true,
                'webrtc-protection': true,
                'enable-javascript': true
            }
        },
        4: {
            id: 4,
            name: 'Максимум',
            badgeClass: 'level-4',
            desc: 'Максимальная анонимность: блокировка всех cookie и отключение JavaScript.',
            settings: {
                'shield-adblock': true,
                'shield-https-only': true,
                'shield-fingerprint': true,
                'shield-itp': true,
                'select-cookie-policy': 'never',
                'block-autoplay': true,
                'webrtc-protection': true,
                'enable-javascript': false
            }
        }
    };

    function updatePrivacySliderUI(level, isCustom = false) {
        const badgeText = document.getElementById('privacy-level-badge-text');
        const descEl = document.getElementById('privacy-level-desc');
        const stopLabels = document.querySelectorAll('.slider-stop-label');

        const preset = PRIVACY_PRESETS[level] || PRIVACY_PRESETS[2];

        if (badgeText) {
            badgeText.className = 'privacy-level-pill';
            if (isCustom) {
                badgeText.classList.add('level-custom');
                badgeText.textContent = 'Настраиваемый';
            } else {
                badgeText.classList.add(preset.badgeClass);
                badgeText.textContent = preset.name;
            }
        }

        if (descEl) {
            if (isCustom) {
                descEl.textContent = 'Индивидуальная конфигурация параметров защиты.';
            } else {
                descEl.textContent = preset.desc;
            }
        }

        stopLabels.forEach(lbl => {
            const lblLevel = parseInt(lbl.dataset.level, 10);
            lbl.classList.toggle('active', !isCustom && lblLevel === level);
        });
    }

    function applyPrivacyPreset(level, showToastMsg = true) {
        const preset = PRIVACY_PRESETS[level];
        if (!preset) return;

        isApplyingPrivacyPreset = true;

        const slider = document.getElementById('privacy-level-slider');
        if (slider) {
            slider.value = level;
        }

        // Apply all preset settings
        for (const [id, value] of Object.entries(preset.settings)) {
            if (id === 'select-cookie-policy') {
                const selectEl = document.getElementById(id);
                if (selectEl) {
                    setCustomSelectValue(selectEl, value);
                    try {
                        localStorage.setItem('cookie_policy', value);
                        let settingsMap = {};
                        const raw = localStorage.getItem(SETTINGS_KEY);
                        if (raw) settingsMap = JSON.parse(raw);
                        settingsMap['cookie_policy'] = value;
                        settingsMap[id] = value;
                        localStorage.setItem(SETTINGS_KEY, JSON.stringify(settingsMap));
                    } catch (_) { }
                    notifySettingChanged('cookie_policy', value);
                }
            } else {
                const cb = document.getElementById(id);
                if (cb) {
                    cb.checked = value;
                    try {
                        localStorage.setItem(cb.id, value ? 'true' : 'false');
                        let settingsMap = {};
                        const raw = localStorage.getItem(SETTINGS_KEY);
                        if (raw) settingsMap = JSON.parse(raw);
                        settingsMap[cb.id] = value;
                        localStorage.setItem(SETTINGS_KEY, JSON.stringify(settingsMap));
                    } catch (_) { }
                    const ipcKey = cb.id.replace(/-/g, '_');
                    notifySettingChanged(ipcKey, value ? 'true' : 'false');
                }
            }
        }

        // Save privacy_level
        try {
            localStorage.setItem('privacy_level', String(level));
            let settingsMap = {};
            const raw = localStorage.getItem(SETTINGS_KEY);
            if (raw) settingsMap = JSON.parse(raw);
            settingsMap['privacy_level'] = String(level);
            localStorage.setItem(SETTINGS_KEY, JSON.stringify(settingsMap));
        } catch (_) { }
        notifySettingChanged('privacy_level', String(level));

        updatePrivacySliderUI(level, false);

        if (showToastMsg) {
            showToast(`Уровень приватности: ${preset.name}`);
        }

        isApplyingPrivacyPreset = false;
    }

    function checkCurrentPrivacyMatch() {
        if (isApplyingPrivacyPreset) return;

        const current = {
            'shield-adblock': !!document.getElementById('shield-adblock')?.checked,
            'shield-https-only': !!document.getElementById('shield-https-only')?.checked,
            'shield-fingerprint': !!document.getElementById('shield-fingerprint')?.checked,
            'shield-itp': !!document.getElementById('shield-itp')?.checked,
            'select-cookie-policy': document.getElementById('select-cookie-policy')?.dataset.value || 'no_third_party',
            'block-autoplay': !!document.getElementById('block-autoplay')?.checked,
            'webrtc-protection': !!document.getElementById('webrtc-protection')?.checked,
            'enable-javascript': !!document.getElementById('enable-javascript')?.checked
        };

        let matchedLevel = null;
        for (let lvl = 1; lvl <= 4; lvl++) {
            const p = PRIVACY_PRESETS[lvl].settings;
            let match = true;
            for (const key of Object.keys(p)) {
                if (current[key] !== p[key]) {
                    match = false;
                    break;
                }
            }
            if (match) {
                matchedLevel = lvl;
                break;
            }
        }

        const slider = document.getElementById('privacy-level-slider');
        if (matchedLevel !== null) {
            if (slider) slider.value = matchedLevel;
            try {
                localStorage.setItem('privacy_level', String(matchedLevel));
            } catch (_) { }
            notifySettingChanged('privacy_level', String(matchedLevel));
            updatePrivacySliderUI(matchedLevel, false);
        } else {
            let score = 0;
            if (current['shield-adblock']) score++;
            if (current['shield-https-only']) score++;
            if (current['shield-fingerprint']) score++;
            if (current['shield-itp']) score++;
            if (current['select-cookie-policy'] === 'never') score += 2;
            else if (current['select-cookie-policy'] === 'no_third_party') score += 1;
            if (current['block-autoplay']) score++;
            if (current['webrtc-protection']) score++;
            if (!current['enable-javascript']) score += 2;

            let closest = 2;
            if (score <= 2) closest = 1;
            else if (score <= 5) closest = 2;
            else if (score <= 7) closest = 3;
            else closest = 4;

            if (slider) slider.value = closest;
            try {
                localStorage.setItem('privacy_level', 'custom');
            } catch (_) { }
            notifySettingChanged('privacy_level', 'custom');
            updatePrivacySliderUI(closest, true);
        }
    }

    function initPrivacySlider() {
        const slider = document.getElementById('privacy-level-slider');
        const stopLabels = document.querySelectorAll('.slider-stop-label');

        if (slider) {
            slider.addEventListener('input', (e) => {
                const lvl = parseInt(e.target.value, 10);
                updatePrivacySliderUI(lvl, false);
            });

            slider.addEventListener('change', (e) => {
                const lvl = parseInt(e.target.value, 10);
                applyPrivacyPreset(lvl, true);
            });
        }

        stopLabels.forEach(lbl => {
            lbl.addEventListener('click', () => {
                const lvl = parseInt(lbl.dataset.level, 10);
                if (lvl >= 1 && lvl <= 4) {
                    applyPrivacyPreset(lvl, true);
                }
            });
        });

        let savedLevel = null;
        try {
            savedLevel = localStorage.getItem('privacy_level');
        } catch (_) { }

        if (savedLevel && savedLevel !== 'custom') {
            const lvl = parseInt(savedLevel, 10);
            if (lvl >= 1 && lvl <= 4) {
                if (slider) slider.value = lvl;
                updatePrivacySliderUI(lvl, false);
                return;
            }
        }
        checkCurrentPrivacyMatch();
    }

    // -------------------------------------------------------------------------
    // Settings Persistence (Checkboxes & inputs)
    // -------------------------------------------------------------------------

    function loadOtherSettings() {
        try {
            const raw = localStorage.getItem(SETTINGS_KEY);
            const data = raw ? JSON.parse(raw) : {};

            document.querySelectorAll('input[type="checkbox"]').forEach(cb => {
                if (cb.id) {
                    const val = localStorage.getItem(cb.id);
                    if (val === 'true') {
                        cb.checked = true;
                    } else if (val === 'false') {
                        cb.checked = false;
                    } else if (typeof data[cb.id] === 'boolean') {
                        cb.checked = data[cb.id];
                    }
                }
            });
        } catch (e) {
            console.error('Failed to load other settings:', e);
        }
    }

    document.querySelectorAll('input[type="checkbox"]').forEach(cb => {
        cb.addEventListener('change', () => {
            if (isApplyingPrivacyPreset) return;
            const row = cb.closest('.setting-row');
            const nameEl = row ? row.querySelector('.setting-name') : null;
            const settingName = nameEl ? nameEl.textContent.trim() : cb.id;

            try {
                localStorage.setItem(cb.id, cb.checked ? 'true' : 'false');
                let settingsMap = {};
                const raw = localStorage.getItem(SETTINGS_KEY);
                if (raw) settingsMap = JSON.parse(raw);
                settingsMap[cb.id] = cb.checked;
                localStorage.setItem(SETTINGS_KEY, JSON.stringify(settingsMap));
            } catch (_) { }

            const ipcKey = cb.id.replace(/-/g, '_');
            notifySettingChanged(ipcKey, cb.checked ? 'true' : 'false');
            showToast(`${settingName}: ${cb.checked ? 'Включено' : 'Выключено'}`);

            const privacyCheckboxIds = [
                'shield-adblock', 'shield-https-only', 'shield-fingerprint',
                'shield-itp', 'block-autoplay', 'webrtc-protection', 'enable-javascript'
            ];
            if (privacyCheckboxIds.includes(cb.id)) {
                checkCurrentPrivacyMatch();
            }
        });
    });

    // Clear history button handler
    const clearHistoryBtn = document.getElementById('clear-history-btn');
    if (clearHistoryBtn) {
        clearHistoryBtn.addEventListener('click', () => {
            if (confirm('Вы уверены, что хотите удалить всю историю посещений?')) {
                notifySettingChanged('clear_history', 'true');
                try {
                    if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.clearHistory) {
                        window.webkit.messageHandlers.clearHistory.postMessage({});
                    }
                } catch (_) { }
                showToast('История посещений успешно очищена');
            }
        });
    }

    // Clear browser cache button handler
    const clearCacheBtn = document.getElementById('clear-cache-btn');
    if (clearCacheBtn) {
        clearCacheBtn.addEventListener('click', () => {
            notifySettingChanged('clear_cache', 'true');
            showToast('Кэш браузера успешно очищен');
        });
    }

    // Clear tracker stats button handler
    const clearTrackersBtn = document.getElementById('clear-trackers-btn');
    if (clearTrackersBtn) {
        clearTrackersBtn.addEventListener('click', () => {
            notifySettingChanged('clear_tracker_stats', 'true');
            showToast('Статистика заблокированных трекеров сброшена');
        });
    }

    // Clear site permissions button handler
    const clearPermissionsBtn = document.getElementById('clear-permissions-btn');
    if (clearPermissionsBtn) {
        clearPermissionsBtn.addEventListener('click', () => {
            if (confirm('Сбросить все сохраненные разрешения для сайтов?')) {
                notifySettingChanged('clear_site_permissions', 'true');
                showToast('Разрешения сайтов успешно сброшены');
            }
        });
    }

    // Change download directory button handler
    const chooseDownloadBtn = document.getElementById('choose-download-dir');
    const downloadDesc = document.getElementById('download-dir-desc');
    if (downloadDesc) {
        const savedDir = localStorage.getItem('download_dir');
        if (savedDir) downloadDesc.textContent = savedDir;
    }

    if (chooseDownloadBtn && downloadDesc) {
        chooseDownloadBtn.addEventListener('click', () => {
            const newPath = prompt('Укажите путь для сохранения загрузок:', downloadDesc.textContent);
            if (newPath && newPath.trim()) {
                const path = newPath.trim();
                downloadDesc.textContent = path;
                localStorage.setItem('download_dir', path);
                notifySettingChanged('download_dir', path);
                showToast(`Папка загрузок: ${path}`);
            }
        });
    }

    // Bergamot WASM models management
    const deleteAllBergamotBtn = document.getElementById('delete-all-bergamot-models-btn');
    if (deleteAllBergamotBtn) {
        deleteAllBergamotBtn.addEventListener('click', () => {
            notifySettingChanged('delete_all_bergamot_models', 'true');
            showToast('Локальные модели перевода Bergamot удалены');
        });
    }

    function renderBergamotModels(models, totalSizeText) {
        const totalEl = document.getElementById('bergamot-total-size');
        if (totalEl && totalSizeText) {
            totalEl.textContent = totalSizeText;
        }
        const container = document.getElementById('bergamot-models-list');
        if (!container) return;
        container.innerHTML = '';

        const list = Array.isArray(models) ? models : [];
        if (deleteAllBergamotBtn) {
            deleteAllBergamotBtn.disabled = list.length === 0;
        }

        if (list.length === 0) {
            const emptyRow = document.createElement('div');
            emptyRow.className = 'setting-row';
            emptyRow.innerHTML = `
                <div class="setting-info">
                    <span class="setting-desc">Нет скачанных языковых пакетов. Модели (~16–20 МБ) загружаются автоматически при нажатии «Перевести».</span>
                </div>
            `;
            container.appendChild(emptyRow);
            return;
        }

        list.forEach((item) => {
            const row = document.createElement('div');
            row.className = 'setting-row';

            const info = document.createElement('div');
            info.className = 'setting-info';

            const name = document.createElement('span');
            name.className = 'setting-name';
            name.textContent = `Языковой пакет ${String(item.pair || '').toUpperCase()}`;

            const desc = document.createElement('span');
            desc.className = 'setting-desc';
            desc.textContent = `Локальная нейросетевая модель (${item.size_formatted || ''})`;

            info.appendChild(name);
            info.appendChild(desc);

            const ctrl = document.createElement('div');
            ctrl.className = 'setting-control';

            const delBtn = document.createElement('button');
            delBtn.className = 'btn btn-secondary';
            delBtn.textContent = 'Удалить';
            delBtn.addEventListener('click', () => {
                notifySettingChanged('delete_bergamot_model', item.pair);
                showToast(`Модель ${item.pair} удалена`);
            });

            ctrl.appendChild(delBtn);
            row.appendChild(info);
            row.appendChild(ctrl);
            container.appendChild(row);
        });
    }

    function sendSiteExceptionUpdate(domain, disableAdblock, disableFingerprint) {
        notifySettingChanged('set_site_privacy_exception', JSON.stringify({
            domain: domain,
            disable_adblock: Boolean(disableAdblock),
            disable_fingerprint: Boolean(disableFingerprint)
        }));
    }

    function renderSiteExceptions(exceptions) {
        const container = document.getElementById('site-exceptions-list');
        const card = document.getElementById('site-exceptions-card');
        if (!container || !card) return;
        container.innerHTML = '';

        const labelAdblock = card.dataset.labelAdblock || 'Disable Adblock';
        const labelFp = card.dataset.labelFp || 'Disable Anti-Fingerprint';
        const labelRemove = card.dataset.labelRemove || 'Remove';
        const labelEmpty = card.dataset.labelEmpty || 'No site privacy exceptions configured.';

        const list = Array.isArray(exceptions) ? exceptions : [];
        if (list.length === 0) {
            const emptyRow = document.createElement('div');
            emptyRow.className = 'setting-row';
            const info = document.createElement('div');
            info.className = 'setting-info';
            const desc = document.createElement('span');
            desc.className = 'setting-desc';
            desc.textContent = labelEmpty;
            info.appendChild(desc);
            emptyRow.appendChild(info);
            container.appendChild(emptyRow);
            return;
        }

        list.forEach((item) => {
            const row = document.createElement('div');
            row.className = 'setting-row';

            const info = document.createElement('div');
            info.className = 'setting-info';
            const name = document.createElement('span');
            name.className = 'setting-name';
            name.textContent = item.domain;
            info.appendChild(name);

            const ctrl = document.createElement('div');
            ctrl.className = 'setting-control';
            ctrl.style.display = 'flex';
            ctrl.style.gap = '14px';
            ctrl.style.alignItems = 'center';
            ctrl.style.flexWrap = 'wrap';

            const adLabel = document.createElement('label');
            adLabel.style.display = 'inline-flex';
            adLabel.style.alignItems = 'center';
            adLabel.style.gap = '6px';
            adLabel.style.cursor = 'pointer';
            adLabel.style.fontSize = '13px';
            const adCb = document.createElement('input');
            adCb.type = 'checkbox';
            adCb.checked = Boolean(item.disable_adblock);
            const adSpan = document.createElement('span');
            adSpan.textContent = labelAdblock;
            adLabel.appendChild(adCb);
            adLabel.appendChild(adSpan);

            const fpLabel = document.createElement('label');
            fpLabel.style.display = 'inline-flex';
            fpLabel.style.alignItems = 'center';
            fpLabel.style.gap = '6px';
            fpLabel.style.cursor = 'pointer';
            fpLabel.style.fontSize = '13px';
            const fpCb = document.createElement('input');
            fpCb.type = 'checkbox';
            fpCb.checked = Boolean(item.disable_fingerprint);
            const fpSpan = document.createElement('span');
            fpSpan.textContent = labelFp;
            fpLabel.appendChild(fpCb);
            fpLabel.appendChild(fpSpan);

            adCb.addEventListener('change', () => {
                sendSiteExceptionUpdate(item.domain, adCb.checked, fpCb.checked);
            });
            fpCb.addEventListener('change', () => {
                sendSiteExceptionUpdate(item.domain, adCb.checked, fpCb.checked);
            });

            const removeBtn = document.createElement('button');
            removeBtn.className = 'btn btn-secondary';
            removeBtn.type = 'button';
            removeBtn.textContent = labelRemove;
            removeBtn.addEventListener('click', () => {
                sendSiteExceptionUpdate(item.domain, false, false);
            });

            ctrl.appendChild(adLabel);
            ctrl.appendChild(fpLabel);
            ctrl.appendChild(removeBtn);

            row.appendChild(info);
            row.appendChild(ctrl);
            container.appendChild(row);
        });
    }

    function initSiteExceptions() {
        const input = document.getElementById('site-exception-domain-input');
        const addBtn = document.getElementById('add-site-exception-btn');
        if (!input || !addBtn) return;

        function handleAdd() {
            const raw = (input.value || '').trim();
            if (!raw) return;
            input.value = '';
            sendSiteExceptionUpdate(raw, true, true);
        }

        addBtn.addEventListener('click', handleAdd);
        input.addEventListener('keydown', (e) => {
            if (e.key === 'Enter') {
                e.preventDefault();
                handleAdd();
            }
        });
        renderSiteExceptions([]);
    }

    // Filter settings search
    function filterSettings(query) {
        const q = (query || '').toLowerCase().trim();
        const allCards = document.querySelectorAll('.settings-card');

        if (!q) {
            document.querySelectorAll('.setting-row').forEach(row => {
                row.style.display = '';
            });
            allCards.forEach(card => {
                card.style.display = '';
            });
            const activeTab = document.querySelector('.nav-item.active');
            const tabId = activeTab ? activeTab.dataset.tab : 'general';
            sections.forEach(sec => {
                sec.classList.toggle('active', sec.id === `${tabId}-section`);
            });
            return;
        }

        sections.forEach(sec => sec.classList.add('active'));

        allCards.forEach(card => {
            let hasVisibleRow = false;
            const rows = card.querySelectorAll('.setting-row');
            rows.forEach(row => {
                const name = (row.querySelector('.setting-name')?.textContent || '').toLowerCase();
                const desc = (row.querySelector('.setting-desc')?.textContent || '').toLowerCase();
                // Also search through custom select options and slider stop labels
                const selectOptions = Array.from(row.querySelectorAll('.custom-select-option'))
                    .map(o => o.textContent.toLowerCase())
                    .join(' ');
                const sliderStops = Array.from(row.querySelectorAll('.slider-stop-label'))
                    .map(o => o.textContent.toLowerCase())
                    .join(' ');
                const match = name.includes(q) || desc.includes(q) || selectOptions.includes(q) || sliderStops.includes(q);
                row.style.display = match ? '' : 'none';
                if (match) hasVisibleRow = true;
            });

            if (card.classList.contains('about-card')) {
                const text = card.textContent.toLowerCase();
                card.style.display = text.includes(q) ? '' : 'none';
            } else {
                card.style.display = hasVisibleRow ? '' : 'none';
            }
        });
    }

    if (searchInput) {
        searchInput.addEventListener('input', (e) => {
            filterSettings(e.target.value);
        });
    }

    window.updateSettingsPageData = function (data) {
        if (!data || typeof data !== 'object') return;

        if (data.ipc_token) {
            window.__TAKE_IPC_TOKEN__ = data.ipc_token;
        }

        // Custom selects
        document.querySelectorAll('.custom-select').forEach(selectEl => {
            const key = selectEl.dataset.settingKey;
            let val = data[key];
            if (val === undefined && selectEl.id) {
                val = data[selectEl.id];
            }
            if (val !== undefined && val !== null) {
                const strVal = String(val);
                selectEl.dataset.value = strVal;
                let activeOption = null;
                const options = selectEl.querySelectorAll('.custom-select-option');
                options.forEach(opt => {
                    if (opt.dataset.value === strVal) {
                        opt.classList.add('selected');
                        activeOption = opt;
                    } else {
                        opt.classList.remove('selected');
                    }
                });
                if (activeOption) {
                    updateTriggerDisplay(selectEl, activeOption);
                }
                if (key === 'theme') {
                    handleThemeChange(strVal);
                }
            }
        });

        // Checkboxes
        document.querySelectorAll('input[type="checkbox"]').forEach(cb => {
            if (!cb.id) return;
            const ipcKey = cb.id.replace(/-/g, '_');
            let val = data[ipcKey];
            if (val === undefined) {
                val = data[cb.id];
            }
            if (val !== undefined && val !== null) {
                cb.checked = (val === 'true' || val === true || val === '1');
            }
        });

        // Download directory description
        const downloadDesc = document.getElementById('download-dir-desc');
        if (downloadDesc && data['download_dir']) {
            downloadDesc.textContent = data['download_dir'];
        }

        // Text inputs (custom URLs)
        document.querySelectorAll('input.text-input[data-setting-key]').forEach(input => {
            const key = input.dataset.settingKey;
            if (data[key] !== undefined && data[key] !== null) {
                input.value = data[key];
            }
        });
        if (data['default_search_engine'] === 'custom') {
            const customRow = document.getElementById('row-custom-search-url');
            if (customRow) customRow.style.display = 'flex';
        }

        // Bergamot local translation models
        if (data.bergamot_models !== undefined || data.bergamot_total_size !== undefined) {
            renderBergamotModels(data.bergamot_models, data.bergamot_total_size);
        }

        // Per-site privacy exceptions
        if (data.site_privacy_exceptions !== undefined) {
            renderSiteExceptions(data.site_privacy_exceptions);
        }

        // Update checker banner
        const updateBanner = document.getElementById('update-available-banner');
        const updateLink = document.getElementById('update-download-link');
        if (updateBanner) {
            updateBanner.style.display = data.update_available ? 'flex' : 'none';
        }
        if (updateLink && data.release_url) {
            updateLink.href = data.release_url;
        }

        // Privacy Level Slider
        if (data.privacy_level !== undefined && data.privacy_level !== null) {
            if (data.privacy_level === 'custom') {
                checkCurrentPrivacyMatch();
            } else {
                const lvl = parseInt(data.privacy_level, 10);
                if (lvl >= 1 && lvl <= 4) {
                    const slider = document.getElementById('privacy-level-slider');
                    if (slider) slider.value = lvl;
                    updatePrivacySliderUI(lvl, false);
                } else {
                    checkCurrentPrivacyMatch();
                }
            }
        } else {
            checkCurrentPrivacyMatch();
        }
    };

    function initCacheClear() {
        const btn = document.getElementById('btn-clean-cache');
        if (btn) {
            const originalText = btn.textContent;
            btn.addEventListener('click', () => {
                btn.disabled = true;
                btn.textContent = '...';
                notifySettingChanged('clear_cache', 'true');
                setTimeout(() => {
                    btn.disabled = false;
                    btn.textContent = originalText;
                    const toastMsg = document.getElementById('settings-toast');
                    if (toastMsg) showToast(toastMsg.textContent);
                }, 400);
            });
        }
        const updateBtn = document.getElementById('btn-check-updates');
        if (updateBtn) {
            updateBtn.addEventListener('click', () => {
                notifySettingChanged('check_updates', 'true');
            });
        }
    }

    function initTextInputs() {
        document.querySelectorAll('input.text-input[data-setting-key]').forEach(input => {
            const key = input.dataset.settingKey;
            const saved = localStorage.getItem(key);
            if (saved !== null) {
                input.value = saved;
            }
            input.addEventListener('change', () => {
                const val = input.value.trim();
                localStorage.setItem(key, val);
                notifySettingChanged(key, val);
                showToast(val || key);
            });
            input.addEventListener('blur', () => {
                const val = input.value.trim();
                localStorage.setItem(key, val);
                notifySettingChanged(key, val);
            });
        });
        const searchSelect = document.getElementById('select-default-search-engine');
        if (searchSelect && searchSelect.dataset.value === 'custom') {
            const customRow = document.getElementById('row-custom-search-url');
            if (customRow) customRow.style.display = 'flex';
        }
    }

    // Initialize all components
    initTheme();
    initCustomSelects();
    initTextInputs();
    loadOtherSettings();
    initPrivacySlider();
    initSiteExceptions();
    initCacheClear();
})();
