(function() {
    'use strict';
    // Injected by BrowserEngine at runtime or fallback seed
    const SESSION_SALT = "/*__TAKE_SESSION_SECRET__*/";
    const STRICT_FP_MODE = /*__TAKE_STRICT_FP_MODE__*/;
    let __fpDisabled = /*__TAKE_FP_DISABLED_DOMAINS__*/[];
    let __adblockDisabled = /*__TAKE_ADBLOCK_DISABLED_DOMAINS__*/[];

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

    function hostMatchesDomainList(host, list) {
        if (!host || !Array.isArray(list) || list.length === 0) return false;
        const lc = String(host).toLowerCase();
        for (let i = 0; i < list.length; i++) {
            const d = list[i];
            if (lc === d || lc.endsWith('.' + d)) return true;
        }
        return false;
    }

    function isCurrentDomainExcepted(list) {
        if (!Array.isArray(list) || list.length === 0) return false;
        try {
            if (hostMatchesDomainList(getEffectiveHostname(), list)) {
                return true;
            }
            const ancestors = window.location && window.location.ancestorOrigins;
            if (ancestors && ancestors.length > 0) {
                for (let i = 0; i < ancestors.length; i++) {
                    try {
                        if (hostMatchesDomainList(new URL(ancestors[i]).hostname, list)) {
                            return true;
                        }
                    } catch (_) {}
                }
            }
            let cur = window;
            for (let depth = 0; depth < 8 && cur && cur.parent && cur.parent !== cur; depth++) {
                cur = cur.parent;
                try {
                    if (cur.location && hostMatchesDomainList(cur.location.hostname, list)) {
                        return true;
                    }
                } catch (_) {
                    break;
                }
            }
        } catch (_) {}
        return false;
    }

    const IS_FP_EXCEPTED = isCurrentDomainExcepted(__fpDisabled);
    const IS_ADBLOCK_EXCEPTED = isCurrentDomainExcepted(__adblockDisabled);
    __fpDisabled = null;
    __adblockDisabled = null;
    if (IS_FP_EXCEPTED) {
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

