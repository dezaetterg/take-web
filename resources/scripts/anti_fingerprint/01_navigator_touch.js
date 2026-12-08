    // --- 1. User-Agent & Platform Spoofing (Coherent native Linux WebKitGTK Version/60.5 persona across Balanced & Strict) ---
    const TARGET_UA = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";
    const TARGET_APP_VERSION = "5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15";
    const TARGET_PLATFORM = 'Linux x86_64';
    const TARGET_VENDOR = 'Apple Computer, Inc.';
    const HW_CORE_POOL = STRICT_FP_MODE ? [2, 4, 6, 8, 10, 12, 16, 24] : [4, 6, 8, 12, 16];
    const TARGET_HW_CONCURRENCY = HW_CORE_POOL[getDomainSeed() % HW_CORE_POOL.length];

    const TARGET_NAV_LANG = window.__TAKE_LANG__ || '/*__TAKE_NAV_LANG__*/' || 'en-US';
    const TARGET_NAV_LANGS = Object.freeze(window.__TAKE_LANGS__ || /*__TAKE_NAV_LANGS__*/);

    const farbledPluginArrays = new WeakMap();
    const farbledMimeTypeArrays = new WeakMap();
    const farbledPlugins = new WeakMap();
    const farbledMimeTypes = new WeakMap();
    const realmNavigatorStates = new WeakMap();
    const patchedPluginArrayProtos = new WeakSet();
    const patchedMimeTypeArrayProtos = new WeakSet();
    const patchedPluginProtos = new WeakSet();
    const patchedMimeTypeProtos = new WeakSet();
    const patchedNavRealms = new WeakSet();

    function patchNamedListProto(proto, stateMap, includeRefresh) {
        if (!proto) return;

        const lenDesc = nativeGetOwnPropertyDescriptor(proto, 'length');
        if (lenDesc && typeof lenDesc.get === 'function') {
            const origLenGet = lenDesc.get;
            nativeDefineProperty(proto, 'length', {
                get: registerNative(function() {
                    const st = stateMap.get(this);
                    return st ? st.entries.length : origLenGet.call(this);
                }, 'get length', origLenGet),
                enumerable: lenDesc.enumerable,
                configurable: lenDesc.configurable
            });
        }

        const itemDesc = nativeGetOwnPropertyDescriptor(proto, 'item');
        if (itemDesc && typeof itemDesc.value === 'function') {
            const origItem = itemDesc.value;
            nativeDefineProperty(proto, 'item', {
                value: registerNative(function(index) {
                    const st = stateMap.get(this);
                    if (!st) return origItem.apply(this, arguments);
                    if (arguments.length === 0) {
                        throw new TypeError('Not enough arguments');
                    }
                    const idx = index >>> 0;
                    return idx < st.entries.length ? st.entries[idx] : null;
                }, 'item', origItem),
                writable: itemDesc.writable,
                enumerable: itemDesc.enumerable,
                configurable: itemDesc.configurable
            });
        }

        const namedDesc = nativeGetOwnPropertyDescriptor(proto, 'namedItem');
        if (namedDesc && typeof namedDesc.value === 'function') {
            const origNamed = namedDesc.value;
            nativeDefineProperty(proto, 'namedItem', {
                value: registerNative(function(name) {
                    const st = stateMap.get(this);
                    if (!st) return origNamed.apply(this, arguments);
                    if (arguments.length === 0) {
                        throw new TypeError('Not enough arguments');
                    }
                    const key = String(name);
                    return nativeHasOwn.call(st.byName, key) ? st.byName[key] : null;
                }, 'namedItem', origNamed),
                writable: namedDesc.writable,
                enumerable: namedDesc.enumerable,
                configurable: namedDesc.configurable
            });
        }

        if (includeRefresh) {
            const refreshDesc = nativeGetOwnPropertyDescriptor(proto, 'refresh');
            if (refreshDesc && typeof refreshDesc.value === 'function') {
                const origRefresh = refreshDesc.value;
                nativeDefineProperty(proto, 'refresh', {
                    value: registerNative(function() {
                        if (stateMap.has(this)) return;
                        return origRefresh.apply(this, arguments);
                    }, 'refresh', origRefresh),
                    writable: refreshDesc.writable,
                    enumerable: refreshDesc.enumerable,
                    configurable: refreshDesc.configurable
                });
            }
        }

        if (typeof Symbol !== 'undefined' && Symbol.iterator && typeof proto[Symbol.iterator] === 'function') {
            const origIter = proto[Symbol.iterator];
            proto[Symbol.iterator] = registerNative(function() {
                const st = stateMap.get(this);
                if (!st) return origIter.call(this);
                return st.entries[Symbol.iterator]();
            }, 'values', origIter);
        }
    }

    function patchPluginArrayProto(PluginArrayProto) {
        if (!PluginArrayProto || patchedPluginArrayProtos.has(PluginArrayProto)) return;
        patchedPluginArrayProtos.add(PluginArrayProto);
        patchNamedListProto(PluginArrayProto, farbledPluginArrays, true);
    }

    function patchMimeTypeArrayProto(MimeTypeArrayProto) {
        if (!MimeTypeArrayProto || patchedMimeTypeArrayProtos.has(MimeTypeArrayProto)) return;
        patchedMimeTypeArrayProtos.add(MimeTypeArrayProto);
        patchNamedListProto(MimeTypeArrayProto, farbledMimeTypeArrays, false);
    }

    function patchPluginProto(PluginProto) {
        if (!PluginProto || patchedPluginProtos.has(PluginProto)) return;
        patchedPluginProtos.add(PluginProto);

        for (const prop of ['name', 'filename', 'description']) {
            const desc = nativeGetOwnPropertyDescriptor(PluginProto, prop);
            if (desc && typeof desc.get === 'function') {
                const origGet = desc.get;
                nativeDefineProperty(PluginProto, prop, {
                    get: registerNative(function() {
                        const st = farbledPlugins.get(this);
                        return st ? st[prop] : origGet.call(this);
                    }, 'get ' + prop, origGet),
                    enumerable: desc.enumerable,
                    configurable: desc.configurable
                });
            }
        }

        const lenDesc = nativeGetOwnPropertyDescriptor(PluginProto, 'length');
        if (lenDesc && typeof lenDesc.get === 'function') {
            const origLenGet = lenDesc.get;
            nativeDefineProperty(PluginProto, 'length', {
                get: registerNative(function() {
                    const st = farbledPlugins.get(this);
                    return st ? st.entries.length : origLenGet.call(this);
                }, 'get length', origLenGet),
                enumerable: lenDesc.enumerable,
                configurable: lenDesc.configurable
            });
        }

        const itemDesc = nativeGetOwnPropertyDescriptor(PluginProto, 'item');
        if (itemDesc && typeof itemDesc.value === 'function') {
            const origItem = itemDesc.value;
            nativeDefineProperty(PluginProto, 'item', {
                value: registerNative(function(index) {
                    const st = farbledPlugins.get(this);
                    if (!st) return origItem.apply(this, arguments);
                    if (arguments.length === 0) {
                        throw new TypeError('Not enough arguments');
                    }
                    const idx = index >>> 0;
                    return idx < st.entries.length ? st.entries[idx] : null;
                }, 'item', origItem),
                writable: itemDesc.writable,
                enumerable: itemDesc.enumerable,
                configurable: itemDesc.configurable
            });
        }

        const namedDesc = nativeGetOwnPropertyDescriptor(PluginProto, 'namedItem');
        if (namedDesc && typeof namedDesc.value === 'function') {
            const origNamed = namedDesc.value;
            nativeDefineProperty(PluginProto, 'namedItem', {
                value: registerNative(function(name) {
                    const st = farbledPlugins.get(this);
                    if (!st) return origNamed.apply(this, arguments);
                    if (arguments.length === 0) {
                        throw new TypeError('Not enough arguments');
                    }
                    const key = String(name);
                    return nativeHasOwn.call(st.byName, key) ? st.byName[key] : null;
                }, 'namedItem', origNamed),
                writable: namedDesc.writable,
                enumerable: namedDesc.enumerable,
                configurable: namedDesc.configurable
            });
        }

        if (typeof Symbol !== 'undefined' && Symbol.iterator && typeof PluginProto[Symbol.iterator] === 'function') {
            const origIter = PluginProto[Symbol.iterator];
            PluginProto[Symbol.iterator] = registerNative(function() {
                const st = farbledPlugins.get(this);
                if (!st) return origIter.call(this);
                return st.entries[Symbol.iterator]();
            }, 'values', origIter);
        }
    }

    function patchMimeTypeProto(MimeTypeProto) {
        if (!MimeTypeProto || patchedMimeTypeProtos.has(MimeTypeProto)) return;
        patchedMimeTypeProtos.add(MimeTypeProto);

        for (const prop of ['type', 'suffixes', 'description', 'enabledPlugin']) {
            const desc = nativeGetOwnPropertyDescriptor(MimeTypeProto, prop);
            if (desc && typeof desc.get === 'function') {
                const origGet = desc.get;
                nativeDefineProperty(MimeTypeProto, prop, {
                    get: registerNative(function() {
                        const st = farbledMimeTypes.get(this);
                        return st ? st[prop] : origGet.call(this);
                    }, 'get ' + prop, origGet),
                    enumerable: desc.enumerable,
                    configurable: desc.configurable
                });
            }
        }
    }

    function buildSyntheticMimeType(MimeTypeProto, mimeType, enabledPlugin) {
        const synthMime = MimeTypeProto ? nativeCreate(MimeTypeProto) : {};
        const data = {
            type: mimeType,
            suffixes: 'pdf',
            description: 'Portable Document Format',
            enabledPlugin
        };
        if (MimeTypeProto) {
            farbledMimeTypes.set(synthMime, data);
        } else {
            nativeDefineProperties(synthMime, {
                type: { value: data.type, enumerable: false, configurable: true },
                suffixes: { value: data.suffixes, enumerable: false, configurable: true },
                description: { value: data.description, enumerable: false, configurable: true },
                enabledPlugin: { value: data.enabledPlugin, enumerable: false, configurable: true }
            });
        }
        return synthMime;
    }

    function buildSyntheticPdfSet(win) {
        const MimeTypeProto = win && win.MimeType && win.MimeType.prototype;
        const PluginProto = win && win.Plugin && win.Plugin.prototype;
        patchMimeTypeProto(MimeTypeProto);
        patchPluginProto(PluginProto);

        const standardNames = [
            'PDF Viewer',
            'Chrome PDF Viewer',
            'Chromium PDF Viewer',
            'Microsoft Edge PDF Viewer',
            'WebKit built-in PDF'
        ];
        const pdfMimeNames = ['application/pdf', 'text/pdf'];
        const plugins = [];
        for (let k = 0; k < standardNames.length; k++) {
            const pName = standardNames[k];
            const synthPlugin = PluginProto ? nativeCreate(PluginProto) : {};
            const mimes = [];
            const byType = nativeCreate(null);
            for (let m = 0; m < pdfMimeNames.length; m++) {
                const mimeType = pdfMimeNames[m];
                const synthMime = buildSyntheticMimeType(MimeTypeProto, mimeType, synthPlugin);
                mimes.push(synthMime);
                byType[mimeType] = synthMime;
                nativeDefineProperty(synthPlugin, m, {
                    value: synthMime,
                    writable: false,
                    enumerable: true,
                    configurable: true
                });
                nativeDefineProperty(synthPlugin, mimeType, {
                    value: synthMime,
                    writable: false,
                    enumerable: false,
                    configurable: true
                });
            }
            if (PluginProto) {
                farbledPlugins.set(synthPlugin, {
                    name: pName,
                    filename: 'internal-pdf-viewer',
                    description: 'Portable Document Format',
                    entries: mimes,
                    byName: byType
                });
            } else {
                nativeDefineProperties(synthPlugin, {
                    length: { value: mimes.length, enumerable: false, configurable: true },
                    name: { value: pName, enumerable: false, configurable: true },
                    filename: { value: 'internal-pdf-viewer', enumerable: false, configurable: true },
                    description: { value: 'Portable Document Format', enumerable: false, configurable: true },
                    item: {
                        value: registerNative(function(idx) {
                            if (arguments.length === 0) throw new TypeError('Not enough arguments');
                            const n = idx >>> 0;
                            return n < mimes.length ? mimes[n] : null;
                        }, 'item'),
                        enumerable: false,
                        configurable: true
                    },
                    namedItem: {
                        value: registerNative(function(name) {
                            if (arguments.length === 0) throw new TypeError('Not enough arguments');
                            const key = String(name);
                            return nativeHasOwn.call(byType, key) ? byType[key] : null;
                        }, 'namedItem'),
                        enumerable: false,
                        configurable: true
                    }
                });
                if (typeof Symbol !== 'undefined' && Symbol.iterator) {
                    nativeDefineProperty(synthPlugin, Symbol.iterator, {
                        value: registerNative(function() { return mimes[Symbol.iterator](); }, 'values'),
                        enumerable: false,
                        configurable: true
                    });
                }
            }
            plugins.push(synthPlugin);
        }

        const primaryPlugin = plugins[0];
        const mimeEntries = pdfMimeNames.map(mimeType =>
            buildSyntheticMimeType(MimeTypeProto, mimeType, primaryPlugin)
        );
        return { plugins, mimeEntries };
    }

    function buildNamedListObject(entries, proto, stateMap, nameKey, includeRefresh) {
        const listObj = proto ? nativeCreate(proto) : {};
        const byName = nativeCreate(null);
        for (let i = 0; i < entries.length; i++) {
            const entry = entries[i];
            nativeDefineProperty(listObj, i, {
                value: entry,
                writable: false,
                enumerable: true,
                configurable: true
            });
            const key = entry && entry[nameKey];
            if (
                key &&
                !nativeHasOwn.call(listObj, key) &&
                key !== 'length' &&
                key !== 'item' &&
                key !== 'namedItem' &&
                (!includeRefresh || key !== 'refresh')
            ) {
                nativeDefineProperty(listObj, key, {
                    value: entry,
                    writable: false,
                    enumerable: false,
                    configurable: true
                });
                byName[key] = entry;
            }
        }
        if (!proto) {
            const props = {
                length: { value: entries.length, enumerable: false, configurable: true },
                item: {
                    value: registerNative(function(idx) {
                        if (arguments.length === 0) throw new TypeError('Not enough arguments');
                        const n = idx >>> 0;
                        return n < entries.length ? entries[n] : null;
                    }, 'item'),
                    enumerable: false,
                    configurable: true
                },
                namedItem: {
                    value: registerNative(function(name) {
                        if (arguments.length === 0) throw new TypeError('Not enough arguments');
                        const key = String(name);
                        return nativeHasOwn.call(byName, key) ? byName[key] : null;
                    }, 'namedItem'),
                    enumerable: false,
                    configurable: true
                }
            };
            if (includeRefresh) {
                props.refresh = {
                    value: registerNative(function() {}, 'refresh'),
                    enumerable: false,
                    configurable: true
                };
            }
            nativeDefineProperties(listObj, props);
            if (typeof Symbol !== 'undefined' && Symbol.iterator) {
                nativeDefineProperty(listObj, Symbol.iterator, {
                    value: registerNative(function() { return entries[Symbol.iterator](); }, 'values'),
                    enumerable: false,
                    configurable: true
                });
            }
        }
        stateMap.set(listObj, { entries, byName });
        return listObj;
    }

    function ensureRealmPdfLists(state, origPlugins, origMimes) {
        if (state.pluginsCache && state.mimeTypesCache) {
            return;
        }
        const hasNative = origPlugins && typeof origPlugins.length === 'number' && origPlugins.length > 0 &&
            origMimes && typeof origMimes.length === 'number' && origMimes.length > 0;
        if (!STRICT_FP_MODE && hasNative) {
            state.pluginsCache = origPlugins;
            state.mimeTypesCache = origMimes;
            return;
        }
        const { plugins, mimeEntries } = buildSyntheticPdfSet(state.win);
        state.pluginsCache = buildNamedListObject(
            plugins,
            state.PluginArrayProto,
            farbledPluginArrays,
            'name',
            true
        );
        state.mimeTypesCache = buildNamedListObject(
            mimeEntries,
            state.MimeTypeArrayProto,
            farbledMimeTypeArrays,
            'type',
            false
        );
    }

    function installPluginsSpoof(win) {
        try {
            const NavCtor = win && win.Navigator;
            const navProto = NavCtor && NavCtor.prototype;
            const navInst = win && win.navigator;
            const cacheKey = navProto || navInst;
            if (!cacheKey) return;

            const PluginArrayProto = win && win.PluginArray && win.PluginArray.prototype;
            const MimeTypeArrayProto = win && win.MimeTypeArray && win.MimeTypeArray.prototype;
            patchPluginArrayProto(PluginArrayProto);
            patchMimeTypeArrayProto(MimeTypeArrayProto);

            if (navInst && !realmNavigatorStates.has(navInst)) {
                realmNavigatorStates.set(navInst, {
                    win,
                    PluginArrayProto,
                    MimeTypeArrayProto,
                    pluginsCache: null,
                    mimeTypesCache: null
                });
            }

            if (patchedNavRealms.has(cacheKey)) return;
            patchedNavRealms.add(cacheKey);

            const origPluginsDesc = (navProto && nativeGetOwnPropertyDescriptor(navProto, 'plugins')) ||
                (navInst ? nativeGetOwnPropertyDescriptor(navInst, 'plugins') : null);
            const origMimesDesc = (navProto && nativeGetOwnPropertyDescriptor(navProto, 'mimeTypes')) ||
                (navInst ? nativeGetOwnPropertyDescriptor(navInst, 'mimeTypes') : null);
            const origPdfDesc = (navProto && nativeGetOwnPropertyDescriptor(navProto, 'pdfViewerEnabled')) ||
                (navInst ? nativeGetOwnPropertyDescriptor(navInst, 'pdfViewerEnabled') : null);

            const defineNavGetter = (prop, origDesc, getterFn) => {
                if (navProto && origDesc) {
                    nativeDefineProperty(navProto, prop, {
                        get: getterFn,
                        enumerable: origDesc.enumerable !== false,
                        configurable: true
                    });
                }
                if (navInst && nativeHasOwn.call(navInst, prop)) {
                    nativeDefineProperty(navInst, prop, {
                        get: getterFn,
                        enumerable: true,
                        configurable: true
                    });
                }
            };

            if (origPluginsDesc && typeof origPluginsDesc.get === 'function') {
                const origGetPlugins = origPluginsDesc.get;
                const origGetMimes = origMimesDesc && typeof origMimesDesc.get === 'function' ? origMimesDesc.get : null;
                const pluginsGetter = registerNative(function() {
                    const st = realmNavigatorStates.get(this);
                    if (!st) return origGetPlugins.call(this);
                    if (!st.pluginsCache) {
                        const rawPlugins = origGetPlugins.call(this);
                        const rawMimes = origGetMimes ? origGetMimes.call(this) : null;
                        ensureRealmPdfLists(st, rawPlugins, rawMimes);
                    }
                    return st.pluginsCache;
                }, 'get plugins', origGetPlugins);
                defineNavGetter('plugins', origPluginsDesc, pluginsGetter);
            }

            if (origMimesDesc && typeof origMimesDesc.get === 'function') {
                const origGetMimes = origMimesDesc.get;
                const origGetPlugins = origPluginsDesc && typeof origPluginsDesc.get === 'function' ? origPluginsDesc.get : null;
                const mimeTypesGetter = registerNative(function() {
                    const st = realmNavigatorStates.get(this);
                    if (!st) return origGetMimes.call(this);
                    if (!st.mimeTypesCache) {
                        const rawPlugins = origGetPlugins ? origGetPlugins.call(this) : null;
                        const rawMimes = origGetMimes.call(this);
                        ensureRealmPdfLists(st, rawPlugins, rawMimes);
                    }
                    return st.mimeTypesCache;
                }, 'get mimeTypes', origGetMimes);
                defineNavGetter('mimeTypes', origMimesDesc, mimeTypesGetter);
            }

            if (origPdfDesc && typeof origPdfDesc.get === 'function') {
                const origGetPdf = origPdfDesc.get;
                const pdfGetter = registerNative(function() {
                    const st = realmNavigatorStates.get(this);
                    if (!st) return origGetPdf.call(this);
                    return true;
                }, 'get pdfViewerEnabled', origGetPdf);
                defineNavGetter('pdfViewerEnabled', origPdfDesc, pdfGetter);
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
            if (!navInst || navInst.globalPrivacyControl !== true) {
                definePropertyStealth(navProto, 'globalPrivacyControl', true, NavCtor);
            }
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
        if (typeof navigator === 'undefined' || navigator.globalPrivacyControl !== true) {
            definePropertyStealth(Navigator.prototype, 'globalPrivacyControl', true);
        }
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

