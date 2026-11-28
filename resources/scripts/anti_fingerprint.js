(function() {
    'use strict';
    // Injected by BrowserEngine at runtime or fallback seed
    const SESSION_SALT = "/*__TAKE_SESSION_SECRET__*/";
    const STRICT_FP_MODE = /*__TAKE_STRICT_FP_MODE__*/;
    const FP_DISABLED_DOMAINS = /*__TAKE_FP_DISABLED_DOMAINS__*/[];
    const ADBLOCK_DISABLED_DOMAINS = /*__TAKE_ADBLOCK_DISABLED_DOMAINS__*/[];

    function getEffectiveHostname() {
        try {
            if (window.location) {
                if (window.location.hostname) return window.location.hostname;
                if (window.location.protocol === 'blob:' && window.location.pathname) {
                    try {
                        const innerUrl = new URL(window.location.href.slice(5));
                        if (innerUrl.hostname) return innerUrl.hostname;
                    } catch (_) {}
                }
                const ancestors = window.location.ancestorOrigins;
                if (ancestors && ancestors.length > 0) {
                    for (let i = 0; i < ancestors.length; i++) {
                        try {
                            const h = new URL(ancestors[i]).hostname;
                            if (h) return h;
                        } catch (_) {}
                    }
                }
            }
        } catch (_) {}
        try {
            let cur = window;
            for (let depth = 0; depth < 8 && cur && cur.parent && cur.parent !== cur; depth++) {
                cur = cur.parent;
                try {
                    if (cur.location && cur.location.hostname) {
                        return cur.location.hostname;
                    }
                } catch (_) {
                    break;
                }
            }
        } catch (_) {}
        return '';
    }

    function isCurrentDomainExcepted(list) {
        if (!Array.isArray(list) || list.length === 0) return false;
        try {
            const host = getEffectiveHostname().toLowerCase();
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

    // --- Private WeakSets/WeakMaps for Tracking Farbled Objects without Global DOM Leaks ---
    const farbledDestinations = new WeakSet();
    const readOnlyAudioBuffers = new WeakSet();
    const clonedChannelCache = new WeakMap();

    // --- Stealth Helper: Preserves native toString behavior for overridden functions ---
    const overriddenFns = new WeakMap();
    const origToString = Function.prototype.toString;

    function registerNative(fn, name, origFn) {
        const targetLen = origFn && typeof origFn.length === 'number' ? origFn.length : fn.length;
        // Specialize arity wrappers to avoid per-call ...args rest-array allocation on hot DOM/CSS hooks
        const wrapper = targetLen === 0
            ? {
                [name]() {
                    return arguments.length === 0 ? fn.call(this) : fn.apply(this, arguments);
                }
            }[name]
            : targetLen === 1
            ? {
                [name](a0) {
                    return arguments.length <= 1 ? fn.call(this, a0) : fn.apply(this, arguments);
                }
            }[name]
            : targetLen === 2
            ? {
                [name](a0, a1) {
                    return arguments.length <= 2 ? fn.call(this, a0, a1) : fn.apply(this, arguments);
                }
            }[name]
            : {
                [name]() {
                    return fn.apply(this, arguments);
                }
            }[name];
        if (wrapper.length !== targetLen) {
            try {
                Object.defineProperty(wrapper, 'length', { value: targetLen, configurable: true });
            } catch (_) {}
        }
        overriddenFns.set(wrapper, `function ${name}() { [native code] }`);
        overriddenFns.set(fn, `function ${name}() { [native code] }`);
        return wrapper;
    }

    function registerNativeCtor(ctorProxy, name) {
        overriddenFns.set(ctorProxy, `function ${name}() { [native code] }`);
        return ctorProxy;
    }

    const stealthToString = {
        toString() {
            if (typeof this !== 'function') {
                throw new TypeError("Function.prototype.toString requires that 'this' be a Function");
            }
            if (overriddenFns.has(this)) {
                return overriddenFns.get(this);
            }
            const s = origToString.apply(this, arguments);
            // Catch cross-realm membrane wrappers where WeakMap identity fails but wrapper trampoline decompiles
            if (s && s.charCodeAt(0) === 91 && s.indexOf('return arguments.length') !== -1) {
                const fname = this.name || 'anonymous';
                return `function ${fname}() { [native code] }`;
            }
            return s;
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

    function protectRealm(w) {
        if (!w || !w.Function || !w.Function.prototype) return;
        try {
            if (w.Function.prototype.toString !== stealthToString) {
                Object.defineProperty(w.Function.prototype, 'toString', {
                    value: stealthToString,
                    writable: true,
                    enumerable: false,
                    configurable: true
                });
            }
        } catch (_) {}
    }

    if (typeof HTMLIFrameElement !== 'undefined' && HTMLIFrameElement.prototype) {
        try {
            const iframeContentWindowDesc = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, 'contentWindow');
            if (iframeContentWindowDesc && iframeContentWindowDesc.get) {
                const origGetContentWindow = iframeContentWindowDesc.get;
                Object.defineProperty(HTMLIFrameElement.prototype, 'contentWindow', {
                    get: registerNative(function() {
                        const win = origGetContentWindow.call(this);
                        if (win) protectRealm(win);
                        return win;
                    }, 'get contentWindow', origGetContentWindow),
                    enumerable: iframeContentWindowDesc.enumerable,
                    configurable: iframeContentWindowDesc.configurable
                });
            }
            const iframeContentDocumentDesc = Object.getOwnPropertyDescriptor(HTMLIFrameElement.prototype, 'contentDocument');
            if (iframeContentDocumentDesc && iframeContentDocumentDesc.get) {
                const origGetContentDocument = iframeContentDocumentDesc.get;
                Object.defineProperty(HTMLIFrameElement.prototype, 'contentDocument', {
                    get: registerNative(function() {
                        const doc = origGetContentDocument.call(this);
                        if (doc && doc.defaultView) protectRealm(doc.defaultView);
                        return doc;
                    }, 'get contentDocument', origGetContentDocument),
                    enumerable: iframeContentDocumentDesc.enumerable,
                    configurable: iframeContentDocumentDesc.configurable
                });
            }
        } catch (_) {}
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
    let cachedSeedHost = null;
    let cachedDomainSeed = 0;

    function getDomainSeed() {
        const quickHost = (typeof window !== 'undefined' && window.location && window.location.hostname) || '';
        const hostname = quickHost || getEffectiveHostname();
        if (hostname === cachedSeedHost) {
            return cachedDomainSeed;
        }
        // FNV-1a 32-bit hash with session key prefix
        let hash = 2166136261;
        const key = SESSION_SALT + ':' + hostname;
        for (let i = 0; i < key.length; i++) {
            hash ^= key.charCodeAt(i);
            hash = Math.imul(hash, 16777619);
        }
        // Murmur3 fmix32 finalizer so low bits have full avalanche from all characters/salts
        hash ^= hash >>> 16;
        hash = Math.imul(hash, 0x85ebca6b);
        hash ^= hash >>> 13;
        hash = Math.imul(hash, 0xc2b2ae35);
        hash ^= hash >>> 16;
        cachedSeedHost = hostname;
        cachedDomainSeed = hash >>> 0;
        return cachedDomainSeed;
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

    function getSessionSeed() {
        let hash = 2166136261;
        for (let i = 0; i < SESSION_SALT.length; i++) {
            hash ^= SESSION_SALT.charCodeAt(i);
            hash = Math.imul(hash, 16777619);
        }
        hash ^= hash >>> 16;
        hash = Math.imul(hash, 0x85ebca6b);
        hash ^= hash >>> 13;
        hash = Math.imul(hash, 0xc2b2ae35);
        hash ^= hash >>> 16;
        return hash >>> 0;
    }

    // --- 1. User-Agent & Platform Spoofing (Coherent native Linux WebKitGTK Version/60.5 persona across Balanced & Strict) ---
    const TARGET_UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";
    const TARGET_APP_VERSION = "5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";
    const TARGET_PLATFORM = 'Linux x86_64';
    const TARGET_VENDOR = 'Apple Computer, Inc.';
    const HW_CORE_POOL = [4, 6, 8, 12, 16];
    const TARGET_HW_CONCURRENCY = HW_CORE_POOL[getDomainSeed() % HW_CORE_POOL.length];

    if (typeof Navigator !== 'undefined') {
        definePropertyStealth(Navigator.prototype, 'userAgent', TARGET_UA);
        definePropertyStealth(Navigator.prototype, 'appVersion', TARGET_APP_VERSION);
        definePropertyStealth(Navigator.prototype, 'platform', TARGET_PLATFORM);
        definePropertyStealth(Navigator.prototype, 'vendor', TARGET_VENDOR);
        try { delete Navigator.prototype.deviceMemory; } catch (_) {}

        // Per-domain desktop core bucket consistent across main thread and workers
        definePropertyStealth(Navigator.prototype, 'hardwareConcurrency', TARGET_HW_CONCURRENCY);
        definePropertyStealth(Navigator.prototype, 'maxTouchPoints', 0);
        definePropertyStealth(Navigator.prototype, 'globalPrivacyControl', true);
        definePropertyStealth(Navigator.prototype, 'language', window.__TAKE_LANG__ || '/*__TAKE_NAV_LANG__*/' || 'en-US');
        definePropertyStealth(Navigator.prototype, 'languages', Object.freeze(window.__TAKE_LANGS__ || /*__TAKE_NAV_LANGS__*/));
    }

    if (typeof navigator !== 'undefined') {
        try { delete navigator.deviceMemory; } catch (_) {}
        if (Object.prototype.hasOwnProperty.call(navigator, 'hardwareConcurrency')) {
            definePropertyStealth(navigator, 'hardwareConcurrency', TARGET_HW_CONCURRENCY);
        }
        if (Object.prototype.hasOwnProperty.call(navigator, 'maxTouchPoints')) {
            definePropertyStealth(navigator, 'maxTouchPoints', 0);
        }
    }

    // Per-domain farbling for navigator.plugins (preserves real PDF plugins + appends 1 seeded entry)
    try {
        const navProto = typeof Navigator !== 'undefined' ? Navigator.prototype : null;
        const origPluginsDesc = (navProto && Object.getOwnPropertyDescriptor(navProto, 'plugins')) ||
            (typeof navigator !== 'undefined' ? Object.getOwnPropertyDescriptor(navigator, 'plugins') : null);
        if (origPluginsDesc && typeof origPluginsDesc.get === 'function') {
            const pluginArrayCache = new Map();

            const buildFarbledPlugins = function(navObj) {
                if (typeof navigator !== 'undefined' && navObj !== navigator &&
                    typeof Navigator !== 'undefined' && !(navObj instanceof Navigator)) {
                    return origPluginsDesc.get.call(navObj);
                }
                const hostname = getEffectiveHostname();
                if (pluginArrayCache.has(hostname)) {
                    return pluginArrayCache.get(hostname);
                }

                const origList = origPluginsDesc.get.call(navObj);
                const entries = [];
                if (origList && typeof origList.length === 'number') {
                    for (let i = 0; i < origList.length; i++) {
                        entries.push(origList[i]);
                    }
                }

                // Expose only standard W3C HTML spec PDF viewer plugins without any unique self-doxing hex suffix
                if (entries.length === 0) {
                    const standardNames = [
                        'PDF Viewer',
                        'Chrome PDF Viewer',
                        'Chromium PDF Viewer',
                        'Microsoft Edge PDF Viewer',
                        'WebKit built-in PDF'
                    ];
                    for (let k = 0; k < standardNames.length; k++) {
                        const pName = standardNames[k];
                        const synthMime = (typeof MimeType !== 'undefined' && MimeType.prototype)
                            ? Object.create(MimeType.prototype)
                            : {};
                        const synthPlugin = (typeof Plugin !== 'undefined' && Plugin.prototype)
                            ? Object.create(Plugin.prototype)
                            : {};
                        const synthMimeType = 'application/pdf';
                        Object.defineProperties(synthMime, {
                            type: { value: synthMimeType, enumerable: true, configurable: true },
                            suffixes: { value: 'pdf', enumerable: true, configurable: true },
                            description: { value: 'Portable Document Format', enumerable: true, configurable: true },
                            enabledPlugin: { value: synthPlugin, enumerable: true, configurable: true }
                        });
                        Object.defineProperties(synthPlugin, {
                            0: { value: synthMime, enumerable: true, configurable: true },
                            length: { value: 1, enumerable: false, configurable: true },
                            name: { value: pName, enumerable: true, configurable: true },
                            filename: { value: 'internal-pdf-viewer', enumerable: true, configurable: true },
                            description: { value: 'Portable Document Format', enumerable: true, configurable: true },
                            item: {
                                value: registerNative(function(idx) { return idx === 0 ? synthMime : null; }, 'item'),
                                enumerable: false,
                                configurable: true
                            },
                            namedItem: {
                                value: registerNative(function(name) { return name === synthMimeType ? synthMime : null; }, 'namedItem'),
                                enumerable: false,
                                configurable: true
                            }
                        });
                        Object.defineProperty(synthPlugin, synthMimeType, {
                            value: synthMime,
                            enumerable: false,
                            configurable: true
                        });
                        if (typeof Symbol !== 'undefined' && Symbol.iterator) {
                            Object.defineProperty(synthPlugin, Symbol.iterator, {
                                value: function*() { yield synthMime; },
                                enumerable: false,
                                configurable: true
                            });
                        }
                        entries.push(synthPlugin);
                    }
                }

                const farbled = (typeof PluginArray !== 'undefined' && PluginArray.prototype)
                    ? Object.create(PluginArray.prototype)
                    : {};
                for (let i = 0; i < entries.length; i++) {
                    const p = entries[i];
                    Object.defineProperty(farbled, i, { value: p, enumerable: true, configurable: true });
                    if (p && p.name && !Object.prototype.hasOwnProperty.call(farbled, p.name) &&
                        p.name !== 'length' && p.name !== 'item' && p.name !== 'namedItem' && p.name !== 'refresh') {
                        Object.defineProperty(farbled, p.name, { value: p, enumerable: false, configurable: true });
                    }
                }
                Object.defineProperties(farbled, {
                    length: { value: entries.length, enumerable: false, configurable: true },
                    item: {
                        value: registerNative(function(idx) {
                            const n = Number(idx);
                            return (n >= 0 && n < entries.length) ? entries[n] : null;
                        }, 'item'),
                        enumerable: false,
                        configurable: true
                    },
                    namedItem: {
                        value: registerNative(function(name) {
                            for (let i = 0; i < entries.length; i++) {
                                if (entries[i] && entries[i].name === name) return entries[i];
                            }
                            return null;
                        }, 'namedItem'),
                        enumerable: false,
                        configurable: true
                    },
                    refresh: {
                        value: registerNative(function() {}, 'refresh'),
                        enumerable: false,
                        configurable: true
                    }
                });
                if (typeof Symbol !== 'undefined' && Symbol.iterator) {
                    Object.defineProperty(farbled, Symbol.iterator, {
                        value: function*() {
                            for (let i = 0; i < entries.length; i++) {
                                yield entries[i];
                            }
                        },
                        enumerable: false,
                        configurable: true
                    });
                }

                pluginArrayCache.set(hostname, farbled);
                return farbled;
            };

            const pluginsGetter = registerNative(function() {
                return buildFarbledPlugins(this);
            }, 'get plugins', origPluginsDesc.get);

            if (navProto) {
                Object.defineProperty(navProto, 'plugins', {
                    get: pluginsGetter,
                    enumerable: true,
                    configurable: true
                });
            }
            if (typeof navigator !== 'undefined' && Object.prototype.hasOwnProperty.call(navigator, 'plugins')) {
                Object.defineProperty(navigator, 'plugins', {
                    get: pluginsGetter,
                    enumerable: true,
                    configurable: true
                });
            }
        }
    } catch (_) {}

    // --- 2. Touch Support Normalization (Desktop browser has 0 touchpoints & no TouchEvent/ontouchstart) ---
    try {
        if (typeof navigator !== 'undefined' && Object.prototype.hasOwnProperty.call(navigator, 'maxTouchPoints')) {
            definePropertyStealth(navigator, 'maxTouchPoints', 0);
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

    // On desktop WebKit, document.createEvent("TouchEvent") throws NotSupportedError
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

    // --- 3. Time Zone & Date Masking ("America/New_York" or "Europe/Moscow" for RU) ---
    const SAFE_DEFAULT_LOCALE = (() => {
        try {
            const rawLang = (typeof window !== 'undefined' && window.__TAKE_LANG__) || '/*__TAKE_NAV_LANG__*/';
            return (rawLang && rawLang.indexOf('/*') === -1) ? rawLang : 'en-US';
        } catch (_) {
            return 'en-US';
        }
    })();

    function resolveSpoofedTimezone(locale) {
        return (typeof locale === 'string' && locale.toLowerCase().startsWith('ru'))
            ? 'Europe/Moscow'
            : 'America/New_York';
    }
    const SPOOFED_TIMEZONE = resolveSpoofedTimezone(SAFE_DEFAULT_LOCALE);

    function nyOffsetMinutes(dateOrMs) {
        const t = typeof dateOrMs === 'number' ? dateOrMs : (dateOrMs && dateOrMs.getTime ? dateOrMs.getTime() : NaN);
        if (Number.isNaN(t)) return 300;
        const y = new Date(t).getUTCFullYear();
        // US DST starts second Sunday of March at 07:00 UTC (02:00 EST)
        const mar1 = Date.UTC(y, 2, 1);
        const dstStartDay = 1 + ((7 - new Date(mar1).getUTCDay()) % 7) + 7;
        const dstStart = Date.UTC(y, 2, dstStartDay, 7, 0, 0);
        // US DST ends first Sunday of November at 06:00 UTC (02:00 EDT)
        const nov1 = Date.UTC(y, 10, 1);
        const dstEndDay = 1 + ((7 - new Date(nov1).getUTCDay()) % 7);
        const dstEnd = Date.UTC(y, 10, dstEndDay, 6, 0, 0);
        return (t >= dstStart && t < dstEnd) ? 240 : 300;
    }

    function tzOffsetMinutes(tzName, dateOrMs) {
        if (tzName === 'Europe/Moscow') {
            return -180;
        }
        return nyOffsetMinutes(dateOrMs);
    }

    function nyWall(dateObj, tzName) {
        const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
        const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
        const pad2 = (n) => (n < 10 ? '0' + n : String(n));
        const activeTz = tzName || 'America/New_York';
        const off = tzOffsetMinutes(activeTz, dateObj);
        const wall = new Date(dateObj.getTime() - off * 60000);
        const yr = String(wall.getUTCFullYear()).padStart(4, '0');
        const datePart = WEEKDAYS[wall.getUTCDay()] + ' ' + MONTHS[wall.getUTCMonth()] + ' ' + pad2(wall.getUTCDate()) + ' ' + yr;
        const timeHms = pad2(wall.getUTCHours()) + ':' + pad2(wall.getUTCMinutes()) + ':' + pad2(wall.getUTCSeconds());
        const tzLabel = activeTz === 'Europe/Moscow'
            ? 'GMT+0300 (Moscow Standard Time)'
            : (off === 240 ? 'GMT-0400 (Eastern Daylight Time)' : 'GMT-0500 (Eastern Standard Time)');
        return { datePart, timePart: timeHms + ' ' + tzLabel };
    }

    function installDateAndIntlSpoof(scope, tzName, defaultLocale, wrapFn, wrapCtorFn) {
        const nativeWrap = typeof wrapFn === 'function' ? wrapFn : (fn) => fn;
        const nativeCtorWrap = typeof wrapCtorFn === 'function' ? wrapCtorFn : (fn) => fn;
        const injectTzLocale = (locales, options) => {
            const nextLocales = (locales === undefined && defaultLocale) ? defaultLocale : locales;
            if (options && typeof options === 'object' && options.timeZone !== undefined) {
                return [nextLocales, options];
            }
            const nextOptions = options ? Object.assign({}, options) : {};
            nextOptions.timeZone = tzName;
            return [nextLocales, nextOptions];
        };

        if (typeof scope.Intl !== 'undefined' && scope.Intl.DateTimeFormat) {
            const OrigDTF = scope.Intl.DateTimeFormat;
            const origResolvedOptions = OrigDTF.prototype.resolvedOptions;
            try {
                OrigDTF.prototype.resolvedOptions = nativeWrap(function() {
                    const opts = origResolvedOptions.apply(this, arguments);
                    if (!opts.timeZone || opts.timeZone === tzName) {
                        opts.timeZone = tzName;
                    }
                    return opts;
                }, 'resolvedOptions', origResolvedOptions);
                const dtfProxy = nativeCtorWrap(new Proxy(OrigDTF, {
                    construct(target, args, newTarget) {
                        const pair = injectTzLocale(args[0], args[1]);
                        return Reflect.construct(target, pair, newTarget === dtfProxy ? target : newTarget);
                    },
                    apply(target, thisArg, args) {
                        const pair = injectTzLocale(args[0], args[1]);
                        return Reflect.apply(target, thisArg, pair);
                    }
                }), 'DateTimeFormat');
                Object.defineProperty(OrigDTF.prototype, 'constructor', {
                    value: dtfProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
                Object.defineProperty(scope.Intl, 'DateTimeFormat', {
                    value: dtfProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
            } catch (_) {}
        }

        const wrapLocaleOnlyIntl = (ctorName) => {
            if (typeof scope.Intl === 'undefined' || !scope.Intl[ctorName]) return;
            const OrigCtor = scope.Intl[ctorName];
            try {
                const ctorProxy = nativeCtorWrap(new Proxy(OrigCtor, {
                    construct(target, args, newTarget) {
                        const nextArgs = Array.prototype.slice.call(args);
                        if (nextArgs.length === 0) {
                            if (defaultLocale) nextArgs.push(defaultLocale);
                        } else if (nextArgs[0] === undefined && defaultLocale) {
                            nextArgs[0] = defaultLocale;
                        }
                        return Reflect.construct(target, nextArgs, newTarget === ctorProxy ? target : newTarget);
                    },
                    apply(target, thisArg, args) {
                        const nextArgs = Array.prototype.slice.call(args);
                        if (nextArgs.length === 0) {
                            if (defaultLocale) nextArgs.push(defaultLocale);
                        } else if (nextArgs[0] === undefined && defaultLocale) {
                            nextArgs[0] = defaultLocale;
                        }
                        return Reflect.apply(target, thisArg, nextArgs);
                    }
                }), ctorName);
                if (OrigCtor.prototype) {
                    Object.defineProperty(OrigCtor.prototype, 'constructor', {
                        value: ctorProxy,
                        writable: true,
                        configurable: true,
                        enumerable: false
                    });
                }
                Object.defineProperty(scope.Intl, ctorName, {
                    value: ctorProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
            } catch (_) {}
        };
        for (const intlName of ['NumberFormat', 'Collator', 'RelativeTimeFormat', 'PluralRules', 'ListFormat', 'Segmenter', 'DisplayNames']) {
            wrapLocaleOnlyIntl(intlName);
        }

        if (typeof scope.Date !== 'undefined' && scope.Date.prototype) {
            const OrigDate = scope.Date;
            const dProto = OrigDate.prototype;
            const origGetTime = dProto.getTime;
            const origSetTime = dProto.setTime;
            const origToString = dProto.toString;
            const origToDateString = dProto.toDateString;
            const origToTimeString = dProto.toTimeString;
            const origGetUTCFullYear = dProto.getUTCFullYear;
            const origGetUTCMonth = dProto.getUTCMonth;
            const origGetUTCDate = dProto.getUTCDate;
            const origGetUTCDay = dProto.getUTCDay;
            const origGetUTCHours = dProto.getUTCHours;
            const origGetUTCMinutes = dProto.getUTCMinutes;
            const origGetUTCSeconds = dProto.getUTCSeconds;
            const origGetUTCMilliseconds = dProto.getUTCMilliseconds;

            const toWallMs = (utcMs) => utcMs - tzOffsetMinutes(tzName, utcMs) * 60000;
            const wallToUtcMs = (y, m, d, hh, mm, ss, ms) => {
                const approxUtc = OrigDate.UTC(y, m, d, hh, mm, ss, ms);
                if (Number.isNaN(approxUtc)) return NaN;
                const off1 = tzOffsetMinutes(tzName, approxUtc + tzOffsetMinutes(tzName, approxUtc) * 60000);
                return approxUtc + off1 * 60000;
            };
            const currentWallObj = (dateInst) => {
                const ms = origGetTime.call(dateInst);
                if (Number.isNaN(ms)) return null;
                return new OrigDate(toWallMs(ms));
            };

            dProto.getTimezoneOffset = nativeWrap(function() {
                const ms = origGetTime.call(this);
                return Number.isNaN(ms) ? NaN : tzOffsetMinutes(tzName, ms);
            }, 'getTimezoneOffset', dProto.getTimezoneOffset);

            dProto.toDateString = nativeWrap(function() {
                if (Number.isNaN(origGetTime.call(this))) return origToDateString.call(this);
                return nyWall(this, tzName).datePart;
            }, 'toDateString', origToDateString);

            dProto.toTimeString = nativeWrap(function() {
                if (Number.isNaN(origGetTime.call(this))) return origToTimeString.call(this);
                return nyWall(this, tzName).timePart;
            }, 'toTimeString', origToTimeString);

            dProto.toString = nativeWrap(function() {
                if (Number.isNaN(origGetTime.call(this))) return origToString.call(this);
                const w = nyWall(this, tzName);
                return w.datePart + ' ' + w.timePart;
            }, 'toString', origToString);

            for (const mName of ['toLocaleString', 'toLocaleDateString', 'toLocaleTimeString']) {
                const origLocaleFn = dProto[mName];
                if (typeof origLocaleFn === 'function') {
                    dProto[mName] = nativeWrap(function(locales, options) {
                        if (Number.isNaN(origGetTime.call(this))) {
                            return origLocaleFn.apply(this, arguments);
                        }
                        const pair = injectTzLocale(locales, options);
                        return origLocaleFn.call(this, pair[0], pair[1]);
                    }, mName, origLocaleFn);
                }
            }

            const localGetters = [
                ['getFullYear', origGetUTCFullYear],
                ['getMonth', origGetUTCMonth],
                ['getDate', origGetUTCDate],
                ['getDay', origGetUTCDay],
                ['getHours', origGetUTCHours],
                ['getMinutes', origGetUTCMinutes],
                ['getSeconds', origGetUTCSeconds],
                ['getMilliseconds', origGetUTCMilliseconds]
            ];
            for (const [name, utcFn] of localGetters) {
                dProto[name] = nativeWrap(function() {
                    const w = currentWallObj(this);
                    return w ? utcFn.call(w) : NaN;
                }, name, dProto[name]);
            }
            if (typeof dProto.getYear === 'function') {
                dProto.getYear = nativeWrap(function() {
                    const w = currentWallObj(this);
                    return w ? (origGetUTCFullYear.call(w) - 1900) : NaN;
                }, 'getYear', dProto.getYear);
            }

            const installWallSetter = (name, applyArgs) => {
                if (typeof dProto[name] !== 'function') return;
                dProto[name] = nativeWrap(function() {
                    const w = currentWallObj(this);
                    if (!w) return origSetTime.call(this, NaN);
                    const p = [
                        origGetUTCFullYear.call(w),
                        origGetUTCMonth.call(w),
                        origGetUTCDate.call(w),
                        origGetUTCHours.call(w),
                        origGetUTCMinutes.call(w),
                        origGetUTCSeconds.call(w),
                        origGetUTCMilliseconds.call(w)
                    ];
                    applyArgs(p, arguments);
                    return origSetTime.call(this, wallToUtcMs(p[0], p[1], p[2], p[3], p[4], p[5], p[6]));
                }, name, dProto[name]);
            };
            installWallSetter('setMilliseconds', (p, a) => { p[6] = Number(a[0]); });
            installWallSetter('setSeconds', (p, a) => { p[5] = Number(a[0]); if (a.length > 1) p[6] = Number(a[1]); });
            installWallSetter('setMinutes', (p, a) => { p[4] = Number(a[0]); if (a.length > 1) p[5] = Number(a[1]); if (a.length > 2) p[6] = Number(a[2]); });
            installWallSetter('setHours', (p, a) => { p[3] = Number(a[0]); if (a.length > 1) p[4] = Number(a[1]); if (a.length > 2) p[5] = Number(a[2]); if (a.length > 3) p[6] = Number(a[3]); });
            installWallSetter('setDate', (p, a) => { p[2] = Number(a[0]); });
            installWallSetter('setMonth', (p, a) => { p[1] = Number(a[0]); if (a.length > 1) p[2] = Number(a[1]); });
            installWallSetter('setFullYear', (p, a) => { p[0] = Number(a[0]); if (a.length > 1) p[1] = Number(a[1]); if (a.length > 2) p[2] = Number(a[2]); });
            installWallSetter('setYear', (p, a) => { const y = Number(a[0]); p[0] = (y >= 0 && y <= 99) ? (1900 + y) : y; });

            const LOCAL_ISO_RE = /^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,3}))?)?$/;
            try {
                const dateProxy = nativeCtorWrap(new Proxy(OrigDate, {
                    construct(target, a, newTarget) {
                        const isDirect = newTarget === dateProxy;
                        if (!a || a.length === 0) {
                            return isDirect ? new target() : Reflect.construct(target, [], newTarget);
                        }
                        if (a.length === 1) {
                            const a0 = a[0];
                            if (typeof a0 === 'string') {
                                const m = LOCAL_ISO_RE.exec(a0.trim());
                                if (m) {
                                    const msVal = wallToUtcMs(
                                        Number(m[1]), Number(m[2]) - 1, Number(m[3]),
                                        Number(m[4]), Number(m[5]), m[6] ? Number(m[6]) : 0, m[7] ? Number(m[7].padEnd(3, '0')) : 0
                                    );
                                    return isDirect ? new target(msVal) : Reflect.construct(target, [msVal], newTarget);
                                }
                            }
                            return isDirect ? new target(a0) : Reflect.construct(target, [a0], newTarget);
                        }
                        const yRaw = Number(a[0]);
                        const year = (yRaw >= 0 && yRaw <= 99) ? 1900 + Math.trunc(yRaw) : yRaw;
                        const month = Number(a[1]);
                        const day = a.length > 2 ? Number(a[2]) : 1;
                        const hr = a.length > 3 ? Number(a[3]) : 0;
                        const min = a.length > 4 ? Number(a[4]) : 0;
                        const sec = a.length > 5 ? Number(a[5]) : 0;
                        const ms = a.length > 6 ? Number(a[6]) : 0;
                        const utcMs = wallToUtcMs(year, month, day, hr, min, sec, ms);
                        return isDirect ? new target(utcMs) : Reflect.construct(target, [utcMs], newTarget);
                    },
                    apply() {
                        return new OrigDate().toString();
                    }
                }), 'Date');
                Object.defineProperty(OrigDate.prototype, 'constructor', {
                    value: dateProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
                Object.defineProperty(scope, 'Date', {
                    value: dateProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });

                if (OrigDate.parse) {
                    const origDateParse = OrigDate.parse;
                    const hookedDateParse = function(dateStr) {
                        if (typeof dateStr === 'string') {
                            const m = LOCAL_ISO_RE.exec(dateStr.trim());
                            if (m) {
                                return wallToUtcMs(
                                    Number(m[1]), Number(m[2]) - 1, Number(m[3]),
                                    Number(m[4]), Number(m[5]), m[6] ? Number(m[6]) : 0, m[7] ? Number(m[7].padEnd(3, '0')) : 0
                                );
                            }
                        }
                        return origDateParse.apply(this, arguments);
                    };
                    OrigDate.parse = nativeWrap(hookedDateParse, 'parse', origDateParse);
                }
            } catch (_) {}
        }
    }

    installDateAndIntlSpoof(typeof globalThis !== 'undefined' ? globalThis : window, SPOOFED_TIMEZONE, SAFE_DEFAULT_LOCALE, registerNative, registerNativeCtor);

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

    // --- 5. Font Enumeration Shield ---
    // Balanced constrains FontFaceSet.check to core Linux/web-safe families with zero layout overhead;
    // Strict applies Linux/web-safe allowlisting and blocks layout/canvas/CSS local font probing.
    if (typeof window !== 'undefined' && 'queryLocalFonts' in window) {
        const hookedQueryLocalFonts = function() {
            recordDefense('fonts', 1);
            return Promise.resolve([]);
        };
        window.queryLocalFonts = registerNative(hookedQueryLocalFonts, 'queryLocalFonts');
    }

    const GENERIC_FONT_FAMILIES = new Set([
        'sans-serif', 'serif', 'monospace', 'cursive', 'fantasy', 'system-ui',
        'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded', 'emoji', 'math', 'fangsong'
    ]);

    function extractCheckedFontFamilies(fontSpec) {
        if (typeof fontSpec !== 'string') return [];
        const match = fontSpec.match(/^\s*(?:[\w-]+\s+)*[\d.]+(?:px|pt|em|rem|ex|ch|vw|vh|vmin|vmax|%)(?:\s*\/\s*[\d.]+(?:px|pt|em|rem|%)?)?\s+(.+)$/i);
        const rawList = match ? match[1] : fontSpec;
        return rawList
            .split(',')
            .map(part => part.trim().replace(/^['"]|['"]$/g, '').toLowerCase())
            .filter(Boolean);
    }

    const fontSetCache = new WeakMap();

    function getLoadedFontFamilies(fontSet) {
        const target = fontSet || (typeof document !== 'undefined' && document.fonts ? document.fonts : null);
        if (!target || typeof target.forEach !== 'function') return new Set();
        const curSize = typeof target.size === 'number' ? target.size : -1;
        let cached = fontSetCache.get(target);
        if (cached && !cached.dirty && cached.size === curSize) {
            return cached.loaded;
        }
        const loaded = new Set();
        try {
            target.forEach(face => {
                if (face && face.family) {
                    loaded.add(String(face.family).trim().replace(/^['"]|['"]$/g, '').toLowerCase());
                }
            });
        } catch (_) {}
        if (!cached) {
            cached = { size: curSize, dirty: false, loaded };
            fontSetCache.set(target, cached);
            if (typeof target.addEventListener === 'function') {
                const markDirty = () => { cached.dirty = true; };
                try {
                    target.addEventListener('loadingdone', markDirty);
                    target.addEventListener('loadingerror', markDirty);
                } catch (_) {}
            }
        } else {
            cached.size = curSize;
            cached.dirty = false;
            cached.loaded = loaded;
        }
        return loaded;
    }

    const ALLOWED_LINUX_FONTS = new Set([
        'liberation sans', 'liberation serif', 'liberation mono',
        'dejavu sans', 'dejavu serif', 'dejavu sans mono',
        'noto color emoji',
        'arial', 'helvetica', 'times', 'times new roman',
        'courier', 'courier new',
        'sans-serif', 'serif', 'monospace', 'system-ui',
        'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded', 'emoji', 'math', 'fangsong'
    ]);
    const ALLOWED_STRICT_FONTS = new Set([
        'arial', 'times new roman', 'courier new',
        'sans-serif', 'serif', 'monospace', 'cursive', 'fantasy', 'system-ui',
        'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded', 'emoji', 'math', 'fangsong'
    ]);

    let sanitizeRectTarget = (_owner, readFn) => readFn();

    if (STRICT_FP_MODE) {
        const FORBIDDEN_FONTS = new Set([
            'bookman old style', 'bookman', 'urw bookman',
            'century', 'century schoolbook', 'century gothic', 'c059',
            'palatino', 'palatino linotype', 'p052', 'z003', 'urw gothic',
            'bitstream vera sans mono', 'bitstream vera sans', 'bitstream vera serif',
            'apple color emoji', 'sf pro', 'sf pro text', 'sf pro display',
            'helvetica neue', 'lucida grande', 'monaco', 'menlo',
            'consolas', 'segoe ui', 'calibri', 'cambria',
            'georgia', 'verdana', 'tahoma', 'trebuchet ms', 'comic sans ms', 'impact',
            'droidsans', 'droid serif', 'freesans', 'freemono', 'freeserif', 'ubuntu'
        ]);

        const isAllowedStrictFont = (fam, loadedSet) => {
            if (!fam) return false;
            if (FORBIDDEN_FONTS.has(fam)) return false;
            if (ALLOWED_STRICT_FONTS.has(fam)) return true;
            return loadedSet ? loadedSet.has(fam) : false;
        };

        const hasDisallowedFont = (fontStr, loadedSet) => {
            const loaded = loadedSet || getLoadedFontFamilies();
            const families = extractCheckedFontFamilies(fontStr);
            if (families.length === 0) return false;
            return families.some(f => !isAllowedStrictFont(f, loaded));
        };

        const sanitizeFontFamilyList = (rawList, loadedSet) => {
            if (typeof rawList !== 'string') return rawList;
            const loaded = loadedSet || getLoadedFontFamilies();
            const kept = [];
            for (const part of rawList.split(',')) {
                const trimmed = part.trim();
                const cleaned = trimmed.replace(/^['"]|['"]$/g, '').toLowerCase();
                if (cleaned && isAllowedStrictFont(cleaned, loaded)) {
                    kept.push(trimmed);
                }
            }
            if (kept.length > 0) return kept.join(', ');
            // Always collapse unknown font probes to uniform default without guessing mono/serif
            return 'sans-serif';
        };

        const sanitizeFontString = (fontStr) => {
            if (typeof fontStr !== 'string') return fontStr;
            const loaded = getLoadedFontFamilies();
            const match = fontStr.match(/^(\s*(?:[\w-]+\s+)*[\d.]+(?:px|pt|em|rem|ex|ch|vw|vh|vmin|vmax|%)(?:\s*\/\s*[\d.]+(?:px|pt|em|rem|%)?)?\s+)(.+)$/i);
            if (match) {
                return match[1] + sanitizeFontFamilyList(match[2], loaded);
            }
            return sanitizeFontFamilyList(fontStr, loaded);
        };

        const sanitizeCssText = (cssText) => {
            if (typeof cssText !== 'string') return cssText;
            let changed = false;
            const replaced = cssText.replace(/(^|[;\s{])(font-family|font)\s*:\s*([^;!}]+)(!important)?/gi, (full, prefix, prop, val, imp) => {
                if (hasDisallowedFont(val)) {
                    changed = true;
                    return `${prefix}${prop}: ${sanitizeFontString(val)}${imp || ''}`;
                }
                return full;
            });
            return { changed, cssText: replaced };
        };

        // Capture native CSS setters BEFORE wrapping CSSStyleDeclaration so layout measurement
        // hooks can swap inline fonts cleanly without recursion or leaving dirty DOM state.
        let nativeSetProperty = null;
        let nativeSetFontFamily = null;
        let nativeSetFont = null;
        if (typeof CSSStyleDeclaration !== 'undefined' && CSSStyleDeclaration.prototype) {
            const styleProto = CSSStyleDeclaration.prototype;
            nativeSetProperty = styleProto.setProperty || null;
            const ffDesc = Object.getOwnPropertyDescriptor(styleProto, 'fontFamily');
            nativeSetFontFamily = (ffDesc && ffDesc.set)
                ? ffDesc.set
                : (nativeSetProperty ? function(v) { nativeSetProperty.call(this, 'font-family', v); } : null);
            const fDesc = Object.getOwnPropertyDescriptor(styleProto, 'font');
            nativeSetFont = (fDesc && fDesc.set)
                ? fDesc.set
                : (nativeSetProperty ? function(v) { nativeSetProperty.call(this, 'font', v); } : null);

            if (nativeSetProperty) {
                const hookedSetProperty = function(prop, val, priority) {
                    try {
                        if (typeof prop === 'string' && typeof val === 'string' && prop.length >= 4 && /font/i.test(prop)) {
                            const pLower = prop.trim().toLowerCase();
                            if ((pLower === 'font-family' || pLower === 'font') && hasDisallowedFont(val)) {
                                recordDefense('fonts', 1);
                                return nativeSetProperty.call(this, prop, sanitizeFontString(val), priority);
                            }
                        }
                    } catch (_) {}
                    return arguments.length <= 3
                        ? nativeSetProperty.call(this, prop, val, priority)
                        : nativeSetProperty.apply(this, arguments);
                };
                styleProto.setProperty = registerNative(hookedSetProperty, 'setProperty', nativeSetProperty);
            }

            const hookStyleFontProp = (propName, desc) => {
                if (!desc || !desc.set || !desc.configurable) return;
                const origSet = desc.set;
                const hookedSet = function(val) {
                    try {
                        if (typeof val === 'string' && hasDisallowedFont(val)) {
                            recordDefense('fonts', 1);
                            return origSet.call(this, sanitizeFontString(val));
                        }
                    } catch (_) {}
                    return origSet.call(this, val);
                };
                try {
                    Object.defineProperty(styleProto, propName, {
                        get: desc.get,
                        set: registerNative(hookedSet, 'set ' + propName, origSet),
                        enumerable: desc.enumerable,
                        configurable: true,
                    });
                } catch (_) {}
            };
            hookStyleFontProp('fontFamily', ffDesc);
            hookStyleFontProp('font', fDesc);

            const cssTextDesc = Object.getOwnPropertyDescriptor(styleProto, 'cssText');
            if (cssTextDesc && cssTextDesc.set && cssTextDesc.configurable) {
                const origCssTextSet = cssTextDesc.set;
                const hookedCssTextSet = function(val) {
                    try {
                        if (typeof val === 'string' && /font/i.test(val)) {
                            const res = sanitizeCssText(val);
                            if (res.changed) {
                                recordDefense('fonts', 1);
                                return origCssTextSet.call(this, res.cssText);
                            }
                        }
                    } catch (_) {}
                    return origCssTextSet.call(this, val);
                };
                try {
                    Object.defineProperty(styleProto, 'cssText', {
                        get: cssTextDesc.get,
                        set: registerNative(hookedCssTextSet, 'set cssText', origCssTextSet),
                        enumerable: cssTextDesc.enumerable,
                        configurable: true,
                    });
                } catch (_) {}
            }
        }

        if (typeof Element !== 'undefined' && Element.prototype && Element.prototype.setAttribute) {
            const origSetAttr = Element.prototype.setAttribute;
            const hookedSetAttr = function(name, value) {
                try {
                    if (
                        typeof name === 'string' &&
                        name.length === 5 &&
                        (name === 'style' || name.toLowerCase() === 'style') &&
                        typeof value === 'string' &&
                        /font/i.test(value)
                    ) {
                        const res = sanitizeCssText(value);
                        if (res.changed) {
                            recordDefense('fonts', 1);
                            return origSetAttr.call(this, name, res.cssText);
                        }
                    }
                } catch (_) {}
                return arguments.length === 2
                    ? origSetAttr.call(this, name, value)
                    : origSetAttr.apply(this, arguments);
            };
            Element.prototype.setAttribute = registerNative(hookedSetAttr, 'setAttribute', origSetAttr);
        }

        const sanitizedCleanStyles = new WeakMap();

        const getPendingInlineFontStyle = (el) => {
            if (!el || typeof el.hasAttribute !== 'function' || !el.hasAttribute('style')) {
                return null;
            }
            const raw = el.getAttribute('style');
            if (typeof raw !== 'string' || !/font/i.test(raw)) {
                return null;
            }
            if (sanitizedCleanStyles.get(el) === raw) {
                return null;
            }
            return raw;
        };

        const callWithSanitizedInlineFont = (el, owner, origFn) => {
            const raw = getPendingInlineFontStyle(el);
            if (raw === null) return origFn.call(owner);
            const st = el.style;
            if (!st) return origFn.call(owner);
            const origFamily = st.fontFamily;
            if (origFamily && nativeSetFontFamily && hasDisallowedFont(origFamily)) {
                recordDefense('fonts', 1);
                nativeSetFontFamily.call(st, sanitizeFontString(origFamily));
                try {
                    return origFn.call(owner);
                } finally {
                    nativeSetFontFamily.call(st, origFamily);
                }
            }
            const origFont = !origFamily ? st.font : '';
            if (origFont && nativeSetFont && hasDisallowedFont(origFont)) {
                recordDefense('fonts', 1);
                nativeSetFont.call(st, sanitizeFontString(origFont));
                try {
                    return origFn.call(owner);
                } finally {
                    nativeSetFont.call(st, origFont);
                }
            }
            sanitizedCleanStyles.set(el, raw);
            return origFn.call(owner);
        };

        if (typeof HTMLElement !== 'undefined' && HTMLElement.prototype) {
            const owDesc = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetWidth');
            if (owDesc && owDesc.get && owDesc.configurable) {
                const origOW = owDesc.get;
                const hookedOW = function() {
                    return callWithSanitizedInlineFont(this, this, origOW);
                };
                try {
                    Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
                        get: registerNative(hookedOW, 'get offsetWidth', origOW),
                        enumerable: owDesc.enumerable,
                        configurable: true,
                    });
                } catch (_) {}
            }
            const ohDesc = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
            if (ohDesc && ohDesc.get && ohDesc.configurable) {
                const origOH = ohDesc.get;
                const hookedOH = function() {
                    return callWithSanitizedInlineFont(this, this, origOH);
                };
                try {
                    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
                        get: registerNative(hookedOH, 'get offsetHeight', origOH),
                        enumerable: ohDesc.enumerable,
                        configurable: true,
                    });
                } catch (_) {}
            }
        }

        const getRangeEl = (r) => {
            try {
                const c = r && r.commonAncestorContainer;
                return c ? (c.nodeType === 1 ? c : c.parentElement) : null;
            } catch (_) { return null; }
        };
        sanitizeRectTarget = (owner, origFn) => {
            const el = (typeof Range !== 'undefined' && owner instanceof Range)
                ? getRangeEl(owner)
                : owner;
            return callWithSanitizedInlineFont(el, owner, origFn);
        };

        if (typeof CanvasRenderingContext2D !== 'undefined' && CanvasRenderingContext2D.prototype && CanvasRenderingContext2D.prototype.measureText) {
            const origMeasureText = CanvasRenderingContext2D.prototype.measureText;
            const ctxFontDesc = Object.getOwnPropertyDescriptor(CanvasRenderingContext2D.prototype, 'font');
            const hookedMeasureText = function() {
                try {
                    if (ctxFontDesc && ctxFontDesc.get && ctxFontDesc.set) {
                        const origFont = ctxFontDesc.get.call(this);
                        if (origFont && hasDisallowedFont(origFont)) {
                            recordDefense('fonts', 1);
                            ctxFontDesc.set.call(this, sanitizeFontString(origFont));
                            try {
                                return origMeasureText.apply(this, arguments);
                            } finally {
                                ctxFontDesc.set.call(this, origFont);
                            }
                        }
                    }
                } catch (_) {}
                return origMeasureText.apply(this, arguments);
            };
            CanvasRenderingContext2D.prototype.measureText = registerNative(hookedMeasureText, 'measureText', origMeasureText);
        }

        const makeStrictFontCheck = (origFn) => function(font) {
            try {
                const loaded = getLoadedFontFamilies(this);
                const families = extractCheckedFontFamilies(font);
                const explicit = families.filter(f => !GENERIC_FONT_FAMILIES.has(f));
                if (explicit.length > 0 && !explicit.some(f => isAllowedStrictFont(f, loaded))) {
                    recordDefense('fonts', 1);
                    return false;
                }
            } catch (_) {}
            return origFn.apply(this, arguments);
        };
        if (typeof FontFaceSet !== 'undefined' && FontFaceSet.prototype && FontFaceSet.prototype.check) {
            const origFontCheck = FontFaceSet.prototype.check;
            FontFaceSet.prototype.check = registerNative(makeStrictFontCheck(origFontCheck), 'check', origFontCheck);
        } else if (typeof document !== 'undefined' && document.fonts && document.fonts.check) {
            const origDocCheck = document.fonts.check;
            document.fonts.check = registerNative(makeStrictFontCheck(origDocCheck), 'check', origDocCheck);
        }
    } else {
        if (typeof FontFaceSet !== 'undefined' && FontFaceSet.prototype && FontFaceSet.prototype.check) {
            const origFontCheck = FontFaceSet.prototype.check;
            const hookedFontCheck = function(font) {
                try {
                    const families = extractCheckedFontFamilies(font);
                    const explicit = families.filter(f => !GENERIC_FONT_FAMILIES.has(f));
                    if (explicit.length > 0) {
                        const loaded = getLoadedFontFamilies(this);
                        const allowed = explicit.some(f => loaded.has(f) || ALLOWED_LINUX_FONTS.has(f));
                        if (!allowed) {
                            recordDefense('fonts', 1);
                            return false;
                        }
                    }
                } catch (_) {}
                return origFontCheck.apply(this, arguments);
            };
            FontFaceSet.prototype.check = registerNative(hookedFontCheck, 'check', origFontCheck);
        }
    }

    // --- 5b. ClientRects Fingerprinting Protection ---
    // Deterministic subpixel perturbation per session+domain across Element and Range rects,
    // preserving exact 0 dimensions, geometric invariants (right = x + width), and DOMRect/DOMRectList APIs.
    try {
        const rectDelta = (baseSeed, saltTag, rawVal) => {
            if (!rawVal || !Number.isFinite(rawVal)) return 0;
            let h = (baseSeed ^ saltTag) >>> 0;
            const q = Math.round(rawVal * 64);
            h ^= (q | 0);
            h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
            h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
            h = (h ^ (h >>> 16)) >>> 0;
            const sign = (h & 1) ? 1 : -1;
            const mag = 0.004 + ((h >>> 1) % 97) * 0.00065;
            return sign * mag;
        };

        const perturbDomRect = (rect) => {
            if (!rect) return rect;
            const rx = rect.x;
            const ry = rect.y;
            const rw = rect.width;
            const rh = rect.height;
            if (rx === 0 && ry === 0 && rw === 0 && rh === 0) return rect;
            const baseSeed = getDomainSeed();
            const nx = rx === 0 ? 0 : rx + rectDelta(baseSeed, 0x52435431, rx);
            const ny = ry === 0 ? 0 : ry + rectDelta(baseSeed, 0x52435432, ry);
            const nw = rw === 0 ? 0 : Math.max(0.001, rw + rectDelta(baseSeed, 0x52435433, rw));
            const nh = rh === 0 ? 0 : Math.max(0.001, rh + rectDelta(baseSeed, 0x52435434, rh));
            if (typeof DOMRect === 'function') {
                return new DOMRect(nx, ny, nw, nh);
            }
            return {
                x: nx, y: ny, width: nw, height: nh,
                left: nx, top: ny, right: nx + nw, bottom: ny + nh,
                toJSON: function() {
                    return { x: nx, y: ny, width: nw, height: nh, left: nx, top: ny, right: nx + nw, bottom: ny + nh };
                }
            };
        };

        const perturbDomRectList = (rectList) => {
            if (!rectList || typeof rectList.length !== 'number') return rectList;
            const items = [];
            for (let i = 0; i < rectList.length; i++) {
                items.push(perturbDomRect(rectList[i]));
            }
            const proto = (typeof DOMRectList !== 'undefined' && DOMRectList.prototype) ? DOMRectList.prototype : Array.prototype;
            const out = Object.create(proto);
            for (let i = 0; i < items.length; i++) {
                Object.defineProperty(out, i, { value: items[i], enumerable: true, configurable: true });
            }
            Object.defineProperties(out, {
                length: { value: items.length, enumerable: false, configurable: true },
                item: {
                    value: registerNative(function(idx) {
                        const n = Number(idx);
                        return (n >= 0 && n < items.length) ? items[n] : null;
                    }, 'item'),
                    enumerable: false,
                    configurable: true
                }
            });
            if (typeof Symbol !== 'undefined' && Symbol.iterator) {
                Object.defineProperty(out, Symbol.iterator, {
                    value: function*() {
                        for (let i = 0; i < items.length; i++) yield items[i];
                    },
                    enumerable: false,
                    configurable: true
                });
            }
            return out;
        };

        for (const ProtoOwner of [typeof Element !== 'undefined' ? Element.prototype : null, typeof Range !== 'undefined' ? Range.prototype : null]) {
            if (!ProtoOwner) continue;
            if (ProtoOwner.getBoundingClientRect) {
                const origGetRect = ProtoOwner.getBoundingClientRect;
                ProtoOwner.getBoundingClientRect = registerNative(
                    STRICT_FP_MODE
                        ? function() {
                            return perturbDomRect(sanitizeRectTarget(this, origGetRect));
                        }
                        : function() {
                            return perturbDomRect(origGetRect.call(this));
                        },
                    'getBoundingClientRect',
                    origGetRect
                );
            }
            if (ProtoOwner.getClientRects) {
                const origGetRects = ProtoOwner.getClientRects;
                ProtoOwner.getClientRects = registerNative(
                    STRICT_FP_MODE
                        ? function() {
                            return perturbDomRectList(sanitizeRectTarget(this, origGetRects));
                        }
                        : function() {
                            return perturbDomRectList(origGetRects.call(this));
                        },
                    'getClientRects',
                    origGetRects
                );
            }
        }
    } catch (_) {}

    // --- 6. Canvas Fingerprinting Protection (Non-Destructive) ---
    // Perturbs 2D getImageData and exported snapshots using domain-bound deterministic noise
    // on an offscreen clone, never altering live <canvas> contents or transparent alpha=0 pixels.
    let origGetImageData = null;
    let origPutImageData = null;
    let origOffscreenGetImageData = null;
    let origOffscreenPutImageData = null;

    function applyRgbaPixelNoise(data, seed) {
        const len = data.length;
        const totalPixels = Math.floor(len / 4);
        if (totalPixels <= 0) return false;
        const prng = createPrng(seed);
        const targetCount = Math.min(32, Math.max(4, Math.floor(len / 128)));
        const maxAttempts = Math.min(totalPixels, targetCount * 16);
        let modified = false;
        let perturbed = 0;
        function perturbOpaquePixel(pixelIdx) {
            if (data[pixelIdx + 3] === 0) return false;
            const channel = pixelIdx + Math.floor(prng() * 3);
            const delta = prng() < 0.5 ? 1 : -1;
            data[channel] = Math.max(0, Math.min(255, data[channel] + delta));
            perturbed++;
            modified = true;
            return true;
        }
        for (let k = 0; k < maxAttempts && perturbed < targetCount; k++) {
            const pixelIdx = Math.floor(prng() * totalPixels) * 4;
            perturbOpaquePixel(pixelIdx);
        }
        // Fallback for sparse canvases (e.g. wide banners drawn only in one corner)
        if (!modified) {
            const start = Math.floor(prng() * totalPixels);
            const limit = Math.min(4, targetCount);
            for (let offset = 0; offset < totalPixels && perturbed < limit; offset++) {
                const pixelIdx = ((start + offset) % totalPixels) * 4;
                perturbOpaquePixel(pixelIdx);
            }
        }
        return modified;
    }

    function wrapGetImageData(origFn) {
        let singlePixelReads = 0;
        let lastSinglePixelTime = 0;
        return function(sx, sy, sw, sh, settings) {
            const imgData = origFn.apply(this, arguments);
            try {
                const data = imgData && imgData.data;
                const canvasEl = this.canvas;
                const isTinyCanary = canvasEl && canvasEl.width <= 4 && canvasEl.height <= 4;
                if (data && !isTinyCanary) {
                    const isSingleProbe = (data.length <= 4 && (sw <= 1 && sh <= 1));
                    if (isSingleProbe) {
                        const now = Date.now();
                        if (now - lastSinglePixelTime > 300) {
                            singlePixelReads = 0;
                        }
                        lastSinglePixelTime = now;
                        singlePixelReads++;
                        // Allow isolated 1x1 eyedropper clicks through untouched
                        if (singlePixelReads <= 4) {
                            return imgData;
                        }
                    }
                    const seed = (getDomainSeed() ^ (sx * 17) ^ (sy * 37) ^ (sw * 131) ^ (sh * 7919)) >>> 0;
                    if (applyRgbaPixelNoise(data, seed)) {
                        recordDefense('canvas', 1);
                    }
                }
            } catch (_) {}
            return imgData;
        };
    }

    if (typeof CanvasRenderingContext2D !== 'undefined') {
        origGetImageData = CanvasRenderingContext2D.prototype.getImageData;
        origPutImageData = CanvasRenderingContext2D.prototype.putImageData;
        const hookedGetImageData = wrapGetImageData(origGetImageData);
        CanvasRenderingContext2D.prototype.getImageData = registerNative(hookedGetImageData, 'getImageData', origGetImageData);

        if (CanvasRenderingContext2D.prototype.isPointInPath) {
            const origPointInPath = CanvasRenderingContext2D.prototype.isPointInPath;
            const hookedPointInPath = function(x, y, fillRule) {
                if (arguments.length >= 2 && typeof x === 'number' && typeof y === 'number' && Number.isFinite(x) && Number.isFinite(y)) {
                    const hasSubpixel = (Math.abs(x - Math.round(x)) > 0.0001) || (Math.abs(y - Math.round(y)) > 0.0001);
                    if (hasSubpixel) {
                        const seed = (getDomainSeed() ^ 0x50415448) >>> 0;
                        const prng = createPrng(seed);
                        const dx = (prng() - 0.5) * 0.0005;
                        const dy = (prng() - 0.5) * 0.0005;
                        return origPointInPath.call(this, x + dx, y + dy, fillRule);
                    }
                }
                return origPointInPath.apply(this, arguments);
            };
            CanvasRenderingContext2D.prototype.isPointInPath = registerNative(hookedPointInPath, 'isPointInPath', origPointInPath);
        }

        if (CanvasRenderingContext2D.prototype.isPointInStroke) {
            const origPointInStroke = CanvasRenderingContext2D.prototype.isPointInStroke;
            const hookedPointInStroke = function(x, y) {
                if (arguments.length >= 2 && typeof x === 'number' && typeof y === 'number' && Number.isFinite(x) && Number.isFinite(y)) {
                    const hasSubpixel = (Math.abs(x - Math.round(x)) > 0.0001) || (Math.abs(y - Math.round(y)) > 0.0001);
                    if (hasSubpixel) {
                        const seed = (getDomainSeed() ^ 0x5354524B) >>> 0;
                        const prng = createPrng(seed);
                        const dx = (prng() - 0.5) * 0.0005;
                        const dy = (prng() - 0.5) * 0.0005;
                        return origPointInStroke.call(this, x + dx, y + dy);
                    }
                }
                return origPointInStroke.apply(this, arguments);
            };
            CanvasRenderingContext2D.prototype.isPointInStroke = registerNative(hookedPointInStroke, 'isPointInStroke', origPointInStroke);
        }
    }

    if (typeof OffscreenCanvasRenderingContext2D !== 'undefined') {
        origOffscreenGetImageData = OffscreenCanvasRenderingContext2D.prototype.getImageData;
        origOffscreenPutImageData = OffscreenCanvasRenderingContext2D.prototype.putImageData;
        const hookedOffscreenGetImageData = wrapGetImageData(origOffscreenGetImageData);
        OffscreenCanvasRenderingContext2D.prototype.getImageData = registerNative(hookedOffscreenGetImageData, 'getImageData', origOffscreenGetImageData);
    }

    function createPerturbedCanvasClone(sourceCanvas) {
        if (!sourceCanvas || sourceCanvas.width <= 4 || sourceCanvas.height <= 4) return null;
        if (!origGetImageData) return null;
        try {
            const isOffscreen = (typeof OffscreenCanvas !== 'undefined' && sourceCanvas instanceof OffscreenCanvas);
            let clone = null;
            if (isOffscreen) {
                clone = new OffscreenCanvas(sourceCanvas.width, sourceCanvas.height);
            } else if (typeof document !== 'undefined' && document.createElement) {
                clone = document.createElement('canvas');
                clone.width = sourceCanvas.width;
                clone.height = sourceCanvas.height;
            }
            if (!clone) return null;
            const cloneCtx = clone.getContext('2d');
            if (!cloneCtx) return null;

            cloneCtx.drawImage(sourceCanvas, 0, 0);

            const readFn = isOffscreen ? (origOffscreenGetImageData || cloneCtx.getImageData) : origGetImageData;
            const writeFn = isOffscreen ? (origOffscreenPutImageData || cloneCtx.putImageData) : (origPutImageData || cloneCtx.putImageData);
            const baseSeed = (getDomainSeed() ^ (sourceCanvas.width * 31) ^ (sourceCanvas.height * 7919)) >>> 0;
            const w = clone.width;
            const h = clone.height;

            // Scan full canvas when <= 512K pixels (covers wide EFF-style 2000x200 banners),
            // otherwise probe origin, center, and corner tiles until non-transparent pixels are perturbed.
            const regions = (w * h <= 524288)
                ? [[0, 0, w, h]]
                : (() => {
                    const rw = Math.min(w, 512);
                    const rh = Math.min(h, 256);
                    return [
                        [0, 0, rw, rh],
                        [Math.floor((w - rw) / 2), Math.floor((h - rh) / 2), rw, rh],
                        [Math.max(0, w - rw), 0, rw, rh],
                        [0, Math.max(0, h - rh), rw, rh],
                        [Math.max(0, w - rw), Math.max(0, h - rh), rw, rh]
                    ];
                })();

            for (let i = 0; i < regions.length; i++) {
                const [rx, ry, rw, rh] = regions[i];
                const img = readFn.call(cloneCtx, rx, ry, rw, rh);
                if (img && img.data && img.data.length >= 4 && applyRgbaPixelNoise(img.data, (baseSeed ^ (i * 2654435761)) >>> 0)) {
                    writeFn.call(cloneCtx, img, rx, ry);
                    recordDefense('canvas', 1);
                    break;
                }
            }
            return clone;
        } catch (_) {
            return null;
        }
    }

    if (typeof HTMLCanvasElement !== 'undefined') {
        const origToDataURL = HTMLCanvasElement.prototype.toDataURL;
        const hookedToDataURL = function(type) {
            const target = (this.width > 4 && this.height > 4 && createPerturbedCanvasClone(this)) || this;
            if (type && typeof type === 'string' && type.toLowerCase() === 'image/webp') {
                const res = origToDataURL.apply(target, arguments);
                if (res && res.startsWith('data:image/webp')) {
                    return res;
                }
                return 'data:image/webp;base64,UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==';
            }
            return origToDataURL.apply(target, arguments);
        };
        HTMLCanvasElement.prototype.toDataURL = registerNative(hookedToDataURL, 'toDataURL', origToDataURL);

        const origToBlob = HTMLCanvasElement.prototype.toBlob;
        const hookedToBlob = function(callback, type) {
            const target = (this.width > 4 && this.height > 4 && createPerturbedCanvasClone(this)) || this;
            if (typeof callback === 'function' && type && typeof type === 'string' && type.toLowerCase() === 'image/webp' && this.width <= 2 && this.height <= 2) {
                const args = Array.prototype.slice.call(arguments);
                args[0] = function(blob) {
                    if (blob && blob.type === 'image/webp') {
                        callback(blob);
                        return;
                    }
                    try {
                        const raw = atob('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==');
                        const bytes = new Uint8Array(raw.length);
                        for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
                        callback(new Blob([bytes], { type: 'image/webp' }));
                        return;
                    } catch (_) {}
                    callback(blob);
                };
                return origToBlob.apply(target, args);
            }
            return origToBlob.apply(target, arguments);
        };
        HTMLCanvasElement.prototype.toBlob = registerNative(hookedToBlob, 'toBlob', origToBlob);
    }

    if (typeof OffscreenCanvas !== 'undefined' && OffscreenCanvas.prototype.convertToBlob) {
        const origConvertToBlob = OffscreenCanvas.prototype.convertToBlob;
        const hookedConvertToBlob = function() {
            const target = (this.width > 4 && this.height > 4 && createPerturbedCanvasClone(this)) || this;
            return origConvertToBlob.apply(target, arguments);
        };
        OffscreenCanvas.prototype.convertToBlob = registerNative(hookedConvertToBlob, 'convertToBlob', origConvertToBlob);
    }

    if (typeof window !== 'undefined' && typeof window.createImageBitmap === 'function') {
        const origCreateImageBitmap = window.createImageBitmap;
        const hookedCreateImageBitmap = function(image) {
            const isCanvas = (typeof HTMLCanvasElement !== 'undefined' && image instanceof HTMLCanvasElement) ||
                (typeof OffscreenCanvas !== 'undefined' && image instanceof OffscreenCanvas);
            if (isCanvas && image.width > 4 && image.height > 4) {
                const clone = createPerturbedCanvasClone(image);
                if (clone) {
                    const args = Array.prototype.slice.call(arguments);
                    args[0] = clone;
                    return origCreateImageBitmap.apply(this, args);
                }
            }
            return origCreateImageBitmap.apply(this, arguments);
        };
        window.createImageBitmap = registerNative(hookedCreateImageBitmap, 'createImageBitmap', origCreateImageBitmap);
    }

    // --- 7. WebGL Spoofing & Readback Farbling ---
    // Coherent Safari/WebKit Apple GPU persona: normalizes WebGL1 + WebGL2 hardware limits,
    // allowlists Safari/Apple GPU extensions (eliminating Linux Mesa spoofing mismatches),
    // and perturbs readPixels buffers deterministically per origin.
    const TARGET_WEBGL_VENDOR = 'Apple Inc.';
    const TARGET_WEBGL_RENDERER = 'Apple GPU';

    function spoofWebGLParameter(pname, vendor, renderer) {
        switch (pname) {
            case 0x9245: return vendor;                                // UNMASKED_VENDOR_WEBGL
            case 0x9246: return renderer;                              // UNMASKED_RENDERER_WEBGL
            case 0x1F00: return 'WebKit';                              // VENDOR
            case 0x1F01: return 'WebKit WebGL';                        // RENDERER
            case 0x0D33: return 16384;                                 // MAX_TEXTURE_SIZE
            case 0x851C: return 16384;                                 // MAX_CUBE_MAP_TEXTURE_SIZE
            case 0x84E8: return 16384;                                 // MAX_RENDERBUFFER_SIZE
            case 0x0D3A: return new Int32Array([16384, 16384]);        // MAX_VIEWPORT_DIMS
            case 0x8073: return 2048;                                  // MAX_3D_TEXTURE_SIZE
            case 0x88FF: return 2048;                                  // MAX_ARRAY_TEXTURE_LAYERS
            case 0x846E: return new Float32Array([1, 1]);              // ALIASED_LINE_WIDTH_RANGE
            case 0x846D: return new Float32Array([1, 511]);            // ALIASED_POINT_SIZE_RANGE
            case 0x8872: return 16;                                    // MAX_TEXTURE_IMAGE_UNITS
            case 0x8B4C: return 16;                                    // MAX_VERTEX_TEXTURE_IMAGE_UNITS
            case 0x8B4D: return 32;                                    // MAX_COMBINED_TEXTURE_IMAGE_UNITS
            case 0x8DFC: return 31;                                    // MAX_VARYING_VECTORS
            case 0x8DFB: return 1024;                                  // MAX_VERTEX_UNIFORM_VECTORS
            case 0x8DFD: return 1024;                                  // MAX_FRAGMENT_UNIFORM_VECTORS
            case 0x8869: return 16;                                    // MAX_VERTEX_ATTRIBS
            case 0x8D57: return 4;                                     // MAX_SAMPLES
            // WebGL2 standardized Apple GPU limits (neutralize Linux Mesa caps)
            case 0x8A2F: return 24;                                    // MAX_UNIFORM_BUFFER_BINDINGS
            case 0x8A2B: return 12;                                    // MAX_VERTEX_UNIFORM_BLOCKS
            case 0x8A2D: return 12;                                    // MAX_FRAGMENT_UNIFORM_BLOCKS
            case 0x8A2E: return 24;                                    // MAX_COMBINED_UNIFORM_BLOCKS
            case 0x8A30: return 65536;                                 // MAX_UNIFORM_BLOCK_SIZE
            case 0x8B4A: return 4096;                                  // MAX_VERTEX_UNIFORM_COMPONENTS
            case 0x8B49: return 4096;                                  // MAX_FRAGMENT_UNIFORM_COMPONENTS
            case 0x8A31: return 200704;                                // MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS
            case 0x8A33: return 200704;                                // MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS
            case 0x8B4B: return 124;                                   // MAX_VARYING_COMPONENTS
            case 0x9122: return 124;                                   // MAX_VERTEX_OUTPUT_COMPONENTS
            case 0x9125: return 124;                                   // MAX_FRAGMENT_INPUT_COMPONENTS
            case 0x8824: return 8;                                     // MAX_DRAW_BUFFERS
            case 0x8CDF: return 8;                                     // MAX_COLOR_ATTACHMENTS
            case 0x8C8B: return 4;                                     // MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS
            case 0x8C8A: return 64;                                    // MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS
            case 0x8C80: return 4;                                     // MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS
            case 0x84FF: return 16;                                    // MAX_TEXTURE_MAX_ANISOTROPY_EXT
            case 0x8D6B: return 4294967294;                            // MAX_ELEMENT_INDEX
            case 0x9247: return 0;                                     // MAX_CLIENT_WAIT_TIMEOUT_WEBGL
            default: return undefined;
        }
    }

    function isBlockedWebGLExtension(name) {
        if (typeof name !== 'string') return false;
        const lower = name.toLowerCase();
        if (lower === 'webgl_debug_shaders' || /^(nv_|amd_|ati_)/.test(lower) || /_(nv|amd|ati)$/.test(lower)) {
            return true;
        }
        const allowed = {
            'angle_instanced_arrays': 1,
            'ext_blend_minmax': 1,
            'ext_clip_control': 1,
            'ext_color_buffer_float': 1,
            'ext_color_buffer_half_float': 1,
            'ext_depth_clamp': 1,
            'ext_float_blend': 1,
            'ext_frag_depth': 1,
            'ext_polygon_offset_clamp': 1,
            'ext_shader_texture_lod': 1,
            'ext_srgb': 1,
            'ext_texture_filter_anisotropic': 1,
            'ext_texture_norm16': 1,
            'khr_parallel_shader_compile': 1,
            'oes_draw_buffers_indexed': 1,
            'oes_element_index_uint': 1,
            'oes_fbo_render_mipmap': 1,
            'oes_standard_derivatives': 1,
            'oes_texture_float': 1,
            'oes_texture_float_linear': 1,
            'oes_texture_half_float': 1,
            'oes_texture_half_float_linear': 1,
            'oes_vertex_array_object': 1,
            'webgl_clip_cull_distance': 1,
            'webgl_color_buffer_float': 1,
            'webgl_compressed_texture_astc': 1,
            'webgl_compressed_texture_etc': 1,
            'webgl_compressed_texture_pvrtc': 1,
            'webgl_compressed_texture_s3tc': 1,
            'webgl_compressed_texture_s3tc_srgb': 1,
            'webgl_debug_renderer_info': 1,
            'webgl_depth_texture': 1,
            'webgl_draw_buffers': 1,
            'webgl_lose_context': 1,
            'webgl_multi_draw': 1
        };
        return !Object.prototype.hasOwnProperty.call(allowed, lower);
    }

    function hookWebGL(proto) {
        if (!proto) return;
        if (proto.getParameter) {
            const origGetParam = proto.getParameter;
            const hookedGetParam = function(pname) {
                const spoofed = spoofWebGLParameter(pname, TARGET_WEBGL_VENDOR, TARGET_WEBGL_RENDERER);
                if (spoofed !== undefined) {
                    if (pname === 0x9245 || pname === 0x9246) {
                        recordDefense('webgl', 1);
                    }
                    return spoofed;
                }
                return origGetParam.apply(this, arguments);
            };
            proto.getParameter = registerNative(hookedGetParam, 'getParameter', origGetParam);
        }
        if (proto.getShaderPrecisionFormat) {
            const origPrecision = proto.getShaderPrecisionFormat;
            proto.getShaderPrecisionFormat = registerNative(function(shaderType, precisionType) {
                const res = origPrecision.apply(this, arguments);
                if (!res) return res;
                const isFloat = (precisionType === 0x8DF0 || precisionType === 0x8DF1 || precisionType === 0x8DF2);
                const isHigh = (precisionType === 0x8DF2 || precisionType === 0x8DF5);
                const isMed = (precisionType === 0x8DF1 || precisionType === 0x8DF4);
                const rMin = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 31 : 15);
                const rMax = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 30 : 14);
                const prec = isFloat ? (isHigh ? 23 : (isMed ? 10 : 8)) : 0;
                const protoObj = Object.getPrototypeOf(res);
                const wrapped = protoObj ? Object.create(protoObj) : {};
                Object.defineProperties(wrapped, {
                    rangeMin: { value: rMin, enumerable: true, configurable: true },
                    rangeMax: { value: rMax, enumerable: true, configurable: true },
                    precision: { value: prec, enumerable: true, configurable: true }
                });
                return wrapped;
            }, 'getShaderPrecisionFormat', origPrecision);
        }
        if (proto.getSupportedExtensions) {
            const origGetExts = proto.getSupportedExtensions;
            proto.getSupportedExtensions = registerNative(function() {
                const exts = origGetExts.apply(this, arguments);
                return Array.isArray(exts) ? exts.filter(e => !isBlockedWebGLExtension(e)) : exts;
            }, 'getSupportedExtensions', origGetExts);
        }
        if (proto.getExtension) {
            const origGetExt = proto.getExtension;
            proto.getExtension = registerNative(function(name) {
                if (isBlockedWebGLExtension(name)) return null;
                return origGetExt.apply(this, arguments);
            }, 'getExtension', origGetExt);
        }
        if (!proto.readPixels) return;
        const RGBA = 0x1908;
        const origReadPixels = proto.readPixels;
        const hookedReadPixels = function(x, y, width, height, format, type, pixels) {
            origReadPixels.apply(this, arguments);
            try {
                const isByteBuffer = (pixels instanceof Uint8Array) || (pixels instanceof Uint8ClampedArray);
                const isCanvasTiny = (this.drawingBufferWidth <= 4 && this.drawingBufferHeight <= 4);
                if (isByteBuffer && pixels.length >= 4 && !isCanvasTiny) {
                    const seed = (getDomainSeed() ^ (x * 19) ^ (y * 43) ^ (width * 109) ^ (height * 307)) >>> 0;
                    if (format === RGBA) {
                        if (applyRgbaPixelNoise(pixels, seed)) {
                            recordDefense('webgl', 1);
                        }
                    } else {
                        const prng = createPrng(seed);
                        const count = Math.min(256, Math.max(1, Math.floor(pixels.length / 4)));
                        for (let k = 0; k < count; k++) {
                            const idx = Math.floor(prng() * pixels.length);
                            const delta = prng() < 0.5 ? 1 : -1;
                            pixels[idx] = Math.max(0, Math.min(255, pixels[idx] + delta));
                        }
                        recordDefense('webgl', 1);
                    }
                }
            } catch (_) {}
        };
        proto.readPixels = registerNative(hookedReadPixels, 'readPixels', origReadPixels);
    }

    if (typeof WebGLRenderingContext !== 'undefined') {
        hookWebGL(WebGLRenderingContext.prototype);
    }
    if (typeof WebGL2RenderingContext !== 'undefined') {
        hookWebGL(WebGL2RenderingContext.prototype);
    }

    // --- 8. AudioContext Fingerprinting Protection (Non-Destructive) ---
    // Track OfflineAudioContext/decodeAudioData read-back buffers so getChannelData returns
    // a cached perturbed Float32Array clone while internal PCM playback buffers remain untouched.
    function markReadOnlyBuffer(buf) {
        try {
            if (buf && typeof buf === 'object') {
                readOnlyAudioBuffers.add(buf);
            }
        } catch (_) {}
    }

    function getDomainAudioScale() {
        const seed = (getDomainSeed() ^ 0xA1D105C1) >>> 0;
        const unit = ((seed & 0xFFFF) / 32767.5) - 1.0;
        const signed = unit >= 0 ? (0.25 + unit * 0.75) : (-0.25 + unit * 0.75);
        return 1 + signed * 1e-4;
    }

    if (typeof OfflineAudioCompletionEvent !== 'undefined' && OfflineAudioCompletionEvent.prototype) {
        const renderedDesc = Object.getOwnPropertyDescriptor(OfflineAudioCompletionEvent.prototype, 'renderedBuffer');
        if (renderedDesc && renderedDesc.get) {
            const origGetRendered = renderedDesc.get;
            Object.defineProperty(OfflineAudioCompletionEvent.prototype, 'renderedBuffer', {
                get: registerNative(function() {
                    const buf = origGetRendered.call(this);
                    if (buf) markReadOnlyBuffer(buf);
                    return buf;
                }, 'get renderedBuffer', origGetRendered),
                enumerable: renderedDesc.enumerable,
                configurable: renderedDesc.configurable
            });
        }
    }

    const offlineProtos = [];
    if (typeof OfflineAudioContext !== 'undefined' && OfflineAudioContext.prototype) {
        offlineProtos.push(OfflineAudioContext.prototype);
    }
    if (typeof webkitOfflineAudioContext !== 'undefined' && webkitOfflineAudioContext.prototype &&
        offlineProtos.indexOf(webkitOfflineAudioContext.prototype) === -1) {
        offlineProtos.push(webkitOfflineAudioContext.prototype);
    }
    for (const offlineProto of offlineProtos) {
        if (!offlineProto.startRendering) continue;
        const origStartRendering = offlineProto.startRendering;
        const hookedStartRendering = function() {
            const ret = origStartRendering.apply(this, arguments);
            if (ret && typeof ret.then === 'function') {
                return ret.then(function(renderedBuffer) {
                    markReadOnlyBuffer(renderedBuffer);
                    return renderedBuffer;
                });
            }
            return ret;
        };
        offlineProto.startRendering = registerNative(hookedStartRendering, 'startRendering', origStartRendering);

        const oncompleteDesc = Object.getOwnPropertyDescriptor(offlineProto, 'oncomplete');
        if (oncompleteDesc && oncompleteDesc.set) {
            const origSetOnComplete = oncompleteDesc.set;
            const hookedSetOnComplete = function(handler) {
                if (typeof handler === 'function') {
                    const wrapped = function(ev) {
                        if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                        return handler.apply(this, arguments);
                    };
                    return origSetOnComplete.call(this, wrapped);
                }
                return origSetOnComplete.call(this, handler);
            };
            Object.defineProperty(offlineProto, 'oncomplete', {
                get: oncompleteDesc.get,
                set: registerNative(hookedSetOnComplete, 'set oncomplete'),
                enumerable: oncompleteDesc.enumerable,
                configurable: oncompleteDesc.configurable
            });
        }

        if (offlineProto.addEventListener) {
            const origOfflineAddListener = offlineProto.addEventListener;
            const wrappedCompleteListeners = new WeakMap();
            const hookedOfflineAddListener = function(type, listener, options) {
                if (type === 'complete' && typeof listener === 'function') {
                    let wrapped = wrappedCompleteListeners.get(listener);
                    if (!wrapped) {
                        wrapped = function(ev) {
                            if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                            return listener.apply(this, arguments);
                        };
                        wrappedCompleteListeners.set(listener, wrapped);
                    }
                    return origOfflineAddListener.call(this, type, wrapped, options);
                }
                return origOfflineAddListener.apply(this, arguments);
            };
            offlineProto.addEventListener = registerNative(hookedOfflineAddListener, 'addEventListener', origOfflineAddListener);
        }
    }

    const audioCtxProto = typeof BaseAudioContext !== 'undefined'
        ? BaseAudioContext.prototype
        : (typeof AudioContext !== 'undefined' ? AudioContext.prototype : null);
    if (audioCtxProto && audioCtxProto.decodeAudioData) {
        const origDecodeAudioData = audioCtxProto.decodeAudioData;
        const hookedDecodeAudioData = function(audioData, successCallback, errorCallback) {
            const wrappedSuccess = typeof successCallback === 'function'
                ? function(decoded) {
                    markReadOnlyBuffer(decoded);
                    return successCallback.apply(this, arguments);
                }
                : undefined;
            const args = wrappedSuccess
                ? [audioData, wrappedSuccess, errorCallback]
                : arguments;
            const ret = origDecodeAudioData.apply(this, args);
            if (ret && typeof ret.then === 'function') {
                return ret.then(function(decoded) {
                    markReadOnlyBuffer(decoded);
                    return decoded;
                });
            }
            return ret;
        };
        audioCtxProto.decodeAudioData = registerNative(hookedDecodeAudioData, 'decodeAudioData', origDecodeAudioData);
    }

    if (typeof AudioBuffer !== 'undefined') {
        const origGetChannelData = AudioBuffer.prototype.getChannelData;
        const hookedGetChannelData = function(channel) {
            const buffer = origGetChannelData.apply(this, arguments);
            try {
                if (buffer && readOnlyAudioBuffers.has(this)) {
                    let perBufferMap = clonedChannelCache.get(this);
                    if (!perBufferMap) {
                        perBufferMap = new Map();
                        clonedChannelCache.set(this, perBufferMap);
                    }
                    if (perBufferMap.has(channel)) {
                        return perBufferMap.get(channel);
                    }
                    const clone = new Float32Array(buffer);
                    const len = clone.length;
                    const seed = (getDomainSeed() ^ 0xA5A5A5A5 ^ ((channel | 0) * 997)) >>> 0;
                    const prng = createPrng(seed);
                    const audioScale = getDomainAudioScale();
                    for (let i = 0; i < len; i++) {
                        clone[i] = clone[i] * audioScale + (prng() - 0.5) * 1e-5;
                    }
                    perBufferMap.set(channel, clone);
                    recordDefense('audio', 1);
                    return clone;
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
                    if (destination && !farbledDestinations.has(destination)) {
                        farbledDestinations.add(destination);
                        recordDefense('audio', 1);
                        const len = destination.length;
                        const seed = (getDomainSeed() ^ 0xA5A5A5A5 ^ ((channelNumber | 0) * 997) ^ ((startInChannel | 0) * 31)) >>> 0;
                        const prng = createPrng(seed);
                        const audioScale = getDomainAudioScale();
                        for (let i = 0; i < len; i++) {
                            destination[i] = destination[i] * audioScale + (prng() - 0.5) * 1e-5;
                        }
                    }
                } catch (_) {}
            };
            AudioBuffer.prototype.copyFromChannel = registerNative(hookedCopyFromChannel, 'copyFromChannel');
        }
    }

    if (typeof AudioProcessingEvent !== 'undefined' && AudioProcessingEvent.prototype) {
        const origInputBufDesc = Object.getOwnPropertyDescriptor(AudioProcessingEvent.prototype, 'inputBuffer');
        if (origInputBufDesc && origInputBufDesc.get) {
            const origGetInputBuf = origInputBufDesc.get;
            Object.defineProperty(AudioProcessingEvent.prototype, 'inputBuffer', {
                get: registerNative(function() {
                    const buf = origGetInputBuf.call(this);
                    if (buf) markReadOnlyBuffer(buf);
                    return buf;
                }, 'get inputBuffer', origGetInputBuf),
                enumerable: origInputBufDesc.enumerable,
                configurable: origInputBufDesc.configurable
            });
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
                        array[i] += (prng() - 0.5) * 1e-3;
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
                            array[i] += (prng() - 0.5) * 1e-5;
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
    // Balanced uses 2ms steps to preserve React/Comet frame slicing; Strict enforces 20ms steps.
    const TIMER_RESOLUTION_MS = STRICT_FP_MODE ? 20 : 2;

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
    // Prevents fingerprinting via hardware microphones, webcams, and persistent device IDs
    // before permission is granted, while preserving real MediaDeviceInfo prototype and post-permission devices.
    if (typeof MediaDevices !== 'undefined' && MediaDevices.prototype.enumerateDevices) {
        const origEnumerateDevices = MediaDevices.prototype.enumerateDevices;
        const makeSyntheticMediaDevice = function(kind) {
            const proto = (typeof MediaDeviceInfo !== 'undefined' && MediaDeviceInfo.prototype)
                ? MediaDeviceInfo.prototype
                : Object.prototype;
            const obj = Object.create(proto);
            Object.defineProperties(obj, {
                deviceId: { value: "default", enumerable: true, configurable: true },
                kind: { value: kind, enumerable: true, configurable: true },
                label: { value: "", enumerable: true, configurable: true },
                groupId: { value: "group-default", enumerable: true, configurable: true },
                toJSON: {
                    value: registerNative(function() {
                        return { deviceId: this.deviceId, kind: this.kind, label: this.label, groupId: this.groupId };
                    }, 'toJSON'),
                    enumerable: false,
                    configurable: true
                }
            });
            return obj;
        };
        const hookedEnumerateDevices = function() {
            const fallback = function() {
                return [
                    makeSyntheticMediaDevice("audioinput"),
                    makeSyntheticMediaDevice("videoinput"),
                    makeSyntheticMediaDevice("audiooutput")
                ];
            };
            try {
                const p = origEnumerateDevices.apply(this, arguments);
                if (p && typeof p.then === 'function') {
                    return p.then(function(devices) {
                        if (Array.isArray(devices) && devices.some(function(d) { return d && typeof d.label === 'string' && d.label.length > 0; })) {
                            return devices;
                        }
                        return fallback();
                    }, function() {
                        return fallback();
                    });
                }
            } catch (_) {}
            return Promise.resolve(fallback());
        };
        MediaDevices.prototype.enumerateDevices = registerNative(hookedEnumerateDevices, 'enumerateDevices', origEnumerateDevices);
    }

    // --- 12. WebRTC Local IP & Host ICE Candidate Masking ---
    // Strips private LAN IPv4/IPv6 and .local mDNS addresses across SDP methods, descriptions, and ICE events.
    if (typeof RTCPeerConnection !== 'undefined') {
        const PRIV_V4_RE = /(192\.168\.\d+\.\d+|10\.\d+\.\d+\.\d+|172\.(?:1[6-9]|2\d|3[0-1])\.\d+\.\d+|127\.\d+\.\d+\.\d+|169\.254\.\d+\.\d+|100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.\d+\.\d+)/g;
        const PRIV_V6_RE = /(?:^|[\s:])(?:fe[89ab][0-9a-f]:|f[cd][0-9a-f]{2}:)[0-9a-f:]+|(?:^|[\s:])::1(?=$|[\s:])/i;
        const MDNS_RE = /[a-z0-9-]+\.local\b/i;

        function isSensitiveIceText(str) {
            if (!str || typeof str !== 'string') return false;
            PRIV_V4_RE.lastIndex = 0;
            if (PRIV_V4_RE.test(str)) {
                PRIV_V4_RE.lastIndex = 0;
                return true;
            }
            return PRIV_V6_RE.test(str) || MDNS_RE.test(str);
        }

        function shouldDropIceEvent(event) {
            const c = event && event.candidate;
            if (!c) return false;
            if (isSensitiveIceText(c.candidate) || isSensitiveIceText(c.address)) {
                recordDefense('webrtc', 1);
                return true;
            }
            return false;
        }

        function sanitizeSdp(sdp) {
            if (!sdp || typeof sdp !== 'string') return sdp;
            const sep = sdp.includes('\r\n') ? '\r\n' : '\n';
            const lines = sdp.split(sep);
            const kept = [];
            let changed = false;

            for (let i = 0; i < lines.length; i++) {
                const line = lines[i];
                if (/^a=candidate:/i.test(line) && isSensitiveIceText(line)) {
                    changed = true;
                    continue;
                }
                let updated = line.replace(
                    /(^|[\s:])(IP4\s+)(192\.168\.\d+\.\d+|10\.\d+\.\d+\.\d+|172\.(?:1[6-9]|2\d|3[0-1])\.\d+\.\d+|127\.\d+\.\d+\.\d+|169\.254\.\d+\.\d+|100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7])\.\d+\.\d+)/g,
                    '$1$20.0.0.0'
                );
                updated = updated.replace(/(^|[\s:])(IP6\s+)(?:fe[89ab][0-9a-f]:|f[cd][0-9a-f]{2}:)[0-9a-f:]+/ig, '$1$2::');
                updated = updated.replace(/(^|[\s:])(IP6\s+)::1(?=$|[\s:])/ig, '$1$2::');
                updated = updated.replace(/[a-z0-9-]+\.local\b/ig, '0.0.0.0');
                if (updated !== line) changed = true;
                kept.push(updated);
            }

            if (changed) {
                recordDefense('webrtc', 1);
                return kept.join(sep);
            }
            return sdp;
        }

        function sanitizeSessionDesc(desc) {
            if (!desc || !desc.sdp) return desc;
            const cleanSdp = sanitizeSdp(desc.sdp);
            if (cleanSdp === desc.sdp) return desc;
            try {
                if (typeof RTCSessionDescription !== 'undefined') {
                    return new RTCSessionDescription({ type: desc.type, sdp: cleanSdp });
                }
            } catch (_) {}
            return {
                type: desc.type,
                sdp: cleanSdp,
                toJSON: function() { return { type: this.type, sdp: this.sdp }; }
            };
        }

        function wrapSdpMethod(proto, methodName) {
            const origMethod = proto[methodName];
            if (!origMethod) return;
            const hookedMethod = function(firstArg) {
                if (typeof firstArg === 'function') {
                    const args = Array.prototype.slice.call(arguments);
                    const origSuccess = args[0];
                    args[0] = function(desc) {
                        return origSuccess.call(this, sanitizeSessionDesc(desc));
                    };
                    return origMethod.apply(this, args);
                }
                const ret = origMethod.apply(this, arguments);
                if (ret && typeof ret.then === 'function') {
                    return ret.then(sanitizeSessionDesc);
                }
                return ret;
            };
            proto[methodName] = registerNative(hookedMethod, methodName, origMethod);
        }

        wrapSdpMethod(RTCPeerConnection.prototype, 'createOffer');
        wrapSdpMethod(RTCPeerConnection.prototype, 'createAnswer');

        const sdpProps = ['localDescription', 'currentLocalDescription', 'pendingLocalDescription'];
        for (let i = 0; i < sdpProps.length; i++) {
            const propName = sdpProps[i];
            const desc = Object.getOwnPropertyDescriptor(RTCPeerConnection.prototype, propName);
            if (desc && desc.get) {
                const origGet = desc.get;
                Object.defineProperty(RTCPeerConnection.prototype, propName, {
                    get: registerNative(function() {
                        return sanitizeSessionDesc(origGet.call(this));
                    }, 'get ' + propName),
                    enumerable: desc.enumerable,
                    configurable: desc.configurable
                });
            }
        }

        const iceCandidateDesc = Object.getOwnPropertyDescriptor(RTCPeerConnection.prototype, 'onicecandidate');
        if (iceCandidateDesc && iceCandidateDesc.set) {
            const origSetIceCandidate = iceCandidateDesc.set;
            const hookedSetIceCandidate = function(handler) {
                if (typeof handler === 'function') {
                    const wrappedHandler = function(event) {
                        if (shouldDropIceEvent(event)) return;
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

        const origPcAddEventListener = RTCPeerConnection.prototype.addEventListener;
        const origPcRemoveEventListener = RTCPeerConnection.prototype.removeEventListener;
        const iceListenerWrappers = new WeakMap();

        if (origPcAddEventListener) {
            const hookedAddEventListener = function(type, listener, options) {
                if (type === 'icecandidate' && listener && (typeof listener === 'function' || typeof listener.handleEvent === 'function')) {
                    let wrapped = iceListenerWrappers.get(listener);
                    if (!wrapped) {
                        wrapped = typeof listener === 'function'
                            ? function(event) {
                                if (shouldDropIceEvent(event)) return;
                                return listener.apply(this, arguments);
                            }
                            : {
                                handleEvent: function(event) {
                                    if (shouldDropIceEvent(event)) return;
                                    return listener.handleEvent(event);
                                }
                            };
                        iceListenerWrappers.set(listener, wrapped);
                    }
                    return origPcAddEventListener.call(this, type, wrapped, options);
                }
                return origPcAddEventListener.apply(this, arguments);
            };
            RTCPeerConnection.prototype.addEventListener = registerNative(hookedAddEventListener, 'addEventListener', origPcAddEventListener);
        }

        if (origPcRemoveEventListener) {
            const hookedRemoveEventListener = function(type, listener, options) {
                if (type === 'icecandidate' && listener) {
                    const wrapped = iceListenerWrappers.get(listener);
                    if (wrapped) {
                        return origPcRemoveEventListener.call(this, type, wrapped, options);
                    }
                }
                return origPcRemoveEventListener.apply(this, arguments);
            };
            RTCPeerConnection.prototype.removeEventListener = registerNative(hookedRemoveEventListener, 'removeEventListener', origPcRemoveEventListener);
        }

        if (RTCPeerConnection.prototype.getStats) {
            const origGetStats = RTCPeerConnection.prototype.getStats;
            const hookedGetStats = function() {
                const ret = origGetStats.apply(this, arguments);
                if (ret && typeof ret.then === 'function') {
                    return ret.then(function(report) {
                        if (!report || typeof report.forEach !== 'function') return report;
                        let redacted = false;
                        const sanitized = new Map();
                        report.forEach(function(stat, id) {
                            if (stat && (stat.type === 'local-candidate' || stat.type === 'remote-candidate')) {
                                if (isSensitiveIceText(stat.ip) || isSensitiveIceText(stat.address) || isSensitiveIceText(stat.url)) {
                                    redacted = true;
                                    return;
                                }
                            }
                            sanitized.set(id, stat);
                        });
                        if (redacted) {
                            recordDefense('webrtc', 1);
                            return sanitized;
                        }
                        return report;
                    });
                }
                return ret;
            };
            RTCPeerConnection.prototype.getStats = registerNative(hookedGetStats, 'getStats', origGetStats);
        }
    }

    // --- 12b. Gamepad & SpeechSynthesis Enumeration Neutralization ---
    try {
        if (typeof Navigator !== 'undefined' && Navigator.prototype.getGamepads) {
            Navigator.prototype.getGamepads = registerNative(function() {
                return [null, null, null, null];
            }, 'getGamepads', Navigator.prototype.getGamepads);
        }
        if (typeof navigator !== 'undefined' && Object.prototype.hasOwnProperty.call(navigator, 'getGamepads')) {
            navigator.getGamepads = registerNative(function() {
                return [null, null, null, null];
            }, 'getGamepads', navigator.getGamepads);
        }
    } catch (_) {}

    try {
        if (typeof speechSynthesis !== 'undefined' && speechSynthesis && typeof speechSynthesis.getVoices === 'function') {
            speechSynthesis.getVoices = registerNative(function() {
                return [];
            }, 'getVoices', speechSynthesis.getVoices);
        }
    } catch (_) {}

    // --- 13. Client Hints (Sec-CH-UA) Suppression ---
    // Ensure Client Hints cannot leak Chromium internals under standard Linux WebKit persona
    try {
        delete Navigator.prototype.userAgentData;
        delete navigator.userAgentData;
    } catch (_) {}

    // --- 14. Network Header Alignment Safeguard (Client-side XHR / Fetch) ---
    // Normal HTTP header normalization runs in the WebKit WebProcess Extension; here we retain
    // client-side telemetry detection on fetch/XHR.
    if (typeof window !== 'undefined' && window.fetch) {
        const origFetch = window.fetch;
        window.fetch = registerNative(function(input) {
            const url = typeof input === 'string' ? input : (input && input.url ? input.url : '');
            if (url && (url.includes('gen_204') || url.includes('client_204'))) {
                checkAndReportTracker(url, 'Telemetry Intercept');
            }
            return origFetch.apply(this, arguments).catch(err => {
                checkAndReportTracker(url, 'Blocked Network Fetch');
                throw err;
            });
        }, 'fetch', origFetch);
    }

    // --- 15. Real-Time Tracker Detection & Reporting ---
    const KNOWN_TRACKER_DOMAINS = [
        'google-analytics.com', 'googletagmanager.com', 'doubleclick.net',
        'googleadservices.com', 'googlesyndication.com', 'googletagservices.com',
        '2mdn.net', 'admob.com', 'ogads-pa.clients6.google.com',
        'facebook.net', 'connect.facebook.net', 'pixel.facebook.com',
        'mc.yandex.ru', 'mc.yandex.com', 'an.yandex.ru', 'awaps.yandex.net',
        'hotjar.com', 'hotjar.io', 'fullstory.com', 'logrocket.io', 'logrocket.com',
        'mouseflow.com', 'crazyegg.com', 'smartlook.com', 'clarity.ms',
        'criteo.com', 'criteo.net', 'scorecardresearch.com', 'comscore.com',
        'adnxs.com', 'appnexus.com', 'rubiconproject.com', 'pubmatic.com',
        'openx.net', 'casalemedia.com', 'smartadserver.com', 'adform.net',
        'teads.tv', '3lift.com', 'sharethrough.com', 'taboola.com', 'outbrain.com',
        'amazon-adsystem.com', 'adroll.com', 'quantserve.com',
        'segment.io', 'segment.com', 'mixpanel.com', 'amplitude.com', 'posthog.com',
        'heapanalytics.com', 'braze.com', 'appsflyer.com', 'adjust.com', 'branch.io',
        'chartbeat.com', 'chartbeat.net', 'parsely.com', 'optimizely.com', 'abtasty.com',
        'bat.bing.com', 'analytics.twitter.com', 'ads-twitter.com',
        'top-fwz1.mail.ru', 'analytics.tiktok.com',
        'newrelic.com', 'nr-data.net', 'bugsnag.com', 'browser-intake-datadoghq.com', 'sentry.io'
    ];

    function matchesTrackerDomain(host, domain) {
        return host === domain || (host.length > domain.length && host.endsWith('.' + domain));
    }

    function checkAndReportTracker(rawUrl, source) {
        if (!rawUrl || typeof rawUrl !== 'string') return false;
        if (isCurrentDomainExcepted(ADBLOCK_DISABLED_DOMAINS)) return false;
        try {
            const base = (typeof window !== 'undefined' && window.location && window.location.href) || 'https://localhost/';
            const parsed = new URL(rawUrl, base);
            const host = (parsed.hostname || '').toLowerCase();
            const path = (parsed.pathname || '').toLowerCase();
            if ((/(^|\.)google\.[a-z.]+$/i.test(host) || rawUrl.charCodeAt(0) === 47) &&
                (path.includes('/gen_204') || path.includes('/client_204'))) {
                sendInternalIpc('trackerBlocked', { url: rawUrl, rule: source || 'Telemetry Intercept' });
                return true;
            }
            if (/^play\.google\./i.test(host) && path.includes('/log')) {
                sendInternalIpc('trackerBlocked', { url: rawUrl, rule: source || 'Telemetry Intercept' });
                return true;
            }
            for (let i = 0; i < KNOWN_TRACKER_DOMAINS.length; i++) {
                if (matchesTrackerDomain(host, KNOWN_TRACKER_DOMAINS[i])) {
                    sendInternalIpc('trackerBlocked', {
                        url: rawUrl,
                        rule: source || 'Content Filter'
                    });
                    return true;
                }
            }
        } catch (_) {}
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

        const workerBaseHref = (typeof window !== 'undefined' && window.location && window.location.href)
            ? window.location.href
            : 'https://localhost/';

        const workerPrelude = `(function __takeWorkerInit(BASE_HREF, DEPTH) {
            try {
                const TARGET_UA = ${JSON.stringify(TARGET_UA)};
                const TARGET_APP = ${JSON.stringify(TARGET_APP_VERSION)};
                const NAV_LANG = ${JSON.stringify(window.__TAKE_LANG__ || '/*__TAKE_NAV_LANG__*/' || 'en-US')};
                const NAV_LANGS = Object.freeze(${JSON.stringify(window.__TAKE_LANGS__ || /*__TAKE_NAV_LANGS__*/)});
                const SALT = ${JSON.stringify(SESSION_SALT)};
                const HW_CONCURRENCY = ${Number(TARGET_HW_CONCURRENCY)};
                const TIMER_MS = ${TIMER_RESOLUTION_MS};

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
                    defStealth(WorkerNavigator.prototype, 'platform', 'Linux x86_64');
                    defStealth(WorkerNavigator.prototype, 'vendor', 'Apple Computer, Inc.');
                    defStealth(WorkerNavigator.prototype, 'globalPrivacyControl', true);
                    try { delete WorkerNavigator.prototype.deviceMemory; } catch (_) {}
                    defStealth(WorkerNavigator.prototype, 'hardwareConcurrency', HW_CONCURRENCY);
                    defStealth(WorkerNavigator.prototype, 'maxTouchPoints', 0);
                    defStealth(WorkerNavigator.prototype, 'language', NAV_LANG);
                    defStealth(WorkerNavigator.prototype, 'languages', NAV_LANGS);
                }

                ${nyOffsetMinutes.toString()}
                ${tzOffsetMinutes.toString()}
                ${nyWall.toString()}
                ${installDateAndIntlSpoof.toString()}
                installDateAndIntlSpoof(typeof self !== 'undefined' ? self : globalThis, ${JSON.stringify(SPOOFED_TIMEZONE)}, ${JSON.stringify(SAFE_DEFAULT_LOCALE)}, null);

                if (typeof performance !== 'undefined' && performance.now) {
                    const origNow = performance.now.bind(performance);
                    performance.now = function() {
                        return Math.floor(origNow() / TIMER_MS) * TIMER_MS;
                    };
                }

                ${createPrng.toString()}
                ${applyRgbaPixelNoise.toString()}
                ${spoofWebGLParameter.toString()}
                ${isBlockedWebGLExtension.toString()}

                const hookWorkerWebGL = function(proto) {
                    if (!proto) return;
                    const workerVendor = 'Apple Inc.';
                    const workerRenderer = 'Apple GPU';
                    if (proto.getParameter) {
                        const origGetParam = proto.getParameter;
                        proto.getParameter = function(pname) {
                            const spoofed = spoofWebGLParameter(pname, workerVendor, workerRenderer);
                            if (spoofed !== undefined) return spoofed;
                            return origGetParam.apply(this, arguments);
                        };
                    }
                    if (proto.getSupportedExtensions) {
                        const origExts = proto.getSupportedExtensions;
                        proto.getSupportedExtensions = function() {
                            const exts = origExts.apply(this, arguments);
                            return Array.isArray(exts) ? exts.filter(function(e) { return !isBlockedWebGLExtension(e); }) : exts;
                        };
                    }
                    if (proto.getExtension) {
                        const origExt = proto.getExtension;
                        proto.getExtension = function(name) {
                            if (isBlockedWebGLExtension(name)) return null;
                            return origExt.apply(this, arguments);
                        };
                    }
                    if (proto.getShaderPrecisionFormat) {
                        const origPrec = proto.getShaderPrecisionFormat;
                        proto.getShaderPrecisionFormat = function(shaderType, precisionType) {
                            const res = origPrec.apply(this, arguments);
                            if (!res) return res;
                            const isFloat = (precisionType === 0x8DF0 || precisionType === 0x8DF1 || precisionType === 0x8DF2);
                            const isHigh = (precisionType === 0x8DF2 || precisionType === 0x8DF5);
                            const isMed = (precisionType === 0x8DF1 || precisionType === 0x8DF4);
                            const rMin = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 31 : 15);
                            const rMax = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 30 : 14);
                            const prec = isFloat ? (isHigh ? 23 : (isMed ? 10 : 8)) : 0;
                            const protoObj = Object.getPrototypeOf(res);
                            const wrapped = protoObj ? Object.create(protoObj) : {};
                            Object.defineProperties(wrapped, {
                                rangeMin: { value: rMin, enumerable: true, configurable: true },
                                rangeMax: { value: rMax, enumerable: true, configurable: true },
                                precision: { value: prec, enumerable: true, configurable: true }
                            });
                            return wrapped;
                        };
                    }
                };
                if (typeof WebGLRenderingContext !== 'undefined') hookWorkerWebGL(WebGLRenderingContext.prototype);
                if (typeof WebGL2RenderingContext !== 'undefined') hookWorkerWebGL(WebGL2RenderingContext.prototype);

                if (typeof OffscreenCanvasRenderingContext2D !== 'undefined') {
                    const origGetImg = OffscreenCanvasRenderingContext2D.prototype.getImageData;
                    OffscreenCanvasRenderingContext2D.prototype.getImageData = function(sx, sy, sw, sh) {
                        const res = origGetImg.apply(this, arguments);
                        try {
                            const d = res && res.data;
                            if (d && d.length >= 128 && (sw > 4 || sh > 4)) {
                                let h = 2166136261;
                                const s = SALT + ':' + (sx * 17) + ':' + (sy * 37) + ':' + (sw * 131);
                                for (let i = 0; i < s.length; i++) {
                                    h ^= s.charCodeAt(i);
                                    h = Math.imul(h, 16777619);
                                }
                                applyRgbaPixelNoise(d, h >>> 0);
                            }
                        } catch (_) {}
                        return res;
                    };
                }

                // Recursive protection for nested workers (resolving relative URLs against BASE_HREF + data: URLs)
                if (typeof self !== 'undefined' && typeof self.Worker === 'function' && DEPTH < 4) {
                    const OrigNestedWorker = self.Worker;
                    const childInternalBlobs = new Set();
                    const decodeChildData = function(u) {
                        const m = /^data:([^,]*),(.*)$/is.exec(u);
                        if (!m) return null;
                        const meta = (m[1] || '').toLowerCase();
                        const mime = meta.split(';')[0].trim();
                        if (mime && mime !== 'application/javascript' && mime !== 'text/javascript' && mime !== 'application/ecmascript' && mime !== 'text/plain') {
                            return null;
                        }
                        try {
                            if (/(?:^|;)base64(?:$|;)/.test(meta)) {
                                const bin = atob(m[2].replace(/\\s+/g, ''));
                                const bytes = new Uint8Array(bin.length);
                                for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
                                return typeof TextDecoder !== 'undefined' ? new TextDecoder().decode(bytes) : bin;
                            }
                            return decodeURIComponent(m[2]);
                        } catch (_) {
                            return null;
                        }
                    };
                    const NestedWrapper = function(scriptURL, options) {
                        if (!(this instanceof NestedWrapper)) {
                            return new NestedWrapper(scriptURL, options);
                        }
                        const target = new.target || NestedWrapper;
                        const uStr = typeof scriptURL === 'string'
                            ? scriptURL
                            : (scriptURL instanceof URL ? scriptURL.href : '');
                        if (!uStr || childInternalBlobs.has(uStr)) {
                            return Reflect.construct(OrigNestedWorker, [scriptURL, options], target);
                        }
                        const isData = /^data:/i.test(uStr);
                        const isBlob = /^blob:/i.test(uStr);
                        const isMod = Boolean(options && options.type === 'module');
                        let childAbs = null;
                        let childBase = BASE_HREF;
                        if (!isData) {
                            try {
                                childAbs = new URL(uStr, BASE_HREF).href;
                                const baseOrigin = new URL(BASE_HREF).origin;
                                const childOrigin = isBlob ? baseOrigin : new URL(childAbs).origin;
                                if (childOrigin !== baseOrigin) {
                                    return Reflect.construct(OrigNestedWorker, [scriptURL, options], target);
                                }
                                if (!isBlob) childBase = childAbs;
                            } catch (_) {
                                return Reflect.construct(OrigNestedWorker, [scriptURL, options], target);
                            }
                        }
                        const childPrelude = '(' + __takeWorkerInit.toString() + ')(' + JSON.stringify(childBase) + ', ' + (DEPTH + 1) + ');\\n';
                        let createdBlob = null;
                        let innerModBlob = null;
                        try {
                            let childBootstrap = null;
                            if (isData) {
                                const rawCode = decodeChildData(uStr);
                                if (rawCode === null) {
                                    return Reflect.construct(OrigNestedWorker, [scriptURL, options], target);
                                }
                                if (isMod) {
                                    innerModBlob = URL.createObjectURL(new Blob([rawCode], { type: 'application/javascript' }));
                                    childBootstrap = childPrelude + '(function(){const _p=[];const _eh=function(e){_p.push(e);};self.addEventListener("message",_eh);import(' + JSON.stringify(innerModBlob) + ').then(function(){self.removeEventListener("message",_eh);if(typeof self.onmessage==="function"){for(let i=0;i<_p.length;i++){try{self.onmessage(_p[i]);}catch(_){}}}});})();\\n';
                                } else {
                                    childBootstrap = childPrelude + '\\n' + rawCode + '\\n';
                                }
                            } else if (isMod) {
                                childBootstrap = childPrelude + '(function(){const _p=[];const _eh=function(e){_p.push(e);};self.addEventListener("message",_eh);import(' + JSON.stringify(childAbs) + ').then(function(){self.removeEventListener("message",_eh);if(typeof self.onmessage==="function"){for(let i=0;i<_p.length;i++){try{self.onmessage(_p[i]);}catch(_){}}}});})();\\n';
                            } else {
                                childBootstrap = childPrelude + 'importScripts(' + JSON.stringify(childAbs) + ');\\n';
                            }
                            createdBlob = URL.createObjectURL(new Blob([childBootstrap], { type: 'application/javascript' }));
                            childInternalBlobs.add(createdBlob);
                            const inst = Reflect.construct(OrigNestedWorker, [createdBlob, options], target);
                            setTimeout(function() {
                                childInternalBlobs.delete(createdBlob);
                                try { URL.revokeObjectURL(createdBlob); } catch (_) {}
                                if (innerModBlob) { try { URL.revokeObjectURL(innerModBlob); } catch (_) {} }
                            }, 5000);
                            return inst;
                        } catch (_) {
                            if (createdBlob) {
                                childInternalBlobs.delete(createdBlob);
                                try { URL.revokeObjectURL(createdBlob); } catch (_) {}
                            }
                            if (innerModBlob) { try { URL.revokeObjectURL(innerModBlob); } catch (_) {} }
                            return Reflect.construct(OrigNestedWorker, [scriptURL, options], target);
                        }
                    };
                    try {
                        NestedWrapper.prototype = OrigNestedWorker.prototype;
                        Object.setPrototypeOf(NestedWrapper, OrigNestedWorker);
                        Object.defineProperty(NestedWrapper, 'name', { value: 'Worker', configurable: true });
                    } catch (_) {}
                    self.Worker = NestedWrapper;
                }
            } catch (_) {}
        })(typeof __takeBaseHref === 'string' ? __takeBaseHref : ${JSON.stringify(workerBaseHref)}, 0);\n`;

        let cspBlocksBlobWorkers = false;
        try {
            if (typeof document !== 'undefined' && document && document.addEventListener) {
                document.addEventListener('securitypolicyviolation', (ev) => {
                    try {
                        if (ev && (ev.effectiveDirective === 'worker-src' || ev.effectiveDirective === 'script-src')
                            && typeof ev.blockedURI === 'string' && ev.blockedURI.startsWith('blob')) {
                            cspBlocksBlobWorkers = true;
                        }
                    } catch (_) {}
                }, true);
            }
        } catch (_) {}

        const internalWorkerBlobUrls = new Set();
        const activeWorkerBlobTargets = new Set();
        const deferredWorkerRevokes = new Set();

        if (typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function') {
            const origRevokeObjectURL = URL.revokeObjectURL;
            URL.revokeObjectURL = registerNative(function(url) {
                if (typeof url === 'string' && activeWorkerBlobTargets.has(url)) {
                    deferredWorkerRevokes.add(url);
                    return;
                }
                return origRevokeObjectURL.apply(this, arguments);
            }, 'revokeObjectURL', origRevokeObjectURL);
        }

        function decodeDataWorkerUrl(urlStr) {
            if (typeof urlStr !== 'string') return null;
            const m = /^data:([^,]*),(.*)$/is.exec(urlStr);
            if (!m) return null;
            const meta = (m[1] || '').toLowerCase();
            const mime = meta.split(';')[0].trim();
            if (mime && mime !== 'application/javascript' && mime !== 'text/javascript' &&
                mime !== 'application/ecmascript' && mime !== 'text/plain') {
                return null;
            }
            const isBase64 = /(?:^|;)base64(?:$|;)/.test(meta);
            try {
                if (isBase64) {
                    const bin = atob(m[2].replace(/\s+/g, ''));
                    const bytes = new Uint8Array(bin.length);
                    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
                    return typeof TextDecoder !== 'undefined' ? new TextDecoder().decode(bytes) : bin;
                }
                return decodeURIComponent(m[2]);
            } catch (_) {
                return null;
            }
        }

        function wrapWorkerConstructor(OrigClass, className) {
            if (!OrigClass) return;
            const Wrapper = function(scriptURL, options) {
                if (!(this instanceof Wrapper)) {
                    return new Wrapper(scriptURL, options);
                }
                const target = new.target || Wrapper;
                const urlStr = typeof scriptURL === 'string'
                    ? scriptURL
                    : (scriptURL instanceof URL ? scriptURL.href : '');
                const isDataUrl = /^data:/i.test(urlStr);
                let resolvedAbs = null;
                try {
                    if (!isDataUrl && urlStr.length > 0 && typeof window.location === 'object' && window.location.href) {
                        resolvedAbs = new URL(urlStr, window.location.href);
                    }
                } catch (_) {}
                const isSameOrigin = Boolean(
                    resolvedAbs && typeof window.location === 'object' && resolvedAbs.origin === window.location.origin
                );
                const isModule = Boolean(options && options.type === 'module');
                const isInternalWrap = internalWorkerBlobUrls.has(urlStr);
                const canWrap = !cspBlocksBlobWorkers
                    && !isInternalWrap
                    && urlStr.length > 0
                    && (isSameOrigin || isDataUrl);

                if (!canWrap) {
                    return Reflect.construct(OrigClass, [scriptURL, options], target);
                }

                let workerUrl = scriptURL;
                let createdBlobUrl = null;
                let innerModuleBlobUrl = null;
                const isExternalBlob = urlStr.startsWith('blob:');
                try {
                    let bootstrap = null;
                    if (isDataUrl) {
                        const rawCode = decodeDataWorkerUrl(urlStr);
                        if (rawCode === null) {
                            return Reflect.construct(OrigClass, [scriptURL, options], target);
                        }
                        const prefix = 'var __takeBaseHref = ' + JSON.stringify(workerBaseHref) + ';\n' + workerPrelude;
                        if (isModule) {
                            innerModuleBlobUrl = URL.createObjectURL(new Blob([rawCode], { type: 'application/javascript' }));
                            bootstrap = prefix + '\n(function() {\n' +
                                '  const _pendingMsgs = [];\n' +
                                '  const _earlyHandler = function(e) { _pendingMsgs.push(e); };\n' +
                                '  self.addEventListener("message", _earlyHandler);\n' +
                                '  import(' + JSON.stringify(innerModuleBlobUrl) + ').then(function() {\n' +
                                '    self.removeEventListener("message", _earlyHandler);\n' +
                                '    if (typeof self.onmessage === "function") {\n' +
                                '      for (let i = 0; i < _pendingMsgs.length; i++) {\n' +
                                '        try { self.onmessage(_pendingMsgs[i]); } catch (_) {}\n' +
                                '      }\n' +
                                '    }\n' +
                                '  }).catch(function(err) { console.error("Worker module import error:", err); });\n' +
                                '})();\n';
                        } else {
                            bootstrap = prefix + '\n' + rawCode + '\n';
                        }
                    } else {
                        const absUrl = isExternalBlob ? urlStr : resolvedAbs.href;
                        if (isExternalBlob) {
                            activeWorkerBlobTargets.add(absUrl);
                        }
                        const baseHrefForWorker = isExternalBlob ? workerBaseHref : absUrl;
                        const prefix = 'var __takeBaseHref = ' + JSON.stringify(baseHrefForWorker) + ';\n' + workerPrelude;
                        bootstrap = isModule
                            ? (prefix + '\n(function() {\n' +
                                '  const _pendingMsgs = [];\n' +
                                '  const _earlyHandler = function(e) { _pendingMsgs.push(e); };\n' +
                                '  self.addEventListener("message", _earlyHandler);\n' +
                                '  import(' + JSON.stringify(absUrl) + ').then(function() {\n' +
                                '    self.removeEventListener("message", _earlyHandler);\n' +
                                '    if (typeof self.onmessage === "function") {\n' +
                                '      for (let i = 0; i < _pendingMsgs.length; i++) {\n' +
                                '        try { self.onmessage(_pendingMsgs[i]); } catch (_) {}\n' +
                                '      }\n' +
                                '    }\n' +
                                '  }).catch(function(err) { console.error("Worker module import error:", err); });\n' +
                                '})();\n')
                            : (prefix + 'importScripts(' + JSON.stringify(absUrl) + ');\n');
                    }
                    const blob = new Blob([bootstrap], { type: 'application/javascript' });
                    workerUrl = URL.createObjectURL(blob);
                    createdBlobUrl = workerUrl;
                    internalWorkerBlobUrls.add(createdBlobUrl);
                } catch (_) {
                    if (innerModuleBlobUrl) { try { URL.revokeObjectURL(innerModuleBlobUrl); } catch (_) {} }
                    return Reflect.construct(OrigClass, [scriptURL, options], target);
                }

                try {
                    const instance = Reflect.construct(OrigClass, [workerUrl, options], target);
                    if (createdBlobUrl) {
                        setTimeout(() => {
                            internalWorkerBlobUrls.delete(createdBlobUrl);
                            try { URL.revokeObjectURL(createdBlobUrl); } catch (_) {}
                            if (innerModuleBlobUrl) { try { URL.revokeObjectURL(innerModuleBlobUrl); } catch (_) {} }
                        }, 5000);
                    }
                    if (isExternalBlob) {
                        setTimeout(() => {
                            activeWorkerBlobTargets.delete(urlStr);
                            if (deferredWorkerRevokes.has(urlStr)) {
                                deferredWorkerRevokes.delete(urlStr);
                                try { URL.revokeObjectURL(urlStr); } catch (_) {}
                            }
                        }, 2000);
                    }
                    return instance;
                } catch (err) {
                    if (createdBlobUrl) {
                        internalWorkerBlobUrls.delete(createdBlobUrl);
                        try { URL.revokeObjectURL(createdBlobUrl); } catch (_) {}
                        if (innerModuleBlobUrl) { try { URL.revokeObjectURL(innerModuleBlobUrl); } catch (_) {} }
                    }
                    if (isExternalBlob) {
                        activeWorkerBlobTargets.delete(urlStr);
                        if (deferredWorkerRevokes.has(urlStr)) {
                            deferredWorkerRevokes.delete(urlStr);
                            try { URL.revokeObjectURL(urlStr); } catch (_) {}
                        }
                    }
                    cspBlocksBlobWorkers = true;
                    return Reflect.construct(OrigClass, [scriptURL, options], target);
                }
            };
            try {
                Wrapper.prototype = OrigClass.prototype;
                Object.setPrototypeOf(Wrapper, OrigClass);
                Object.defineProperty(Wrapper, 'name', { value: className, configurable: true });
                const origLen = typeof OrigClass.length === 'number' ? OrigClass.length : 1;
                Object.defineProperty(Wrapper, 'length', { value: origLen, configurable: true });
            } catch (_) {}
            overriddenFns.set(Wrapper, `function ${className}() { [native code] }`);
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

        if (STRICT_FP_MODE && typeof ServiceWorkerContainer !== 'undefined' &&
            ServiceWorkerContainer.prototype && ServiceWorkerContainer.prototype.register) {
            try {
                const origSwRegister = ServiceWorkerContainer.prototype.register;
                ServiceWorkerContainer.prototype.register = registerNative(function() {
                    return Promise.reject(
                        new DOMException('ServiceWorker registration is disabled in Strict privacy mode.', 'SecurityError')
                    );
                }, 'register', origSwRegister);
            } catch (_) {}
        }
    })();
})();
