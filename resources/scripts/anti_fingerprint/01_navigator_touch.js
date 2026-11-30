    // --- 1. User-Agent & Platform Spoofing (Coherent native Linux WebKitGTK Version/60.5 persona across Balanced & Strict) ---
    const TARGET_UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";
    const TARGET_APP_VERSION = "5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";
    const TARGET_PLATFORM = 'Linux x86_64';
    const TARGET_VENDOR = 'Apple Computer, Inc.';
    const HW_CORE_POOL = STRICT_FP_MODE ? [2, 4, 6, 8, 10, 12, 16, 24] : [4, 6, 8, 12, 16];
    const TARGET_HW_CONCURRENCY = HW_CORE_POOL[getDomainSeed() % HW_CORE_POOL.length];

    const TARGET_NAV_LANG = window.__TAKE_LANG__ || '/*__TAKE_NAV_LANG__*/' || 'en-US';
    const TARGET_NAV_LANGS = Object.freeze(window.__TAKE_LANGS__ || /*__TAKE_NAV_LANGS__*/);

    // Per-domain non-empty subset farbling for navigator.plugins in Strict mode (WebIDL-preserving)
    const farbledPluginArrays = new WeakMap();
    const realmPluginCaches = new WeakMap();
    const patchedPluginArrayProtos = new WeakSet();

    function patchPluginArrayProto(PluginArrayProto) {
        if (!PluginArrayProto || patchedPluginArrayProtos.has(PluginArrayProto)) return;
        patchedPluginArrayProtos.add(PluginArrayProto);

        const lenDesc = nativeGetOwnPropertyDescriptor(PluginArrayProto, 'length');
        if (lenDesc && typeof lenDesc.get === 'function') {
            const origLenGet = lenDesc.get;
            nativeDefineProperty(PluginArrayProto, 'length', {
                get: registerNative(function() {
                    const st = farbledPluginArrays.get(this);
                    return st ? st.entries.length : origLenGet.call(this);
                }, 'get length', origLenGet),
                enumerable: lenDesc.enumerable,
                configurable: lenDesc.configurable
            });
        }

        const itemDesc = nativeGetOwnPropertyDescriptor(PluginArrayProto, 'item');
        if (itemDesc && typeof itemDesc.value === 'function') {
            const origItem = itemDesc.value;
            nativeDefineProperty(PluginArrayProto, 'item', {
                value: registerNative(function(index) {
                    const st = farbledPluginArrays.get(this);
                    if (!st) return origItem.apply(this, arguments);
                    const idx = index >>> 0;
                    return idx < st.entries.length ? st.entries[idx] : null;
                }, 'item', origItem),
                writable: itemDesc.writable,
                enumerable: itemDesc.enumerable,
                configurable: itemDesc.configurable
            });
        }

        const namedDesc = nativeGetOwnPropertyDescriptor(PluginArrayProto, 'namedItem');
        if (namedDesc && typeof namedDesc.value === 'function') {
            const origNamed = namedDesc.value;
            nativeDefineProperty(PluginArrayProto, 'namedItem', {
                value: registerNative(function(name) {
                    const st = farbledPluginArrays.get(this);
                    if (!st) return origNamed.apply(this, arguments);
                    if (arguments.length === 0) return origNamed.apply(this, arguments);
                    const key = String(name);
                    return nativeHasOwn.call(st.byName, key) ? st.byName[key] : null;
                }, 'namedItem', origNamed),
                writable: namedDesc.writable,
                enumerable: namedDesc.enumerable,
                configurable: namedDesc.configurable
            });
        }

        const refreshDesc = nativeGetOwnPropertyDescriptor(PluginArrayProto, 'refresh');
        if (refreshDesc && typeof refreshDesc.value === 'function') {
            const origRefresh = refreshDesc.value;
            nativeDefineProperty(PluginArrayProto, 'refresh', {
                value: registerNative(function() {
                    if (farbledPluginArrays.has(this)) return;
                    return origRefresh.apply(this, arguments);
                }, 'refresh', origRefresh),
                writable: refreshDesc.writable,
                enumerable: refreshDesc.enumerable,
                configurable: refreshDesc.configurable
            });
        }
    }

    function buildSyntheticPdfPlugins(win) {
        const MimeCtor = win && win.MimeType;
        const PluginCtor = win && win.Plugin;
        const standardNames = [
            'PDF Viewer',
            'Chrome PDF Viewer',
            'Chromium PDF Viewer',
            'Microsoft Edge PDF Viewer',
            'WebKit built-in PDF'
        ];
        const entries = [];
        for (let k = 0; k < standardNames.length; k++) {
            const pName = standardNames[k];
            const synthMime = (MimeCtor && MimeCtor.prototype)
                ? nativeCreate(MimeCtor.prototype)
                : {};
            const synthPlugin = (PluginCtor && PluginCtor.prototype)
                ? nativeCreate(PluginCtor.prototype)
                : {};
            const synthMimeType = 'application/pdf';
            nativeDefineProperties(synthMime, {
                type: { value: synthMimeType, enumerable: false, configurable: true },
                suffixes: { value: 'pdf', enumerable: false, configurable: true },
                description: { value: 'Portable Document Format', enumerable: false, configurable: true },
                enabledPlugin: { value: synthPlugin, enumerable: false, configurable: true }
            });
            nativeDefineProperties(synthPlugin, {
                0: { value: synthMime, enumerable: true, configurable: true },
                length: { value: 1, enumerable: false, configurable: true },
                name: { value: pName, enumerable: false, configurable: true },
                filename: { value: 'internal-pdf-viewer', enumerable: false, configurable: true },
                description: { value: 'Portable Document Format', enumerable: false, configurable: true },
                item: {
                    value: registerNative(function(idx) { return (idx >>> 0) === 0 ? synthMime : null; }, 'item'),
                    enumerable: false,
                    configurable: true
                },
                namedItem: {
                    value: registerNative(function(name) { return String(name) === synthMimeType ? synthMime : null; }, 'namedItem'),
                    enumerable: false,
                    configurable: true
                }
            });
            nativeDefineProperty(synthPlugin, synthMimeType, {
                value: synthMime,
                enumerable: false,
                configurable: true
            });
            if (typeof Symbol !== 'undefined' && Symbol.iterator) {
                nativeDefineProperty(synthPlugin, Symbol.iterator, {
                    value: registerNative(function*() { yield synthMime; }, 'values'),
                    enumerable: false,
                    configurable: true
                });
            }
            entries.push(synthPlugin);
        }
        return entries;
    }

    function selectDomainPlugins(origList, win) {
        const hasNative = origList && typeof origList.length === 'number' && origList.length > 0;
        if (!STRICT_FP_MODE && hasNative) {
            return null;
        }
        const pool = [];
        if (hasNative) {
            for (let i = 0; i < origList.length; i++) {
                pool.push(origList[i]);
            }
        } else {
            const synth = buildSyntheticPdfPlugins(win);
            for (let i = 0; i < synth.length; i++) {
                pool.push(synth[i]);
            }
        }
        if (!STRICT_FP_MODE || pool.length <= 1) {
            return pool;
        }
        // Pick a deterministic non-empty subset (up to 16-bit mask) per first-party domain
        const limit = nativeMin(pool.length, 16);
        const seed = (getDomainSeed() ^ 0x504C5547) >>> 0;
        const mask = (seed % ((1 << limit) - 1)) + 1;
        const selected = [];
        for (let i = 0; i < pool.length; i++) {
            if ((mask & (1 << (i % limit))) !== 0) {
                selected.push(pool[i]);
            }
        }
        return selected.length > 0 ? selected : [pool[0]];
    }

    function buildPluginArrayObject(entries, PluginArrayProto) {
        const farbled = PluginArrayProto ? nativeCreate(PluginArrayProto) : {};
        const byName = nativeCreate(null);
        for (let i = 0; i < entries.length; i++) {
            const p = entries[i];
            nativeDefineProperty(farbled, i, { value: p, writable: false, enumerable: true, configurable: true });
            if (p && p.name && !nativeHasOwn.call(farbled, p.name) &&
                p.name !== 'length' && p.name !== 'item' && p.name !== 'namedItem' && p.name !== 'refresh') {
                nativeDefineProperty(farbled, p.name, { value: p, writable: false, enumerable: false, configurable: true });
                byName[p.name] = p;
            }
        }
        if (!PluginArrayProto) {
            nativeDefineProperties(farbled, {
                length: { value: entries.length, enumerable: false, configurable: true },
                item: {
                    value: registerNative(function(idx) {
                        const n = idx >>> 0;
                        return n < entries.length ? entries[n] : null;
                    }, 'item'),
                    enumerable: false,
                    configurable: true
                },
                namedItem: {
                    value: registerNative(function(name) {
                        const key = String(name);
                        return nativeHasOwn.call(byName, key) ? byName[key] : null;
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
                nativeDefineProperty(farbled, Symbol.iterator, {
                    value: registerNative(function*() {
                        for (let i = 0; i < entries.length; i++) {
                            yield entries[i];
                        }
                    }, 'values'),
                    enumerable: false,
                    configurable: true
                });
            }
        }
        farbledPluginArrays.set(farbled, { entries, byName });
        return farbled;
    }

    function installPluginsSpoof(win) {
        try {
            const NavCtor = win && win.Navigator;
            const navProto = NavCtor && NavCtor.prototype;
            const navInst = win && win.navigator;
            const cacheKey = navProto || navInst;
            if (!cacheKey || realmPluginCaches.has(cacheKey)) return;

            const origPluginsDesc = (navProto && nativeGetOwnPropertyDescriptor(navProto, 'plugins')) ||
                (navInst ? nativeGetOwnPropertyDescriptor(navInst, 'plugins') : null);
            if (!origPluginsDesc || typeof origPluginsDesc.get !== 'function') return;

            const PluginArrayProto = win && win.PluginArray && win.PluginArray.prototype;
            patchPluginArrayProto(PluginArrayProto);

            const pluginArrayCache = new Map();
            realmPluginCaches.set(cacheKey, pluginArrayCache);

            const origGetPlugins = origPluginsDesc.get;
            const pluginsGetter = registerNative(function() {
                if (navInst && this !== navInst && NavCtor && !(this instanceof NavCtor)) {
                    return origGetPlugins.call(this);
                }
                const hostname = getEffectiveHostname();
                if (pluginArrayCache.has(hostname)) {
                    return pluginArrayCache.get(hostname);
                }
                const origList = origGetPlugins.call(this);
                const selected = selectDomainPlugins(origList, win);
                const result = selected === null ? origList : buildPluginArrayObject(selected, PluginArrayProto);
                pluginArrayCache.set(hostname, result);
                return result;
            }, 'get plugins', origGetPlugins);

            if (navProto) {
                nativeDefineProperty(navProto, 'plugins', {
                    get: pluginsGetter,
                    enumerable: true,
                    configurable: true
                });
            }
            if (navInst && nativeHasOwn.call(navInst, 'plugins')) {
                nativeDefineProperty(navInst, 'plugins', {
                    get: pluginsGetter,
                    enumerable: true,
                    configurable: true
                });
            }
        } catch (_) {}
    }

    function applyNavigatorPatch(win) {
        const NavCtor = win && win.Navigator;
        const navProto = NavCtor && NavCtor.prototype;
        if (navProto) {
            definePropertyStealth(navProto, 'userAgent', TARGET_UA, NavCtor);
            definePropertyStealth(navProto, 'appVersion', TARGET_APP_VERSION, NavCtor);
            definePropertyStealth(navProto, 'platform', TARGET_PLATFORM, NavCtor);
            definePropertyStealth(navProto, 'vendor', TARGET_VENDOR, NavCtor);
            try { delete navProto.deviceMemory; } catch (_) {}
            definePropertyStealth(navProto, 'hardwareConcurrency', TARGET_HW_CONCURRENCY, NavCtor);
            definePropertyStealth(navProto, 'maxTouchPoints', 0, NavCtor);
            definePropertyStealth(navProto, 'globalPrivacyControl', true, NavCtor);
            definePropertyStealth(navProto, 'language', TARGET_NAV_LANG, NavCtor);
            definePropertyStealth(navProto, 'languages', TARGET_NAV_LANGS, NavCtor);
        }
        const navInst = win && win.navigator;
        if (navInst) {
            try { delete navInst.deviceMemory; } catch (_) {}
            if (nativeHasOwn.call(navInst, 'hardwareConcurrency')) {
                definePropertyStealth(navInst, 'hardwareConcurrency', TARGET_HW_CONCURRENCY);
            }
            if (nativeHasOwn.call(navInst, 'maxTouchPoints')) {
                definePropertyStealth(navInst, 'maxTouchPoints', 0);
            }
        }
        installPluginsSpoof(win);
    }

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
        definePropertyStealth(Navigator.prototype, 'language', TARGET_NAV_LANG);
        definePropertyStealth(Navigator.prototype, 'languages', TARGET_NAV_LANGS);
    }

    if (typeof navigator !== 'undefined') {
        try { delete navigator.deviceMemory; } catch (_) {}
        if (nativeHasOwn.call(navigator, 'hardwareConcurrency')) {
            definePropertyStealth(navigator, 'hardwareConcurrency', TARGET_HW_CONCURRENCY);
        }
        if (nativeHasOwn.call(navigator, 'maxTouchPoints')) {
            definePropertyStealth(navigator, 'maxTouchPoints', 0);
        }
    }

    if (typeof window !== 'undefined') {
        installPluginsSpoof(window);
    }

    realmPatchers.push(applyNavigatorPatch);

    // --- 2. Touch Support Normalization (Desktop browser has 0 touchpoints & no TouchEvent/ontouchstart) ---
    try {
        if (typeof navigator !== 'undefined' && Object.prototype.hasOwnProperty.call(navigator, 'maxTouchPoints')) {
            definePropertyStealth(navigator, 'maxTouchPoints', 0);
        }
    } catch (_) {}

    try {
        delete window.TouchEvent;
        if (typeof Window !== 'undefined' && Window.prototype) {
            delete Window.prototype.TouchEvent;
        }
    } catch (_) {}
    if ('TouchEvent' in window) {
        try {
            nativeDefineProperty(window, 'TouchEvent', {
                get: registerNative(function() { return undefined; }, 'get TouchEvent'),
                configurable: true,
                enumerable: false
            });
        } catch (_) {}
    }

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

    const docProto = typeof Document !== 'undefined' ? Document.prototype : null;
    if (docProto && typeof docProto.createEvent === 'function') {
        const origCreateEvent = docProto.createEvent;
        docProto.createEvent = registerNative(function(type) {
            if (typeof type === 'string' && (type.toLowerCase() === 'touchevent' || type.toLowerCase().includes('touch'))) {
                throw new DOMException('The operation is not supported.', 'NotSupportedError');
            }
            return origCreateEvent.apply(this, arguments);
        }, 'createEvent', origCreateEvent);
    } else if (typeof document !== 'undefined' && document.createEvent) {
        const origCreateEvent = document.createEvent;
        const hookedCreateEvent = function(type) {
            if (typeof type === 'string' && (type.toLowerCase() === 'touchevent' || type.toLowerCase().includes('touch'))) {
                throw new DOMException('The operation is not supported.', 'NotSupportedError');
            }
            return origCreateEvent.apply(this, arguments);
        };
        document.createEvent = registerNative(hookedCreateEvent, 'createEvent', origCreateEvent);
    }

