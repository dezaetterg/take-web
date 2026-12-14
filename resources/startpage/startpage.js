// TakeWeb Start Page Controller

function sendTakeAction(payload) {
    const msg = Object.assign({ token: window.__TAKE_ACTION_TOKEN__ || '' }, payload);
    const jsonPayload = JSON.stringify(msg);
    if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.takeAction) {
        window.webkit.messageHandlers.takeAction.postMessage(jsonPayload);
    } else {
        window.dispatchEvent(new CustomEvent('__take_internal_ipc', {
            detail: { channel: 'takeAction', payload: jsonPayload }
        }));
    }
}

window.addEventListener('DOMContentLoaded', () => {
    const privacyCard = document.getElementById('privacy-card');
    if (privacyCard) {
        privacyCard.addEventListener('click', () => {
            window.location.href = 'take://trackers/';
        });
    }

    // Attach handlers for initial static favorites
    attachFavoriteDeleteHandlers();
    attachFavoritesDragAndDrop(document.getElementById('favorites-grid'));

    // Start page customization drawer and favorite modal
    initCustomization();
    initAddFavoriteModal();
});

function attachFavoriteDeleteHandlers(container) {
    const root = container || document;
    root.querySelectorAll('.favorite-item').forEach(item => {
        const btn = item.querySelector('.favorite-delete-btn');
        if (!btn || btn.dataset.bound) return;
        btn.dataset.bound = '1';
        btn.addEventListener('click', (e) => {
            e.preventDefault();
            e.stopPropagation();
            const href = item.getAttribute('href');
            const titleEl = item.querySelector('.favorite-label');
            const title = titleEl ? titleEl.textContent : '';
            sendTakeAction({
                action: 'delete_favorite',
                url: href,
                title: title
            });
            item.remove();
        });
    });
}

function openAddFavoriteModal() {
    const modal = document.getElementById('add-favorite-modal');
    if (!modal) return;
    const titleInput = document.getElementById('fav-title-input');
    const urlInput = document.getElementById('fav-url-input');
    if (titleInput) titleInput.value = '';
    if (urlInput) urlInput.value = '';
    modal.removeAttribute('hidden');
    if (titleInput) titleInput.focus();
}

function closeAddFavoriteModal() {
    const modal = document.getElementById('add-favorite-modal');
    if (modal) modal.setAttribute('hidden', '');
}

function initAddFavoriteModal() {
    const initialBtn = document.getElementById('add-favorite-btn');
    if (initialBtn) {
        initialBtn.addEventListener('click', (e) => {
            e.preventDefault();
            openAddFavoriteModal();
        });
    }

    const modal = document.getElementById('add-favorite-modal');
    const closeBtn = document.getElementById('add-favorite-close');
    const cancelBtn = document.getElementById('add-favorite-cancel');
    const form = document.getElementById('add-favorite-form');

    if (closeBtn) closeBtn.addEventListener('click', closeAddFavoriteModal);
    if (cancelBtn) cancelBtn.addEventListener('click', closeAddFavoriteModal);
    if (modal) {
        modal.addEventListener('click', (e) => {
            if (e.target === modal) closeAddFavoriteModal();
        });
    }

    document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape' && modal && !modal.hasAttribute('hidden')) {
            closeAddFavoriteModal();
        }
    });

    if (form) {
        form.addEventListener('submit', (e) => {
            e.preventDefault();
            const titleInput = document.getElementById('fav-title-input');
            const urlInput = document.getElementById('fav-url-input');
            const title = titleInput ? titleInput.value.trim() : '';
            let url = urlInput ? urlInput.value.trim() : '';
            if (!title || !url) return;

            if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(url)) {
                url = 'https://' + url;
            }

            if (!/^https?:\/\//i.test(url)) {
                return;
            }

            sendTakeAction({
                action: 'add_favorite',
                title: title,
                url: url
            });
            closeAddFavoriteModal();
        });
    }
}

