    // --- 4. Screen Size & Display Geometry (Standard 1920x1080 @ 24-bit) ---
    if (typeof Screen !== 'undefined') {
        definePropertyStealth(Screen.prototype, 'width', 1920);
        definePropertyStealth(Screen.prototype, 'height', 1080);
        definePropertyStealth(Screen.prototype, 'availWidth', 1920);
        definePropertyStealth(Screen.prototype, 'availHeight', 1055);
        definePropertyStealth(Screen.prototype, 'colorDepth', 24);
        definePropertyStealth(Screen.prototype, 'pixelDepth', 24);
    }

    try {
        Object.defineProperty(window, 'outerWidth', {
            get: registerNative(function() { return window.innerWidth || 1920; }, 'get outerWidth'),
            enumerable: true,
            configurable: true
        });
        Object.defineProperty(window, 'outerHeight', {
            get: registerNative(function() { return window.innerHeight || 1080; }, 'get outerHeight'),
            enumerable: true,
            configurable: true
        });
        definePropertyStealth(window, 'screenX', 0);
        definePropertyStealth(window, 'screenY', 0);
        definePropertyStealth(window, 'screenLeft', 0);
        definePropertyStealth(window, 'screenTop', 0);
        definePropertyStealth(window, 'devicePixelRatio', 1);
    } catch (_) {}

    try {
        if (typeof ScreenOrientation !== 'undefined' && ScreenOrientation.prototype) {
            definePropertyStealth(ScreenOrientation.prototype, 'type', 'landscape-primary');
            definePropertyStealth(ScreenOrientation.prototype, 'angle', 0);
        }
        if (typeof screen !== 'undefined' && screen.orientation) {
            if (Object.prototype.hasOwnProperty.call(screen.orientation, 'type')) {
                definePropertyStealth(screen.orientation, 'type', 'landscape-primary');
            }
            if (Object.prototype.hasOwnProperty.call(screen.orientation, 'angle')) {
                definePropertyStealth(screen.orientation, 'angle', 0);
            }
        }
    } catch (_) {}

    // --- 4b. CSS Media Query Normalization (window.matchMedia) ---
    if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
        const origMatchMedia = window.matchMedia;
        const evalSpoofedMedia = (queryStr) => {
            if (typeof queryStr !== 'string') return null;
            const q = queryStr.trim().toLowerCase();
            if (!q || q.includes(',')) return null;
            const clauses = [];
            const re = /\(\s*([a-z-]+)\s*:\s*([^)]+)\s*\)/g;
            let m;
            while ((m = re.exec(q)) !== null) {
                clauses.push([m[1].trim(), m[2].trim()]);
            }
            if (clauses.length === 0) return null;
            const parsePx = (v) => {
                const n = parseFloat(v);
                if (!Number.isFinite(n)) return null;
                if (v.endsWith('em') || v.endsWith('rem')) return n * 16;
                if (v.endsWith('px') || String(n) === v) return n;
                return null;
            };
            const parseDpr = (v) => {
                const n = parseFloat(v);
                if (!Number.isFinite(n)) return null;
                if (v.endsWith('dppx') || v.endsWith('x') || String(n) === v) return n;
                if (v.endsWith('dpi')) return n / 96;
                if (v.endsWith('dpcm')) return n / 37.79527559;
                return null;
            };
            const parseRatio = (v) => {
                const parts = v.split('/');
                if (parts.length === 2) {
                    const a = parseFloat(parts[0]);
                    const b = parseFloat(parts[1]);
                    return (a > 0 && b > 0) ? (a / b) : null;
                }
                const f = parseFloat(v);
                return Number.isFinite(f) ? f : null;
            };

            let touched = false;
            let allMatch = true;
            const stripped = q.replace(/\b(?:only\s+|not\s+)?(?:all|screen)\b/g, '').replace(/\band\b/g, '').replace(/\(\s*[a-z-]+\s*:[^)]+\)/g, '').trim();
            if (stripped.length > 0 || /\bnot\b/.test(q)) return null;

            for (const [feat, val] of clauses) {
                let res = null;
                if (feat === 'device-width' || feat === 'min-device-width' || feat === 'max-device-width') {
                    const px = parsePx(val);
                    if (px === null) return null;
                    res = feat === 'device-width' ? (1920 === px) : (feat.startsWith('min') ? (1920 >= px) : (1920 <= px));
                } else if (feat === 'device-height' || feat === 'min-device-height' || feat === 'max-device-height') {
                    const px = parsePx(val);
                    if (px === null) return null;
                    res = feat === 'device-height' ? (1080 === px) : (feat.startsWith('min') ? (1080 >= px) : (1080 <= px));
                } else if (feat === 'device-aspect-ratio' || feat === 'min-device-aspect-ratio' || feat === 'max-device-aspect-ratio') {
                    const r = parseRatio(val);
                    if (r === null) return null;
                    const targetR = 1920 / 1080;
                    res = feat === 'device-aspect-ratio' ? (Math.abs(targetR - r) < 0.01) : (feat.startsWith('min') ? (targetR >= r - 0.001) : (targetR <= r + 0.001));
                } else if (feat === 'resolution' || feat === 'min-resolution' || feat === 'max-resolution' ||
                    feat === '-webkit-device-pixel-ratio' || feat === '-webkit-min-device-pixel-ratio' || feat === '-webkit-max-device-pixel-ratio') {
                    const d = parseDpr(val);
                    if (d === null) return null;
                    res = (feat === 'resolution' || feat === '-webkit-device-pixel-ratio')
                        ? (Math.abs(1 - d) < 0.001)
                        : (feat.includes('min') ? (1 >= d - 0.001) : (1 <= d + 0.001));
                } else if (feat === 'color' || feat === 'min-color' || feat === 'max-color') {
                    const c = parseFloat(val);
                    if (!Number.isFinite(c)) return null;
                    res = feat === 'color' ? (8 === c) : (feat.startsWith('min') ? (8 >= c) : (8 <= c));
                } else if (feat === 'orientation') {
                    if (val !== 'landscape' && val !== 'portrait') return null;
                    res = (val === 'landscape');
                } else if (feat === 'pointer' || feat === 'any-pointer') {
                    res = (val === 'fine');
                } else if (feat === 'hover' || feat === 'any-hover') {
                    res = (val === 'hover');
                } else if (STRICT_FP_MODE && feat === 'prefers-color-scheme') {
                    res = (val === 'light');
                } else {
                    const single = origMatchMedia.call(window, '(' + feat + ':' + val + ')');
                    res = Boolean(single && single.matches);
                }
                if (res === null) return null;
                if (feat === 'device-width' || feat === 'min-device-width' || feat === 'max-device-width' ||
                    feat === 'device-height' || feat === 'min-device-height' || feat === 'max-device-height' ||
                    feat === 'device-aspect-ratio' || feat === 'min-device-aspect-ratio' || feat === 'max-device-aspect-ratio' ||
                    feat === 'resolution' || feat === 'min-resolution' || feat === 'max-resolution' ||
                    feat === 'orientation' || feat === 'pointer' || feat === 'any-pointer' ||
                    feat === 'hover' || feat === 'any-hover' ||
                    (feat.startsWith('-webkit-') && feat.includes('device-pixel-ratio')) ||
                    (STRICT_FP_MODE && feat === 'prefers-color-scheme')) {
                    touched = true;
                }
                if (!res) allMatch = false;
            }
            return touched ? allMatch : null;
        };

        const hookedMatchMedia = function(query) {
            const mql = origMatchMedia.apply(this, arguments);
            try {
                const overrideMatch = evalSpoofedMedia(query);
                if (overrideMatch !== null && mql && typeof mql === 'object') {
                    Object.defineProperty(mql, 'matches', {
                        get: registerNative(function() { return overrideMatch; }, 'get matches'),
                        configurable: true,
                        enumerable: true
                    });
                }
            } catch (_) {}
            return mql;
        };
        window.matchMedia = registerNative(hookedMatchMedia, 'matchMedia', origMatchMedia);
    }

    // --- Defense Telemetry & Coalesced IPC Batching via Isolated World Bridge ---
    const BRIDGE_TOKEN = "/*__TAKE_BRIDGE_TOKEN__*/";
    const BRIDGE_CH = '__take_bridge_' + (BRIDGE_TOKEN && BRIDGE_TOKEN.indexOf('__TAKE_') === -1 && BRIDGE_TOKEN.length >= 24 ? BRIDGE_TOKEN.slice(0, 24) : 'fallback');
    const NativeCustomEvent = typeof CustomEvent === 'function' ? CustomEvent : null;
    const nativeDispatchEvent = (typeof EventTarget !== 'undefined' && EventTarget.prototype && typeof EventTarget.prototype.dispatchEvent === 'function')
        ? EventTarget.prototype.dispatchEvent
        : (typeof window !== 'undefined' && typeof window.dispatchEvent === 'function' ? window.dispatchEvent : null);

    function sendInternalIpc(type, payload) {
        try {
            if (typeof window !== 'undefined' && nativeDispatchEvent && NativeCustomEvent) {
                const init = nativeAssign(nativeCreate(null), {
                    detail: { type: type, payload: payload },
                    bubbles: false,
                    cancelable: false,
                    composed: false
                });
                const ev = new NativeCustomEvent(BRIDGE_CH, init);
                nativeDispatchEvent.call(window, ev);
            }
        } catch (_) {}
    }

    const fpCounters = {
        canvas: 0,
        webgl: 0,
        audio: 0,
        fonts: 0,
        webrtc: 0,
        timers: 0
    };
    const nativeSetTimeout = typeof window !== 'undefined' && window.setTimeout
        ? window.setTimeout.bind(window)
        : setTimeout;
    const nativeClearTimeout = typeof window !== 'undefined' && window.clearTimeout
        ? window.clearTimeout.bind(window)
        : clearTimeout;
    let fpFlushTimer = null;
    let inRecordDefense = false;
    let timerHitsInWindow = 0;

    function recordDefense(vector, count) {
        if (!vector) return;
        fpCounters[vector] = (fpCounters[vector] || 0) + (count || 1);
        if (!fpFlushTimer && !inRecordDefense) {
            inRecordDefense = true;
            try {
                fpFlushTimer = nativeSetTimeout(flushFingerprintBatch, 2500);
            } finally {
                inRecordDefense = false;
            }
        }
    }

    function flushFingerprintBatch() {
        if (fpFlushTimer) {
            nativeClearTimeout(fpFlushTimer);
            fpFlushTimer = null;
        }
        timerHitsInWindow = 0;
        for (const [vec, cnt] of nativeEntries(fpCounters)) {
            if (cnt > 0) {
                sendInternalIpc('fingerprintDefended', {
                    vector: vec,
                    count: cnt
                });
                fpCounters[vec] = 0;
            }
        }
    }

    if (typeof window !== 'undefined') {
        window.addEventListener('pagehide', flushFingerprintBatch, { capture: true, passive: true });
        window.addEventListener('visibilitychange', function() {
            if (document.visibilityState === 'hidden') {
                flushFingerprintBatch();
            }
        }, { capture: true, passive: true });
    }

