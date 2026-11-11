(function() {
    'use strict';
    // Injected by BrowserEngine at runtime or fallback seed
    const SESSION_SALT = "/*__TAKE_SESSION_SECRET__*/";
    const FP_DISABLED_DOMAINS = /*__TAKE_FP_DISABLED_DOMAINS__*/[];
    const ADBLOCK_DISABLED_DOMAINS = /*__TAKE_ADBLOCK_DISABLED_DOMAINS__*/[];

    function isCurrentDomainExcepted(list) {
        if (!Array.isArray(list) || list.length === 0) return false;
        try {
            const host = (window.location && window.location.hostname) ? window.location.hostname.toLowerCase() : '';
            if (!host) return false;
            for (let i = 0; i < list.length; i++) {
                const d = list[i];
                if (host === d || host.endsWith('.' + d)) return true;
            }
        } catch (_) {}
        return false;
    }

    if (isCurrentDomainExcepted(FP_DISABLED_DOMAINS)) {
        return;
    }

    // --- Private WeakSets for Tracking Farbled Objects without Global DOM Leaks ---
    const farbledCanvases = new WeakSet();
    const farbledBuffers = new WeakSet();
    const farbledDestinations = new WeakSet();

    // --- Stealth Helper: Preserves native toString behavior for overridden functions ---
    const overriddenFns = new WeakMap();
    const origToString = Function.prototype.toString;

    function registerNative(fn, name, origFn) {
        const wrapper = {
            [name](...args) {
                return fn.apply(this, args);
            }
        }[name];
        const targetLen = origFn && typeof origFn.length === 'number' ? origFn.length : fn.length;
        try {
            Object.defineProperty(wrapper, 'length', { value: targetLen, configurable: true });
        } catch (_) {}
        overriddenFns.set(wrapper, `function ${name}() { [native code] }`);
        overriddenFns.set(fn, `function ${name}() { [native code] }`);
        return wrapper;
    }

    const stealthToString = {
        toString() {
            if (typeof this !== 'function') {
                throw new TypeError("Function.prototype.toString requires that 'this' be a Function");
            }
            if (overriddenFns.has(this)) {
                return overriddenFns.get(this);
            }
            return origToString.apply(this, arguments);
        }
    }.toString;

    overriddenFns.set(stealthToString, 'function toString() { [native code] }');

    try {
        Object.defineProperty(Function.prototype, 'toString', {
            value: stealthToString,
            writable: true,
            enumerable: false,
            configurable: true
        });
    } catch (_) {
        Function.prototype.toString = stealthToString;
    }

    function definePropertyStealth(obj, prop, value) {
        try {
            const gname = 'get ' + prop;
            const getter = {
                [gname]() { return value; }
            }[gname];
            const wrapped = registerNative(getter, gname);
            Object.defineProperty(obj, prop, {
                get: wrapped,
                enumerable: true,
                configurable: true
            });
        } catch (_) {}
    }

    // --- Domain-Bound Deterministic PRNG (Farbling) ---
    // Generates subtle, deterministic noise per first-party domain.
    // Within the same origin: run 1 === run 2 (guarantees canvas/webgl test consistency).
    // Across different origins: origin A !== origin B (satisfies first-party isolation / randomization).
    // Keyed with unguessable cryptographic SESSION_SALT to prevent trackers from reversing noise.
    function getDomainSeed() {
        let hostname = '';
        try {
            hostname = (window.location && window.location.hostname) ? window.location.hostname : '';
        } catch (_) {}
        // FNV-1a 32-bit hash with session key prefix
        let hash = 2166136261;
        const key = SESSION_SALT + ':' + hostname;
        for (let i = 0; i < key.length; i++) {
            hash ^= key.charCodeAt(i);
            hash = Math.imul(hash, 16777619);
        }
        return hash >>> 0;
    }

    // Mulberry32 fast PRNG
    function createPrng(seed) {
        let s = seed >>> 0;
        return function() {
            s = (s + 0x6D2B79F5) | 0;
            let t = Math.imul(s ^ (s >>> 15), 1 | s);
            t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
            return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
        };
    }

    // --- 1. User-Agent & Platform Spoofing (macOS Safari 18.2) ---
    const TARGET_UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15";
    const TARGET_APP_VERSION = "5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.2 Safari/605.1.15";

    if (typeof Navigator !== 'undefined') {
        definePropertyStealth(Navigator.prototype, 'userAgent', TARGET_UA);
        definePropertyStealth(Navigator.prototype, 'appVersion', TARGET_APP_VERSION);
        definePropertyStealth(Navigator.prototype, 'platform', 'MacIntel');
        definePropertyStealth(Navigator.prototype, 'vendor', 'Apple Computer, Inc.');
        definePropertyStealth(Navigator.prototype, 'oscpu', undefined);

        // Fixed hardwareConcurrency (8 cores) and deviceMemory (8 GB) to mask real hardware
        definePropertyStealth(Navigator.prototype, 'hardwareConcurrency', 8);
        definePropertyStealth(Navigator.prototype, 'deviceMemory', 8);
        definePropertyStealth(Navigator.prototype, 'maxTouchPoints', 0);
        definePropertyStealth(Navigator.prototype, 'language', window.__TAKE_LANG__ || '/*__TAKE_NAV_LANG__*/' || 'en-US');
        definePropertyStealth(Navigator.prototype, 'languages', Object.freeze(window.__TAKE_LANGS__ || /*__TAKE_NAV_LANGS__*/));
    }

    if (typeof navigator !== 'undefined') {
        definePropertyStealth(navigator, 'hardwareConcurrency', 8);
        definePropertyStealth(navigator, 'deviceMemory', 8);
        definePropertyStealth(navigator, 'maxTouchPoints', 0);
    }

    // --- 2. Touch Support Normalization (Desktop macOS Safari has 0 touchpoints & no TouchEvent/ontouchstart) ---
    try {
        if (typeof navigator !== 'undefined') {
            Object.defineProperty(navigator, 'maxTouchPoints', {
                get: registerNative(function() { return 0; }, 'get maxTouchPoints'),
                enumerable: true,
                configurable: true
            });
        }
    } catch (_) {}

    try {
        Object.defineProperty(window, 'TouchEvent', {
            get: registerNative(function() { return undefined; }, 'get TouchEvent'),
            set: function() {},
            configurable: true,
            enumerable: false
        });
    } catch (_) {}

    // Ensure ontouchstart is NOT in window (standard desktop Safari/Chrome)
    try {
        delete window.ontouchstart;
        delete window.ontouchend;
        delete window.ontouchmove;
        delete window.ontouchcancel;
        delete Window.prototype.ontouchstart;
        delete Window.prototype.ontouchend;
        delete Window.prototype.ontouchmove;
        delete Window.prototype.ontouchcancel;
        if ('DocumentTouch' in window) {
            delete window.DocumentTouch;
        }
    } catch (_) {}

    // On macOS Safari desktop, document.createEvent("TouchEvent") throws NotSupportedError
    if (typeof document !== 'undefined' && document.createEvent) {
        const origCreateEvent = document.createEvent;
        const hookedCreateEvent = function(type) {
            if (typeof type === 'string' && (type.toLowerCase() === 'touchevent' || type.toLowerCase().includes('touch'))) {
                throw new DOMException('The operation is not supported.', 'NotSupportedError');
            }
            return origCreateEvent.apply(this, arguments);
        };
        document.createEvent = registerNative(hookedCreateEvent, 'createEvent');
    }

    // --- 3. Time Zone & Date Masking ("America/New_York", EST/EDT) ---
    if (typeof Intl !== 'undefined' && Intl.DateTimeFormat) {
        const origResolvedOptions = Intl.DateTimeFormat.prototype.resolvedOptions;
        const hookedResolvedOptions = function() {
            const opts = origResolvedOptions.apply(this, arguments);
            opts.timeZone = 'America/New_York';
            return opts;
        };
        Intl.DateTimeFormat.prototype.resolvedOptions = registerNative(hookedResolvedOptions, 'resolvedOptions');
    }

    if (typeof Date !== 'undefined') {
        const origGetTimezoneOffset = Date.prototype.getTimezoneOffset;
        const hookedGetTimezoneOffset = function() {
            // America/New_York offset: 240 min (EDT, Daylight) or 300 min (EST, Standard)
            const month = this.getUTCMonth();
            return (month >= 2 && month <= 10) ? 240 : 300;
        };
        Date.prototype.getTimezoneOffset = registerNative(hookedGetTimezoneOffset, 'getTimezoneOffset');
    }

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

    // --- Defense Telemetry & Coalesced IPC Batching via Isolated World Bridge ---
    const BRIDGE_CH = '__take_bridge_' + (SESSION_SALT && SESSION_SALT.length >= 24 ? SESSION_SALT.slice(0, 24) : 'fallback');

    function sendInternalIpc(type, payload) {
        if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers[type]) {
            try {
                window.webkit.messageHandlers[type].postMessage(JSON.stringify(payload));
                return;
            } catch (_) {}
        }
        try {
            if (typeof window !== 'undefined' && window.dispatchEvent && typeof CustomEvent === 'function') {
                const ev = new CustomEvent(BRIDGE_CH, {
                    detail: { type: type, payload: payload }
                });
                window.dispatchEvent(ev);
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
    let fpFlushTimer = null;
    let timerHitsInWindow = 0;

    function recordDefense(vector, count) {
        if (!vector) return;
        fpCounters[vector] = (fpCounters[vector] || 0) + (count || 1);
        if (!fpFlushTimer) {
            fpFlushTimer = setTimeout(flushFingerprintBatch, 2500);
        }
    }

    function flushFingerprintBatch() {
        if (fpFlushTimer) {
            clearTimeout(fpFlushTimer);
            fpFlushTimer = null;
        }
        timerHitsInWindow = 0;
        for (const [vec, cnt] of Object.entries(fpCounters)) {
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

    // --- 5. Lightweight Font Enumeration Shield ---
    // Restricts FontFaceSet.check and Local Font Access API to the base macOS web-safe font set.
    // DOM geometry getters and CSS style setters are left unhooked to preserve native C++ layout speed.
    const ALLOWED_MACOS_FONTS = new Set([
        'arial', 'courier', 'courier new', 'times', 'times new roman',
        'helvetica', 'helvetica neue', 'georgia', 'verdana', 'trebuchet ms',
        'palatino', 'palatino linotype', 'lucida grande', 'gill sans',
        'optima', 'futura', 'baskerville', 'american typewriter',
        'menlo', 'monaco', 'sf pro', 'sf pro text', 'sf pro display', 'sf mono',
        'sans-serif', 'serif', 'monospace', 'system-ui', 'cursive', 'fantasy',
        'apple-system', '-apple-system', 'blinkmacsystemfont'
    ]);

    if (typeof document !== 'undefined' && document.fonts && document.fonts.check) {
        const origFontsCheck = document.fonts.check;
        const hookedFontsCheck = function(font, text) {
            if (typeof font === 'string') {
                const parts = font.toLowerCase().split(',');
                for (let i = 0; i < parts.length; i++) {
                    const tokens = parts[i].trim().split(/\s+/);
                    let fam = parts[i].trim();
                    for (let j = 0; j < tokens.length; j++) {
                        if (/^\d+(?:\.\d+)?(?:px|pt|em|rem|%|vh|vw)$/.test(tokens[j])) {
                            fam = tokens.slice(j + 1).join(' ');
                            break;
                        }
                    }
                    fam = fam.replace(/^['"]+|['"]+$/g, '').trim();
                    if (fam && !ALLOWED_MACOS_FONTS.has(fam)) {
                        recordDefense('fonts', 1);
                        return false;
                    }
                }
            }
            return origFontsCheck.apply(this, arguments);
        };
        document.fonts.check = registerNative(hookedFontsCheck, 'check', origFontsCheck);
    }

    if (typeof window !== 'undefined' && 'queryLocalFonts' in window) {
        const hookedQueryLocalFonts = function() {
            recordDefense('fonts', 1);
            return Promise.resolve([]);
        };
        window.queryLocalFonts = registerNative(hookedQueryLocalFonts, 'queryLocalFonts');
    }

    // --- 6. Canvas Fingerprinting Protection ---
    // Perturbs 2D and WebGL canvas pixel data using domain-bound deterministic noise (Farbling).
    // Within the same origin: run 1 and run 2 produce identical farbled pixels.
    // Across different origins: farbled output differs.
    let origGetImageData = null;
    if (typeof CanvasRenderingContext2D !== 'undefined') {
        origGetImageData = CanvasRenderingContext2D.prototype.getImageData;

        const hookedGetImageData = function(sx, sy, sw, sh, settings) {
            const imgData = origGetImageData.apply(this, arguments);
            try {
                const data = imgData.data;
                const len = data.length;
                // Preserve microscopic probe pixels (e.g. BrowserLeaks 1x1 test with rgb(3,3,7))
                if (len >= 128 && (sw > 4 || sh > 4)) {
                    recordDefense('canvas', 1);
                    const seed = (getDomainSeed() ^ (sx * 17) ^ (sy * 37) ^ (sw * 131) ^ (sh * 7919)) >>> 0;
                    const prng = createPrng(seed);
                    const count = Math.min(64, Math.max(8, Math.floor(len / 64)));
                    for (let k = 0; k < count; k++) {
                        const pixelIdx = Math.floor(prng() * (len / 4)) * 4;
                        const channel = pixelIdx + Math.floor(prng() * 3);
                        const delta = prng() < 0.5 ? 1 : -1;
                        data[channel] = Math.max(0, Math.min(255, data[channel] + delta));
                        if (data[pixelIdx + 3] === 0) {
                            data[pixelIdx + 3] = 1;
                        }
                    }
                }
            } catch (_) {}
            return imgData;
        };
        CanvasRenderingContext2D.prototype.getImageData = registerNative(hookedGetImageData, 'getImageData', origGetImageData);
    }

    if (typeof OffscreenCanvasRenderingContext2D !== 'undefined' && origGetImageData) {
        const origOffscreenGetImageData = OffscreenCanvasRenderingContext2D.prototype.getImageData;
        const hookedOffscreenGetImageData = function(sx, sy, sw, sh, settings) {
            const imgData = origOffscreenGetImageData.apply(this, arguments);
            try {
                const data = imgData.data;
                const len = data.length;
                // Preserve microscopic probe pixels
                if (len >= 128 && (sw > 4 || sh > 4)) {
                    recordDefense('canvas', 1);
                    const seed = (getDomainSeed() ^ (sx * 17) ^ (sy * 37) ^ (sw * 131) ^ (sh * 7919)) >>> 0;
                    const prng = createPrng(seed);
                    const count = Math.min(64, Math.max(8, Math.floor(len / 64)));
                    for (let k = 0; k < count; k++) {
                        const pixelIdx = Math.floor(prng() * (len / 4)) * 4;
                        const channel = pixelIdx + Math.floor(prng() * 3);
                        const delta = prng() < 0.5 ? 1 : -1;
                        data[channel] = Math.max(0, Math.min(255, data[channel] + delta));
                        if (data[pixelIdx + 3] === 0) {
                            data[pixelIdx + 3] = 1;
                        }
                    }
                }
            } catch (_) {}
            return imgData;
        };
        OffscreenCanvasRenderingContext2D.prototype.getImageData = registerNative(hookedOffscreenGetImageData, 'getImageData', origOffscreenGetImageData);
    }

    function perturbCanvas(canvas) {
        if (!canvas || canvas.width <= 4 || canvas.height <= 4) return;
        if (farbledCanvases.has(canvas)) return;
        farbledCanvases.add(canvas);
        recordDefense('canvas', 1);
        try {
            // 2D canvas perturbation
            const ctx2d = canvas.getContext('2d');
            if (ctx2d && origGetImageData) {
                const baseSeed = (getDomainSeed() ^ (canvas.width * 31) ^ (canvas.height * 7919)) >>> 0;
                const prng = createPrng(baseSeed);
                const w = Math.min(2, canvas.width);
                const h = Math.min(2, canvas.height);
                const rx = Math.floor(prng() * (canvas.width - w + 1));
                const ry = Math.floor(prng() * (canvas.height - h + 1));
                const img = origGetImageData.call(ctx2d, rx, ry, w, h);
                if (img && img.data && img.data.length >= 4) {
                    for (let i = 0; i < img.data.length; i += 4) {
                        const ch = i + Math.floor(prng() * 3);
                        const delta = prng() < 0.5 ? 1 : -1;
                        img.data[ch] = Math.max(0, Math.min(255, img.data[ch] + delta));
                        if (img.data[i + 3] === 0) {
                            img.data[i + 3] = 1;
                        }
                    }
                    ctx2d.putImageData(img, rx, ry);
                }
                return;
            }

            // WebGL canvas perturbation before toDataURL / toBlob
            const gl = canvas.getContext('webgl') || canvas.getContext('webgl2') || canvas.getContext('experimental-webgl');
            if (gl && !gl.isContextLost()) {
                const baseSeed = (getDomainSeed() ^ (canvas.width * 71) ^ (canvas.height * 997)) >>> 0;
                const prng = createPrng(baseSeed);
                gl.enable(gl.SCISSOR_TEST);
                const rx = Math.floor(prng() * canvas.width);
                const ry = Math.floor(prng() * canvas.height);
                gl.scissor(rx, ry, 1, 1);
                gl.clearColor(prng(), prng(), prng(), 0.99);
                gl.clear(gl.COLOR_BUFFER_BIT);
                gl.disable(gl.SCISSOR_TEST);
            }
        } catch (_) {}
    }

    if (typeof HTMLCanvasElement !== 'undefined') {
        const origToDataURL = HTMLCanvasElement.prototype.toDataURL;
        const hookedToDataURL = function(type) {
            if (type && typeof type === 'string' && type.toLowerCase() === 'image/webp') {
                const res = origToDataURL.apply(this, arguments);
                if (res && res.startsWith('data:image/webp')) {
                    return res;
                }
                return 'data:image/webp;base64,UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==';
            }
            if (this.width > 4 && this.height > 4) {
                perturbCanvas(this);
            }
            return origToDataURL.apply(this, arguments);
        };
        HTMLCanvasElement.prototype.toDataURL = registerNative(hookedToDataURL, 'toDataURL', origToDataURL);

        const origToBlob = HTMLCanvasElement.prototype.toBlob;
        const hookedToBlob = function(callback, type) {
            if (typeof callback === 'function' && type && typeof type === 'string' && type.toLowerCase() === 'image/webp') {
                try {
                    const raw = atob('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==');
                    const bytes = new Uint8Array(raw.length);
                    for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
                    const blob = new Blob([bytes], { type: 'image/webp' });
                    callback(blob);
                    return;
                } catch (_) {}
            }
            if (this.width > 4 && this.height > 4) {
                perturbCanvas(this);
            }
            return origToBlob.apply(this, arguments);
        };
        HTMLCanvasElement.prototype.toBlob = registerNative(hookedToBlob, 'toBlob', origToBlob);
    }

    if (typeof OffscreenCanvas !== 'undefined' && OffscreenCanvas.prototype.convertToBlob) {
        const origConvertToBlob = OffscreenCanvas.prototype.convertToBlob;
        const hookedConvertToBlob = function() {
            perturbCanvas(this);
            return origConvertToBlob.apply(this, arguments);
        };
        OffscreenCanvas.prototype.convertToBlob = registerNative(hookedConvertToBlob, 'convertToBlob', origConvertToBlob);
    }

    // --- 7. WebGL Hardware & Vendor/Renderer Spoofing ---
    // Standardizes GPU identifiers to Apple Inc. / Apple GPU (standard Apple Silicon Safari)
    function hookWebGL(proto) {
        if (!proto || !proto.getParameter) return;
        const origGetParameter = proto.getParameter;
        const UNMASKED_VENDOR_WEBGL = 0x9245;
        const UNMASKED_RENDERER_WEBGL = 0x9246;

        const hookedGetParameter = function(pname) {
            if (pname === UNMASKED_VENDOR_WEBGL) {
                recordDefense('webgl', 1);
                return 'Apple Inc.';
            }
            if (pname === UNMASKED_RENDERER_WEBGL) {
                recordDefense('webgl', 1);
                return 'Apple GPU';
            }
            if (pname === 0x1F00 /* VENDOR */) {
                recordDefense('webgl', 1);
                return 'Apple Inc.';
            }
            if (pname === 0x1F01 /* RENDERER */) {
                recordDefense('webgl', 1);
                return 'Apple GPU';
            }
            return origGetParameter.apply(this, arguments);
        };
        proto.getParameter = registerNative(hookedGetParameter, 'getParameter', origGetParameter);

        if (proto.readPixels) {
            const origReadPixels = proto.readPixels;
            const hookedReadPixels = function(x, y, width, height, format, type, pixels) {
                origReadPixels.apply(this, arguments);
                try {
                    if (pixels && pixels.length >= 128 && (width > 4 || height > 4)) {
                        recordDefense('webgl', 1);
                        const seed = (getDomainSeed() ^ (x * 19) ^ (y * 43) ^ (width * 109) ^ (height * 307)) >>> 0;
                        const prng = createPrng(seed);
                        const count = Math.min(512, Math.max(64, Math.floor(pixels.length / 128)));
                        for (let k = 0; k < count; k++) {
                            const idx = Math.floor(prng() * pixels.length);
                            const delta = (prng() < 0.5 ? 1 : -1) * (1 + Math.floor(prng() * 2));
                            pixels[idx] = Math.max(0, Math.min(255, pixels[idx] + delta));
                        }
                    }
                } catch (_) {}
            };
            proto.readPixels = registerNative(hookedReadPixels, 'readPixels', origReadPixels);
        }
    }

    if (typeof WebGLRenderingContext !== 'undefined') {
        hookWebGL(WebGLRenderingContext.prototype);
    }
    if (typeof WebGL2RenderingContext !== 'undefined') {
        hookWebGL(WebGL2RenderingContext.prototype);
    }

    // --- 8. AudioContext Fingerprinting Protection ---
    // Deterministic domain-bound Farbling on getChannelData and copyFromChannel
    if (typeof AudioBuffer !== 'undefined') {
        const origGetChannelData = AudioBuffer.prototype.getChannelData;
        const hookedGetChannelData = function(channel) {
            const buffer = origGetChannelData.apply(this, arguments);
            try {
                if (!farbledBuffers.has(buffer)) {
                    farbledBuffers.add(buffer);
                    recordDefense('audio', 1);
                    const len = buffer.length;
                    const seed = (getDomainSeed() ^ 0xA5A5A5A5 ^ (channel * 997)) >>> 0;
                    const prng = createPrng(seed);
                    for (let i = 0; i < len; i += 100) {
                        buffer[i] += (prng() - 0.5) * 0.001;
                    }
                }
            } catch (_) {}
            return buffer;
        };
        AudioBuffer.prototype.getChannelData = registerNative(hookedGetChannelData, 'getChannelData');

        if (AudioBuffer.prototype.copyFromChannel) {
            const origCopyFromChannel = AudioBuffer.prototype.copyFromChannel;
            const hookedCopyFromChannel = function(destination, channelNumber, startInChannel) {
                origCopyFromChannel.apply(this, arguments);
                try {
                    if (!farbledDestinations.has(destination)) {
                        farbledDestinations.add(destination);
                        recordDefense('audio', 1);
                        const len = destination.length;
                        const seed = (getDomainSeed() ^ 0xA5A5A5A5 ^ (channelNumber * 997)) >>> 0;
                        const prng = createPrng(seed);
                        for (let i = 0; i < len; i += 100) {
                            destination[i] += (prng() - 0.5) * 0.001;
                        }
                    }
                } catch (_) {}
            };
            AudioBuffer.prototype.copyFromChannel = registerNative(hookedCopyFromChannel, 'copyFromChannel');
        }
    }

    if (typeof AnalyserNode !== 'undefined') {
        const origGetFloatFreq = AnalyserNode.prototype.getFloatFrequencyData;
        const hookedGetFloatFreq = function(array) {
            origGetFloatFreq.apply(this, arguments);
            try {
                if (array && array.length > 0) {
                    recordDefense('audio', 1);
                    const seed = (getDomainSeed() ^ 0x5A5A5A5A) >>> 0;
                    const prng = createPrng(seed);
                    for (let i = 0; i < array.length; i += 10) {
                        array[i] += (prng() - 0.5) * 0.1;
                    }
                }
            } catch (_) {}
        };
        AnalyserNode.prototype.getFloatFrequencyData = registerNative(hookedGetFloatFreq, 'getFloatFrequencyData');

        const origGetByteFreq = AnalyserNode.prototype.getByteFrequencyData;
        const hookedGetByteFreq = function(array) {
            origGetByteFreq.apply(this, arguments);
            try {
                if (array && array.length > 0) {
                    recordDefense('audio', 1);
                    const seed = (getDomainSeed() ^ 0xC3C3C3C3) >>> 0;
                    const prng = createPrng(seed);
                    for (let i = 0; i < array.length; i += 10) {
                        array[i] = Math.max(0, Math.min(255, array[i] + (prng() < 0.5 ? 1 : -1)));
                    }
                }
            } catch (_) {}
        };
        AnalyserNode.prototype.getByteFrequencyData = registerNative(hookedGetByteFreq, 'getByteFrequencyData');

        if (AnalyserNode.prototype.getFloatTimeDomainData) {
            const origGetFloatTime = AnalyserNode.prototype.getFloatTimeDomainData;
            const hookedGetFloatTime = function(array) {
                origGetFloatTime.apply(this, arguments);
                try {
                    if (array && array.length > 0) {
                        recordDefense('audio', 1);
                        const seed = (getDomainSeed() ^ 0x3C3C3C3C) >>> 0;
                        const prng = createPrng(seed);
                        for (let i = 0; i < array.length; i += 10) {
                            array[i] += (prng() - 0.5) * 0.001;
                        }
                    }
                } catch (_) {}
            };
            AnalyserNode.prototype.getFloatTimeDomainData = registerNative(hookedGetFloatTime, 'getFloatTimeDomainData');
        }
    }

    // --- 9. Battery API Protection ---
    if (typeof navigator !== 'undefined' && 'getBattery' in navigator) {
        const fakeBattery = {
            charging: true,
            chargingTime: 0,
            dischargingTime: Infinity,
            level: 1.0,
            addEventListener: function() {},
            removeEventListener: function() {},
            dispatchEvent: function() { return false; }
        };
        const hookedGetBattery = function() {
            return Promise.resolve(fakeBattery);
        };
        navigator.getBattery = registerNative(hookedGetBattery, 'getBattery');
    }

    // --- 10. High-Resolution Timer Coarsening (Anti-Clock Skew & Side-Channel Shield) ---
    // Coarsens performance.now() to 20ms steps to eliminate CPU microarchitectural
    // profiling, clock skew tracking, and Spectre-class cache timing attacks.
    const TIMER_RESOLUTION_MS = 20;

    if (typeof performance !== 'undefined' && performance.now) {
        const origPerfNow = performance.now;
        const hookedPerfNow = function() {
            if (++timerHitsInWindow <= 10) {
                recordDefense('timers', 1);
            }
            const raw = origPerfNow.call(performance);
            return Math.floor(raw / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS;
        };
        performance.now = registerNative(hookedPerfNow, 'now');
    }

    // --- 11. MediaDevices Enumeration Protection ---
    // Prevents fingerprinting via hardware microphones, webcams, and persistent device IDs.
    if (typeof MediaDevices !== 'undefined' && MediaDevices.prototype.enumerateDevices) {
        const hookedEnumerateDevices = function() {
            return Promise.resolve([
                {
                    deviceId: "default",
                    kind: "audioinput",
                    label: "",
                    groupId: "group-default",
                    toJSON: function() { return { deviceId: this.deviceId, kind: this.kind, label: this.label, groupId: this.groupId }; }
                },
                {
                    deviceId: "default",
                    kind: "videoinput",
                    label: "",
                    groupId: "group-default",
                    toJSON: function() { return { deviceId: this.deviceId, kind: this.kind, label: this.label, groupId: this.groupId }; }
                },
                {
                    deviceId: "default",
                    kind: "audiooutput",
                    label: "",
                    groupId: "group-default",
                    toJSON: function() { return { deviceId: this.deviceId, kind: this.kind, label: this.label, groupId: this.groupId }; }
                }
            ]);
        };
        MediaDevices.prototype.enumerateDevices = registerNative(hookedEnumerateDevices, 'enumerateDevices');
    }

    // --- 12. WebRTC Local IP & Host ICE Candidate Masking ---
    // Strips private LAN IPv4/IPv6 addresses from SDP and ICE candidates to prevent real IP leaks.
    if (typeof RTCPeerConnection !== 'undefined') {
        const origCreateOffer = RTCPeerConnection.prototype.createOffer;
        if (origCreateOffer) {
            const hookedCreateOffer = function(options) {
                return origCreateOffer.apply(this, arguments).then(function(offer) {
                    if (offer && offer.sdp) {
                        const prevSdp = offer.sdp;
                        offer.sdp = offer.sdp.replace(/(IP4\s+)(192\.168\.\d+\.\d+|10\.\d+\.\d+\.\d+|172\.(1[6-9]|2\d|3[0-1])\.\d+\.\d+|127\.\d+\.\d+\.\d+)/g, '$10.0.0.0');
                        if (offer.sdp !== prevSdp) {
                            recordDefense('webrtc', 1);
                        }
                    }
                    return offer;
                });
            };
            RTCPeerConnection.prototype.createOffer = registerNative(hookedCreateOffer, 'createOffer');
        }

        const iceCandidateDesc = Object.getOwnPropertyDescriptor(RTCPeerConnection.prototype, 'onicecandidate');
        if (iceCandidateDesc && iceCandidateDesc.set) {
            const origSetIceCandidate = iceCandidateDesc.set;
            const hookedSetIceCandidate = function(handler) {
                if (typeof handler === 'function') {
                    const wrappedHandler = function(event) {
                        if (event && event.candidate && event.candidate.candidate) {
                            const cStr = event.candidate.candidate;
                            if (/192\.168\.|10\.\d+\.|172\.(1[6-9]|2\d|3[0-1])\.|127\./.test(cStr)) {
                                recordDefense('webrtc', 1);
                                return; // Drop host candidate revealing private LAN IP
                            }
                        }
                        return handler.apply(this, arguments);
                    };
                    return origSetIceCandidate.call(this, wrappedHandler);
                }
                return origSetIceCandidate.call(this, handler);
            };
            Object.defineProperty(RTCPeerConnection.prototype, 'onicecandidate', {
                get: iceCandidateDesc.get,
                set: registerNative(hookedSetIceCandidate, 'set onicecandidate'),
                enumerable: iceCandidateDesc.enumerable,
                configurable: iceCandidateDesc.configurable
            });
        }
    }

    // --- 13. Client Hints (Sec-CH-UA) Suppression ---
    // Ensure Client Hints cannot leak Chromium internals under standard macOS Safari persona
    try {
        delete Navigator.prototype.userAgentData;
        delete navigator.userAgentData;
    } catch (_) {}

    // --- 14. Network Header Alignment Safeguard (Client-side XHR / Fetch) ---
    // Normalizes Accept headers set by jQuery ($.ajax) or test scripts to match Safari
    if (typeof XMLHttpRequest !== 'undefined') {
        const origSetRequestHeader = XMLHttpRequest.prototype.setRequestHeader;
        const hookedSetRequestHeader = function(header, value) {
            if (typeof header === 'string' && header.toLowerCase() === 'accept') {
                if (typeof value === 'string' && value.includes('q=0.01')) {
                    value = 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8';
                }
            }
            return origSetRequestHeader.call(this, header, value);
        };
        XMLHttpRequest.prototype.setRequestHeader = registerNative(hookedSetRequestHeader, 'setRequestHeader');
    }

    if (typeof window !== 'undefined' && window.fetch) {
        const origFetch = window.fetch;
        const hookedFetch = function(input, init) {
            if (init && init.headers) {
                try {
                    if (init.headers instanceof Headers) {
                        const acc = init.headers.get('accept');
                        if (acc && acc.includes('q=0.01')) {
                            init.headers.set('accept', 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8');
                        }
                    } else if (typeof init.headers === 'object') {
                        for (const key of Object.keys(init.headers)) {
                            if (key.toLowerCase() === 'accept') {
                                const val = String(init.headers[key]);
                                if (val.includes('q=0.01')) {
                                    init.headers[key] = 'text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8';
                                }
                            }
                        }
                    }
                } catch (_) {}
            }
            return origFetch.apply(this, arguments);
        };
        window.fetch = registerNative(hookedFetch, 'fetch');
    }

    // --- 15. Real-Time Tracker Detection & Reporting ---
    const KNOWN_TRACKERS = [
        'google-analytics.com', 'googletagmanager.com', 'doubleclick.net',
        'googleadservices.com', 'googlesyndication.com', 'facebook.net',
        'connect.facebook.net', 'pixel.facebook.com', 'mc.yandex.ru',
        'an.yandex.ru', 'hotjar.com', 'clarity.ms', 'criteo.com', 'criteo.net',
        'scorecardresearch.com', 'adnxs.com', 'appnexus.com', 'taboola.com',
        'outbrain.com', 'amazon-adsystem.com', 'adroll.com', 'quantserve.com',
        'segment.io', 'segment.com', 'mixpanel.com', 'amplitude.com',
        'gen_204', 'client_204', 'play.google.com/log', 'ogads-pa.clients6.google.com',
        'bat.bing.com', 'analytics.twitter.com', 'sentry.io'
    ];

    function checkAndReportTracker(rawUrl, source) {
        if (!rawUrl || typeof rawUrl !== 'string') return false;
        if (isCurrentDomainExcepted(ADBLOCK_DISABLED_DOMAINS)) return false;
        const lower = rawUrl.toLowerCase();
        for (const t of KNOWN_TRACKERS) {
            if (lower.includes(t)) {
                sendInternalIpc('trackerBlocked', {
                    url: rawUrl,
                    rule: source || 'Content Filter'
                });
                return true;
            }
        }
        return false;
    }

    // Capture element load failures (blocked by WebKit UserContentFilter)
    if (typeof window !== 'undefined') {
        window.addEventListener('error', function(event) {
            const target = event && event.target;
            if (target) {
                const src = target.src || target.href;
                if (src) {
                    checkAndReportTracker(src, 'WebKit Content Filter');
                }
            }
        }, true);
    }

    // Intercept fetch error rejection and telemetry requests
    if (typeof window !== 'undefined' && window.fetch) {
        const preTrackerFetch = window.fetch;
        window.fetch = registerNative(function(input, init) {
            const url = typeof input === 'string' ? input : (input && input.url ? input.url : '');
            if (url && (url.includes('gen_204') || url.includes('client_204'))) {
                checkAndReportTracker(url, 'Telemetry Intercept');
            }
            return preTrackerFetch.apply(this, arguments).catch(err => {
                checkAndReportTracker(url, 'Blocked Network Fetch');
                throw err;
            });
        }, 'fetch');
    }

    // Intercept navigator.sendBeacon
    if (typeof navigator !== 'undefined' && navigator.sendBeacon) {
        const origSendBeacon = navigator.sendBeacon;
        navigator.sendBeacon = registerNative(function(url, data) {
            const isTracker = checkAndReportTracker(url, 'Beacon Telemetry');
            if (isTracker) {
                return true; // Intercepted and counted by Take Shield
            }
            return origSendBeacon.apply(this, arguments);
        }, 'sendBeacon');
    }

    // Intercept XMLHttpRequest for telemetry endpoints
    if (typeof window !== 'undefined' && window.XMLHttpRequest) {
        const origOpen = window.XMLHttpRequest.prototype.open;
        window.XMLHttpRequest.prototype.open = registerNative(function(method, url) {
            if (url && typeof url === 'string' && (url.includes('gen_204') || url.includes('client_204'))) {
                checkAndReportTracker(url, 'Telemetry Intercept');
            }
            return origOpen.apply(this, arguments);
        }, 'open');
    }

    // --- 16. Cross-Origin Referrer Trimming ---
    try {
        if (typeof document !== 'undefined' && document.referrer) {
            const currentOrigin = window.location.origin;
            if (document.referrer && !document.referrer.startsWith(currentOrigin)) {
                try {
                    const parsed = new URL(document.referrer);
                    const trimmedReferrer = parsed.origin + '/';
                    Object.defineProperty(document, 'referrer', {
                        get: registerNative(function() { return trimmedReferrer; }, 'get referrer'),
                        configurable: true
                    });
                } catch (_) {}
            }
        }
    } catch (_) {}

    // --- 17. Mask window.webkit on standard web pages ---
    try {
        const isTakePage = (typeof window !== 'undefined' && window.location && window.location.protocol === 'take:');
        if (!isTakePage && typeof window !== 'undefined') {
            try {
                delete window.webkit;
                delete Window.prototype.webkit;
            } catch (_) {}
        }
    } catch (_) {}

    // --- 18. Web Worker & SharedWorker Anti-Fingerprinting Insulation ---
    (function() {
        if (typeof window === 'undefined' || !window.Worker) return;

        const workerPrelude = `(function() {
            try {
                const TARGET_UA = ${JSON.stringify(TARGET_UA)};
                const TARGET_APP = ${JSON.stringify(TARGET_APP_VERSION)};
                const NAV_LANG = ${JSON.stringify(window.__TAKE_LANG__ || '/*__TAKE_NAV_LANG__*/' || 'en-US')};
                const NAV_LANGS = Object.freeze(${JSON.stringify(window.__TAKE_LANGS__ || /*__TAKE_NAV_LANGS__*/)});
                const SALT = ${JSON.stringify(SESSION_SALT)};

                function defStealth(obj, prop, val) {
                    try {
                        const gname = 'get ' + prop;
                        const g = { [gname]() { return val; } }[gname];
                        Object.defineProperty(obj, prop, { get: g, enumerable: true, configurable: true });
                    } catch (_) {}
                }

                if (typeof WorkerNavigator !== 'undefined') {
                    defStealth(WorkerNavigator.prototype, 'userAgent', TARGET_UA);
                    defStealth(WorkerNavigator.prototype, 'appVersion', TARGET_APP);
                    defStealth(WorkerNavigator.prototype, 'platform', 'MacIntel');
                    defStealth(WorkerNavigator.prototype, 'vendor', 'Apple Computer, Inc.');
                    defStealth(WorkerNavigator.prototype, 'hardwareConcurrency', 8);
                    defStealth(WorkerNavigator.prototype, 'deviceMemory', 8);
                    defStealth(WorkerNavigator.prototype, 'language', NAV_LANG);
                    defStealth(WorkerNavigator.prototype, 'languages', NAV_LANGS);
                }

                if (typeof Intl !== 'undefined' && Intl.DateTimeFormat) {
                    const origResolved = Intl.DateTimeFormat.prototype.resolvedOptions;
                    Intl.DateTimeFormat.prototype.resolvedOptions = function() {
                        const opts = origResolved.apply(this, arguments);
                        opts.timeZone = 'America/New_York';
                        return opts;
                    };
                }

                if (typeof Date !== 'undefined') {
                    Date.prototype.getTimezoneOffset = function() { return 300; };
                }

                if (typeof performance !== 'undefined' && performance.now) {
                    const origNow = performance.now.bind(performance);
                    performance.now = function() {
                        return Math.floor(origNow() / 20) * 20;
                    };
                }

                if (typeof OffscreenCanvasRenderingContext2D !== 'undefined') {
                    const origGetImg = OffscreenCanvasRenderingContext2D.prototype.getImageData;
                    OffscreenCanvasRenderingContext2D.prototype.getImageData = function(sx, sy, sw, sh) {
                        const res = origGetImg.apply(this, arguments);
                        try {
                            const d = res.data;
                            if (d.length >= 128 && (sw > 4 || sh > 4)) {
                                let h = 2166136261;
                                const s = SALT + ':' + (sx * 17) + ':' + (sy * 37);
                                for (let i = 0; i < s.length; i++) {
                                    h ^= s.charCodeAt(i);
                                    h = Math.imul(h, 16777619);
                                }
                                let seed = h >>> 0;
                                function prng() {
                                    seed = (seed + 0x6D2B79F5) | 0;
                                    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
                                    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
                                    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
                                }
                                const count = Math.min(64, Math.max(8, Math.floor(d.length / 64)));
                                for (let k = 0; k < count; k++) {
                                    const p = Math.floor(prng() * (d.length / 4)) * 4;
                                    const ch = p + Math.floor(prng() * 3);
                                    const delta = prng() < 0.5 ? 1 : -1;
                                    d[ch] = Math.max(0, Math.min(255, d[ch] + delta));
                                    if (d[p + 3] === 0) d[p + 3] = 1;
                                }
                            }
                        } catch (_) {}
                        return res;
                    };
                }
            } catch (_) {}
        })();\\n`;

        function wrapWorkerConstructor(OrigClass, className) {
            if (!OrigClass) return;
            const Wrapper = function(scriptURL, options) {
                if (!(this instanceof Wrapper)) {
                    return new Wrapper(scriptURL, options);
                }
                let workerUrl = scriptURL;
                let createdBlobUrl = null;
                try {
                    const absUrl = new URL(scriptURL, window.location.href).href;
                    const isModule = Boolean(options && options.type === 'module');
                    const bootstrap = isModule
                        ? workerPrelude + 'import ' + JSON.stringify(absUrl) + ';\\n'
                        : workerPrelude + 'importScripts(' + JSON.stringify(absUrl) + ');\\n';
                    const blob = new Blob([bootstrap], { type: 'application/javascript' });
                    workerUrl = URL.createObjectURL(blob);
                    createdBlobUrl = workerUrl;
                } catch (_) {
                    workerUrl = scriptURL;
                }

                try {
                    const instance = Reflect.construct(OrigClass, [workerUrl, options], new.target);
                    if (createdBlobUrl) {
                        setTimeout(() => { try { URL.revokeObjectURL(createdBlobUrl); } catch (_) {} }, 1000);
                    }
                    return instance;
                } catch (err) {
                    return Reflect.construct(OrigClass, [scriptURL, options], new.target);
                }
            };
            Wrapper.prototype = OrigClass.prototype;
            registerNative(Wrapper, className, OrigClass);
            return Wrapper;
        }

        try {
            const WrappedWorker = wrapWorkerConstructor(window.Worker, 'Worker');
            if (WrappedWorker) window.Worker = WrappedWorker;
        } catch (_) {}

        try {
            if (typeof window.SharedWorker !== 'undefined') {
                const WrappedShared = wrapWorkerConstructor(window.SharedWorker, 'SharedWorker');
                if (WrappedShared) window.SharedWorker = WrappedShared;
            }
        } catch (_) {}
    })();
})();