function initCustomization() {
    const customizeBtn = document.getElementById('customize-btn');
    const backdrop = document.getElementById('customize-backdrop');
    const drawer = document.getElementById('customize-drawer');
    const closeBtn = document.getElementById('drawer-close-btn');
    const wallpaperEl = document.getElementById('wallpaper');
    const fileInput = document.getElementById('wallpaper-file-input');
    const uploadCustomBtn = document.getElementById('upload-custom-btn');
    const customThumb = document.getElementById('custom-thumb');
    const customCardLabel = document.getElementById('custom-card-label');
    const deleteCustomBtn = document.getElementById('delete-custom-btn');

    if (!customizeBtn || !drawer || !wallpaperEl) return;

    // --- Drawer Visibility ---
    function openDrawer() {
        drawer.classList.add('open');
        if (backdrop) backdrop.classList.add('active');
        drawer.setAttribute('aria-hidden', 'false');
    }

    function closeDrawer() {
        drawer.classList.remove('open');
        if (backdrop) backdrop.classList.remove('active');
        drawer.setAttribute('aria-hidden', 'true');
    }

    customizeBtn.addEventListener('click', openDrawer);
    if (closeBtn) closeBtn.addEventListener('click', closeDrawer);
    if (backdrop) backdrop.addEventListener('click', closeDrawer);
    document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape' && drawer.classList.contains('open')) {
            closeDrawer();
        }
    });

    // --- Wallpaper Management ---
    const allCards = document.querySelectorAll('.wallpaper-card');
    const allowedPresets = new Set(
        Array.from(allCards)
            .map(c => c.dataset.wallpaper)
            .filter(v => v && v !== 'none' && v !== 'custom')
    );

    function updateActiveCard(type, val) {
        allCards.forEach(c => {
            const cardType = c.dataset.wallpaper;
            if (type === 'none' && cardType === 'none') {
                c.classList.add('active');
            } else if (type === 'custom' && cardType === 'custom') {
                c.classList.add('active');
            } else if (type === 'preset' && cardType === val) {
                c.classList.add('active');
            } else {
                c.classList.remove('active');
            }
        });
    }

    function isValidCustomWallpaperUrl(value) {
        if (typeof value !== 'string') return false;
        return /^take:\/\/start\/(?:private_)?custom_wallpaper(?:\?v=\d+)?$/.test(value)
            || /^data:image\/(?:png|jpeg|webp|gif|avif);base64,[A-Za-z0-9+/=]+$/.test(value);
    }

    function applyWallpaper(type, value) {
        if (type === 'none') {
            wallpaperEl.style.backgroundImage = '';
            wallpaperEl.classList.remove('active');
            document.body.classList.remove('has-wallpaper');
            localStorage.setItem('takeweb_wallpaper_type', 'none');
            updateActiveCard('none');
        } else if (type === 'custom' && isValidCustomWallpaperUrl(value)) {
            wallpaperEl.style.backgroundImage = `url("${value}")`;
            wallpaperEl.classList.add('active');
            document.body.classList.add('has-wallpaper');
            localStorage.setItem('takeweb_wallpaper_type', 'custom');
            updateActiveCard('custom');
        } else if (type === 'preset' && value) {
            const normalized = value === 'purple_hills.png' ? 'purple_hills.webp' : value;
            if (!allowedPresets.has(normalized)) {
                applyWallpaper('none');
                return;
            }
            if (normalized.startsWith('gradient:')) {
                wallpaperEl.style.backgroundImage = normalized.substring('gradient:'.length);
            } else {
                wallpaperEl.style.backgroundImage = `url("${normalized}")`;
            }
            wallpaperEl.classList.add('active');
            document.body.classList.add('has-wallpaper');
            localStorage.setItem('takeweb_wallpaper_type', 'preset');
            localStorage.setItem('takeweb_wallpaper_preset_url', normalized);
            updateActiveCard('preset', normalized);
        }
    }

    function refreshCustomThumbnail(dataUrl) {
        if (isValidCustomWallpaperUrl(dataUrl) && customThumb) {
            customThumb.style.backgroundImage = `url("${dataUrl}")`;
            customThumb.innerHTML = '';
            if (customCardLabel) customCardLabel.textContent = tr('startpage.custom_photo_set', 'My photo');
            if (deleteCustomBtn) deleteCustomBtn.style.display = 'flex';
        } else if (customThumb) {
            customThumb.style.backgroundImage = '';
            customThumb.innerHTML = `
                <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <line x1="12" y1="5" x2="12" y2="19"></line>
                    <line x1="5" y1="12" x2="19" y2="12"></line>
                </svg>`;
            if (customCardLabel) customCardLabel.textContent = tr('startpage.custom_photo_add', 'Custom photo');
            if (deleteCustomBtn) deleteCustomBtn.style.display = 'none';
        }
    }

    const savedCustomPhoto = localStorage.getItem('takeweb_custom_wallpaper');
    if (savedCustomPhoto) {
        refreshCustomThumbnail(savedCustomPhoto);
    }

    // Determine initial wallpaper
    const isPrivateSession = document.documentElement.getAttribute('data-private') === 'true' ||
                             document.body.classList.contains('private-session') ||
                             window.location.search.includes('private=1');
    if (isPrivateSession) {
        document.documentElement.setAttribute('data-private', 'true');
        document.body.classList.add('private-session');
    }

    const savedType = localStorage.getItem('takeweb_wallpaper_type');
    if (savedType === 'custom' && savedCustomPhoto) {
        applyWallpaper('custom', savedCustomPhoto);
    } else if (savedType === 'preset') {
        const presetUrl = localStorage.getItem('takeweb_wallpaper_preset_url');
        if (presetUrl) {
            applyWallpaper('preset', presetUrl);
        } else {
            applyWallpaper('none');
        }
    } else if (!savedType && savedCustomPhoto) {
        // Migration from previous setup
        applyWallpaper('custom', savedCustomPhoto);
    } else {
        applyWallpaper('none');
    }

    function applyCustomWallpaperDataUrl(rawData, allowDirectSave) {
        if (!isValidCustomWallpaperUrl(rawData)) return;
        if (allowDirectSave || rawData.startsWith('take://start/')) {
            try {
                localStorage.setItem('takeweb_custom_wallpaper', rawData);
                refreshCustomThumbnail(rawData);
                applyWallpaper('custom', rawData);
                return;
            } catch (err) {
                console.warn('Direct custom wallpaper save failed, downscaling:', err);
                if (rawData.startsWith('take://start/')) return;
            }
        }
        const img = new Image();
        img.onload = () => {
            const attempts = [
                [2560, 0.90],
                [2560, 0.78],
                [1920, 0.78],
                [1600, 0.70],
                [1280, 0.62],
            ];
            const canvas = document.createElement('canvas');
            const ctx = canvas.getContext('2d');
            let savedData = null;

            for (const [maxDim, quality] of attempts) {
                let w = img.width;
                let h = img.height;
                if (w > maxDim || h > maxDim) {
                    if (w > h) {
                        h = Math.round((h * maxDim) / w);
                        w = maxDim;
                    } else {
                        w = Math.round((w * maxDim) / h);
                        h = maxDim;
                    }
                }
                canvas.width = Math.max(1, w);
                canvas.height = Math.max(1, h);
                ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
                const candidate = canvas.toDataURL('image/jpeg', quality);
                try {
                    localStorage.setItem('takeweb_custom_wallpaper', candidate);
                    savedData = candidate;
                    break;
                } catch (err) {
                    console.warn('Wallpaper attempt failed:', maxDim, quality, err);
                }
            }

            if (!savedData) {
                return;
            }

            refreshCustomThumbnail(savedData);
            applyWallpaper('custom', savedData);
        };
        img.onerror = () => {
            console.warn('Could not decode selected custom wallpaper image');
        };
        img.src = rawData;
    }

    window.__takeApplyCustomWallpaper = (dataUrl) => {
        applyCustomWallpaperDataUrl(dataUrl, true);
    };

    // Card click handlers
    allCards.forEach(card => {
        card.addEventListener('click', () => {
            const val = card.dataset.wallpaper;
            if (val === 'none') {
                applyWallpaper('none');
            } else if (val === 'custom') {
                const currentCustom = localStorage.getItem('takeweb_custom_wallpaper');
                if (currentCustom && !card.classList.contains('active')) {
                    applyWallpaper('custom', currentCustom);
                } else if (window.__TAKE_ACTION_TOKEN__) {
                    sendTakeAction({ action: 'pick_custom_wallpaper' });
                } else if (fileInput) {
                    fileInput.click();
                }
            } else {
                applyWallpaper('preset', val);
            }
        });
    });

    // File input fallback outside take:// protocol
    if (fileInput) {
        fileInput.addEventListener('change', (e) => {
            const file = e.target.files && e.target.files[0];
            if (!file) return;

            const reader = new FileReader();
            reader.onload = (loadEvent) => {
                applyCustomWallpaperDataUrl(loadEvent.target.result, false);
            };
            reader.readAsDataURL(file);
            fileInput.value = '';
        });
    }

    // Delete custom photo button
    if (deleteCustomBtn) {
        deleteCustomBtn.addEventListener('click', (e) => {
            e.stopPropagation();
            localStorage.removeItem('takeweb_custom_wallpaper');
            refreshCustomThumbnail(null);
            if (localStorage.getItem('takeweb_wallpaper_type') === 'custom') {
                applyWallpaper('none');
            }
            if (window.__TAKE_ACTION_TOKEN__) {
                sendTakeAction({ action: 'delete_custom_wallpaper' });
            }
        });
    }

    // --- Tile Transparency Slider (Light & Dark Themes) ---
    const transparencySlider = document.getElementById('tile-transparency-slider');
    const transparencyValue = document.getElementById('tile-transparency-value');

    function isLightThemeActive() {
        const attr = document.documentElement.getAttribute('data-theme');
        if (attr === 'light') return true;
        if (attr === 'dark') return false;
        return window.matchMedia && window.matchMedia('(prefers-color-scheme: light)').matches;
    }

    function applyTileTransparency(rawPct, persist = true) {
        const parsed = Number.parseInt(rawPct, 10);
        const pct = Number.isFinite(parsed) ? Math.min(100, Math.max(0, parsed)) : 45;
        const t = pct / 100;
        const rootStyle = document.documentElement.style;
        const isLight = isLightThemeActive();

        let bg;
        let hoverBg;
        let border;
        if (isLight) {
            const bgAlpha = (1.0 - 0.78 * t).toFixed(3);
            const hoverAlpha = Math.min(1.0, (1.0 - 0.78 * t) + 0.14).toFixed(3);
            bg = `rgba(255, 255, 255, ${bgAlpha})`;
            hoverBg = `rgba(255, 255, 255, ${hoverAlpha})`;
            border = pct === 0
                ? 'rgba(0, 0, 0, 0.08)'
                : `rgba(255, 255, 255, ${(0.28 + 0.32 * t).toFixed(2)})`;
        } else {
            const bgAlpha = (0.96 - 0.84 * t).toFixed(3);
            const hoverAlpha = Math.min(1.0, (0.96 - 0.84 * t) + 0.12).toFixed(3);
            bg = `rgba(30, 34, 44, ${bgAlpha})`;
            hoverBg = `rgba(42, 47, 60, ${hoverAlpha})`;
            border = pct === 0
                ? 'rgba(255, 255, 255, 0.10)'
                : `rgba(255, 255, 255, ${(0.10 + 0.12 * t).toFixed(2)})`;
        }

        const blur = pct === 0 ? 'none' : `blur(${Math.round(4 + 8 * t)}px)`;
        rootStyle.setProperty('--tile-bg', bg);
        rootStyle.setProperty('--tile-hover-bg', hoverBg);
        rootStyle.setProperty('--tile-border', border);
        rootStyle.setProperty('--tile-blur', blur);
        rootStyle.setProperty('--slider-pct', `${pct}%`);

        if (transparencySlider && transparencySlider.value !== String(pct)) {
            transparencySlider.value = String(pct);
        }
        if (transparencyValue) {
            transparencyValue.textContent = `${pct}%`;
        }
        if (persist) {
            try {
                localStorage.setItem('takeweb_tile_transparency', String(pct));
            } catch (_) {}
        }
    }

    const savedTransparency = localStorage.getItem('takeweb_tile_transparency');
    applyTileTransparency(savedTransparency === null ? 45 : savedTransparency, false);

    if (transparencySlider) {
        transparencySlider.addEventListener('input', () => {
            applyTileTransparency(transparencySlider.value, false);
        });
        transparencySlider.addEventListener('change', () => {
            applyTileTransparency(transparencySlider.value, true);
        });
    }

    new MutationObserver((mutations) => {
        for (const m of mutations) {
            if (m.attributeName === 'data-theme') {
                const cur = localStorage.getItem('takeweb_tile_transparency');
                applyTileTransparency(cur === null ? 45 : cur, false);
                break;
            }
        }
    }).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });

    // --- Section Toggles ---
    const sections = [
        { id: 'section-favorites', toggleId: 'toggle-favorites', key: 'takeweb_show_favorites' },
        { id: 'section-privacy', toggleId: 'toggle-privacy', key: 'takeweb_show_privacy' },
        { id: 'section-reading', toggleId: 'toggle-reading', key: 'takeweb_show_reading' }
    ];

    sections.forEach(({ id, toggleId, key }) => {
        const secEl = document.getElementById(id);
        const toggleEl = document.getElementById(toggleId);
        if (!secEl || !toggleEl) return;

        // Restore saved preference (default to true)
        const savedVal = localStorage.getItem(key);
        const isVisible = savedVal === null ? true : savedVal === '1';
        toggleEl.checked = isVisible;
        secEl.style.display = isVisible ? '' : 'none';

        toggleEl.addEventListener('change', () => {
            const checked = toggleEl.checked;
            localStorage.setItem(key, checked ? '1' : '0');
            secEl.style.display = checked ? '' : 'none';
        });
    });
}

