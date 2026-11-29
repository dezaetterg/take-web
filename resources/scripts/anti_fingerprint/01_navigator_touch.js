    // --- 1. User-Agent & Platform Spoofing (Coherent native Linux WebKitGTK Version/60.5 persona across Balanced & Strict) ---
    const TARGET_UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";
    const TARGET_APP_VERSION = "5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";
    const TARGET_PLATFORM = 'Linux x86_64';
    const TARGET_VENDOR = 'Apple Computer, Inc.';
    const HW_CORE_POOL = [4, 6, 8, 12, 16];
    const TARGET_HW_CONCURRENCY = HW_CORE_POOL[getDomainSeed() % HW_CORE_POOL.length];

    const TARGET_NAV_LANG = window.__TAKE_LANG__ || '/*__TAKE_NAV_LANG__*/' || 'en-US';
    const TARGET_NAV_LANGS = Object.freeze(window.__TAKE_LANGS__ || /*__TAKE_NAV_LANGS__*/);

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
            if (Object.prototype.hasOwnProperty.call(navInst, 'hardwareConcurrency')) {
                definePropertyStealth(navInst, 'hardwareConcurrency', TARGET_HW_CONCURRENCY);
            }
            if (Object.prototype.hasOwnProperty.call(navInst, 'maxTouchPoints')) {
                definePropertyStealth(navInst, 'maxTouchPoints', 0);
            }
        }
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
        if (Object.prototype.hasOwnProperty.call(navigator, 'hardwareConcurrency')) {
            definePropertyStealth(navigator, 'hardwareConcurrency', TARGET_HW_CONCURRENCY);
        }
        if (Object.prototype.hasOwnProperty.call(navigator, 'maxTouchPoints')) {
            definePropertyStealth(navigator, 'maxTouchPoints', 0);
        }
    }

    realmPatchers.push(applyNavigatorPatch);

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
                if (origList && typeof origList.length === 'number' && origList.length > 0) {
                    pluginArrayCache.set(hostname, origList);
                    return origList;
                }
                const entries = [];

                // Expose standard W3C PDF viewer plugins when native list is empty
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