function normalizeUrl(url) {
    try {
        let raw = (url || '').trim();
        if (!raw.includes('://')) raw = 'https://' + raw;
        const u = new URL(raw);
        return (u.origin + u.pathname).replace(/\/$/, '');
    } catch (_) {
        return url;
    }
}

function getDomainKey(url) {
    try {
        let raw = (url || '').trim();
        if (!raw.includes('://')) raw = 'https://' + raw;
        const host = new URL(raw).hostname.toLowerCase().replace(/^www\./, '');
        if (host === 'apple.com' || host.endsWith('.apple.com')) return 'apple.com';
        if (host === 'google.com' || host.endsWith('.google.com') || host.startsWith('google.')) return 'google.com';
        if (host === 'github.com' || host.endsWith('.github.com')) return 'github.com';
        if (host === 'duckduckgo.com' || host.endsWith('.duckduckgo.com') || host === 'ddg.gg') return 'duckduckgo.com';
        return host;
    } catch (_) {
        return url;
    }
}

function attachFavoritesDragAndDrop(grid) {
    if (!grid || grid.dataset.dndBound) return;
    grid.dataset.dndBound = '1';

    grid.querySelectorAll('a.favorite-item').forEach((a) => {
        a.draggable = false;
    });

    let activeDrag = null;
    let suppressClickUntil = 0;

    const getOrder = () => Array.from(grid.querySelectorAll('a.favorite-item[data-fav-id]'))
        .map(el => el.dataset.favId);

    grid.addEventListener('dragstart', (e) => {
        if (e.target.closest('a.favorite-item')) {
            e.preventDefault();
        }
    });

    grid.addEventListener('pointerdown', (e) => {
        if (e.button !== 0 || activeDrag) return;
        if (e.target.closest('.favorite-delete-btn') || e.target.closest('.add-favorite-btn')) return;
        const item = e.target.closest('a.favorite-item[data-fav-id]');
        if (!item || !grid.contains(item)) return;

        activeDrag = {
            item,
            pointerId: e.pointerId,
            startX: e.clientX,
            startY: e.clientY,
            started: false,
            ghost: null,
            initialOrder: getOrder(),
        };
    });

    window.addEventListener('pointermove', (e) => {
        if (!activeDrag || e.pointerId !== activeDrag.pointerId) return;
        const dx = e.clientX - activeDrag.startX;
        const dy = e.clientY - activeDrag.startY;

        if (!activeDrag.started) {
            if (Math.hypot(dx, dy) < 5) return;
            activeDrag.started = true;

            const rect = activeDrag.item.getBoundingClientRect();
            const ghost = activeDrag.item.cloneNode(true);
            ghost.classList.remove('dragging');
            ghost.classList.add('favorite-drag-ghost');
            ghost.draggable = false;
            ghost.querySelectorAll('.favorite-delete-btn').forEach(btn => btn.remove());
            ghost.style.left = `${rect.left}px`;
            ghost.style.top = `${rect.top}px`;
            ghost.style.width = `${rect.width}px`;
            ghost.style.height = `${rect.height}px`;
            document.body.appendChild(ghost);
            activeDrag.ghost = ghost;
            activeDrag.item.classList.add('dragging');
        }

        e.preventDefault();
        if (activeDrag.ghost) {
            activeDrag.ghost.style.transform = `translate3d(${dx}px, ${dy}px, 0) scale(1.03)`;
        }

        const hit = document.elementFromPoint(e.clientX, e.clientY);
        const target = hit && hit.closest('a.favorite-item[data-fav-id]');
        if (!target || target === activeDrag.item || !grid.contains(target)) return;

        const targetRect = target.getBoundingClientRect();
        const after = e.clientX > targetRect.left + targetRect.width / 2;
        const refNode = after ? target.nextElementSibling : target;
        if (refNode !== activeDrag.item && refNode !== activeDrag.item.nextElementSibling) {
            grid.insertBefore(activeDrag.item, refNode);
        }
        const addBtn = grid.querySelector('#add-favorite-btn');
        if (addBtn && grid.lastElementChild !== addBtn) {
            grid.appendChild(addBtn);
        }
    });

    const finishDrag = (e, cancelled) => {
        if (!activeDrag || e.pointerId !== activeDrag.pointerId) return;
        const { item, started, ghost, initialOrder } = activeDrag;
        activeDrag = null;
        if (!started) return;

        if (ghost) ghost.remove();
        item.classList.remove('dragging');
        suppressClickUntil = Date.now() + 200;

        if (cancelled) return;
        const nextOrder = getOrder();
        const changed = nextOrder.length === initialOrder.length
            && nextOrder.some((id, idx) => id !== initialOrder[idx]);
        if (changed) {
            const orderedIds = nextOrder
                .map(id => Number(id))
                .filter(id => Number.isInteger(id) && id > 0);
            if (orderedIds.length > 0) {
                sendTakeAction({ action: 'reorder_favorites', ids: orderedIds });
            }
        }
    };

    window.addEventListener('pointerup', (e) => finishDrag(e, false));
    window.addEventListener('pointercancel', (e) => finishDrag(e, true));

    grid.addEventListener('click', (e) => {
        if (Date.now() < suppressClickUntil) {
            e.preventDefault();
            e.stopPropagation();
        }
    }, true);
}

function renderFavorites(favorites) {
    const grid = document.getElementById('favorites-grid');
    if (!grid) return;

    // Static entries carry the brand SVG icons; reuse them when the URL matches.
    if (!grid.dataset.templates) {
        const templates = Object.create(null);
        grid.querySelectorAll('a.favorite-item').forEach((a) => {
            const icon = a.querySelector('.squircle-icon');
            if (icon) {
                const href = a.getAttribute('href');
                templates[normalizeUrl(href)] = icon.outerHTML;
                templates[getDomainKey(href)] = icon.outerHTML;
            }
        });
        window.__favoriteIcons = templates;
        grid.dataset.templates = '1';
    }

    grid.textContent = '';
    for (const fav of favorites) {
        if (!fav || !fav.url || !/^https?:\/\//i.test(fav.url)) continue;
        const a = document.createElement('a');
        a.className = 'favorite-item';
        a.href = fav.url;
        a.draggable = false;
        if (fav.id !== undefined && fav.id !== null) {
            a.dataset.favId = String(fav.id);
        }
        a.dataset.favUrl = fav.url;

        const delBtn = document.createElement('button');
        delBtn.type = 'button';
        delBtn.className = 'favorite-delete-btn';
        delBtn.title = tr('sidebar.remove_bookmark', 'Remove bookmark');
        delBtn.setAttribute('aria-label', tr('sidebar.remove_bookmark', 'Remove bookmark'));
        delBtn.innerHTML = `
            <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round">
                <line x1="18" y1="6" x2="6" y2="18"></line>
                <line x1="6" y1="6" x2="18" y2="18"></line>
            </svg>
        `;
        delBtn.addEventListener('click', (e) => {
            e.preventDefault();
            e.stopPropagation();
            sendTakeAction({
                action: 'delete_favorite',
                id: fav.id,
                url: fav.url,
                title: fav.title
            });
            a.remove();
        });
        a.appendChild(delBtn);

        const createMonogram = () => {
            const icon = document.createElement('div');
            icon.className = 'squircle-icon';
            icon.textContent = (fav.title || '?').trim().charAt(0).toUpperCase();
            icon.style.fontSize = '26px';
            icon.style.fontWeight = '600';
            return icon;
        };

        const known = window.__favoriteIcons
            ? (window.__favoriteIcons[normalizeUrl(fav.url)] || window.__favoriteIcons[getDomainKey(fav.url)])
            : null;
        if (known) {
            const temp = document.createElement('div');
            temp.innerHTML = known;
            const iconNode = temp.firstElementChild;
            if (iconNode) a.appendChild(iconNode);
        } else if (fav.favicon_url) {
            const icon = document.createElement('div');
            icon.className = 'squircle-icon';
            const img = document.createElement('img');
            img.src = fav.favicon_url;
            img.alt = '';
            img.decoding = 'async';
            img.onerror = () => {
                icon.replaceWith(createMonogram());
            };
            icon.appendChild(img);
            a.appendChild(icon);
        } else {
            a.appendChild(createMonogram());
        }

        const label = document.createElement('span');
        label.className = 'favorite-label';
        label.textContent = fav.title;
        a.appendChild(label);
        grid.appendChild(a);
    }

    const addBtn = document.createElement('button');
    addBtn.className = 'favorite-item add-favorite-btn';
    addBtn.type = 'button';
    addBtn.id = 'add-favorite-btn';
    addBtn.title = tr('startpage.add_favorite', 'Add');
    addBtn.innerHTML = `
        <div class="squircle-icon">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round">
                <line x1="12" y1="5" x2="12" y2="19"></line>
                <line x1="5" y1="12" x2="19" y2="12"></line>
            </svg>
        </div>
    `;
    const addLabel = document.createElement('span');
    addLabel.className = 'favorite-label';
    addLabel.textContent = tr('startpage.add_favorite', 'Add');
    addBtn.appendChild(addLabel);
    addBtn.addEventListener('click', (e) => {
        e.preventDefault();
        openAddFavoriteModal();
    });
    grid.appendChild(addBtn);
    attachFavoritesDragAndDrop(grid);
}

function createReadingCard({ title, preview, domain, emptyIds }) {
    const card = document.createElement('div');
    card.className = 'glass-card reading-item';
    card.innerHTML = `
        <div class="reading-thumb">
            <svg viewBox="0 0 24 24">
                <path d="M19 3H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm-5 14H7v-2h7v2zm3-4H7v-2h10v2zm0-4H7V7h10v2z"/>
            </svg>
        </div>
    `;

    const details = document.createElement('div');
    details.className = 'reading-details';

    const titleEl = document.createElement('div');
    titleEl.className = 'reading-title';
    titleEl.textContent = title;

    const previewEl = document.createElement('div');
    previewEl.className = 'reading-preview';
    previewEl.textContent = preview;

    const domainEl = document.createElement('div');
    domainEl.className = 'reading-domain';
    domainEl.textContent = domain;

    if (emptyIds) {
        titleEl.id = 'reading-title';
        previewEl.id = 'reading-preview';
        domainEl.id = 'reading-domain';
    }

    details.append(titleEl, previewEl, domainEl);
    card.appendChild(details);
    return card;
}

function renderReadingList(items) {
    const section = document.getElementById('section-reading');
    const container = document.getElementById('reading-list-container');
    if (!container) return;

    container.innerHTML = '';
    const list = Array.isArray(items) ? items.filter(it => it && it.url && /^https?:\/\//i.test(it.url)) : [];

    if (list.length === 0) {
        const card = createReadingCard({
            title: tr('startpage.reading_list_empty', 'Reading list is empty'),
            preview: tr('startpage.reading_list_empty_hint', 'Add pages via Ctrl+Shift+D.'),
            domain: '',
            emptyIds: true,
        });
        card.id = 'reading-card';
        card.style.cursor = 'default';
        container.appendChild(card);
    } else {
        for (const item of list) {
            const card = createReadingCard({
                title: item.title || item.domain || item.url,
                preview: item.preview_text || '',
                domain: item.domain || '',
                emptyIds: false,
            });
            card.style.cursor = 'pointer';
            card.addEventListener('click', () => {
                window.location.href = item.url;
            });
            container.appendChild(card);
        }
    }

    const userPref = localStorage.getItem('takeweb_show_reading');
    const isAllowed = userPref === null ? true : userPref === '1';
    if (section) {
        section.style.display = isAllowed ? '' : 'none';
    }
    container.style.display = isAllowed ? 'flex' : 'none';
}

let startpageI18n = (typeof window !== 'undefined' && window.__TAKEWEB_I18N__) || null;
if (!startpageI18n && typeof document !== 'undefined') {
    try {
        const dataEl = document.getElementById('takeweb-i18n-data');
        if (dataEl && dataEl.textContent) {
            startpageI18n = JSON.parse(dataEl.textContent);
        }
    } catch (_) {}
}
if (!startpageI18n) {
    fetch('take://locales/current.json')
        .then(r => r.json())
        .then(data => { startpageI18n = data; })
        .catch(() => {});
}

function tr(key, fallback) {
    if (!startpageI18n) return fallback;
    const parts = key.split('.');
    let cur = startpageI18n;
    for (const p of parts) {
        if (!cur || typeof cur !== 'object') return fallback;
        cur = cur[p];
    }
    return typeof cur === 'string' ? cur : fallback;
}

// Callback when Rust backend sends updated privacy and favorites data
window.updateStartPageData = function(data) {
    if (!data) return;

    if (data.tracker_count !== undefined) {
        const countEl = document.getElementById('tracker-count');
        const textEl = document.getElementById('privacy-text');
        const total = data.tracker_count;
        if (countEl) countEl.textContent = total;
        if (textEl) {
            if (total > 0) {
                const tmpl = tr('startpage.privacy_blocked_some', 'TakeWeb prevented surveillance ({count} network trackers in 7 days).');
                textEl.textContent = tmpl.replace('{count}', total);
            } else {
                textEl.textContent = tr('startpage.privacy_blocked_none', 'No trackers blocked yet.');
            }
        }
    }

    if (Array.isArray(data.favorites)) {
        renderFavorites(data.favorites);
    }

    const readingItems = Array.isArray(data.reading_items)
        ? data.reading_items
        : (data.reading_item ? [data.reading_item] : []);
    renderReadingList(readingItems);
};
