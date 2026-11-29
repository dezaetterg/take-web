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

    const farbledDestinations = new WeakSet();
    const readOnlyAudioBuffers = new WeakSet();
    const clonedChannelCache = new WeakMap();

    const nativeImul = Math.imul;
    const nativeFloor = Math.floor;
    const nativeRound = Math.round;
    const nativeMax = Math.max;
    const nativeMin = Math.min;
    const nativeAbs = Math.abs;
    const NativeFloat32Array = Float32Array;
    const NativeUint8Array = Uint8Array;
    const NativeInt32Array = Int32Array;
    const nativeDefineProperty = Object.defineProperty;
    const nativeDefineProperties = Object.defineProperties;
    const nativeGetOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
    const nativeGetPrototypeOf = Object.getPrototypeOf;
    const nativeCreate = Object.create;
    const nativeAssign = Object.assign;
    const nativeEntries = Object.entries;
    const nativeHasOwn = Object.prototype.hasOwnProperty;
    const nativeReflectApply = Reflect.apply;
    const nativeReflectConstruct = Reflect.construct;
    const nativeRegExpTest = RegExp.prototype.test;
    const nativeStrReplace = String.prototype.replace;
    const nativeStrSplit = String.prototype.split;
    const nativeStrToLower = String.prototype.toLowerCase;
    const nativeCreateElement = typeof Document !== 'undefined' && Document.prototype ? Document.prototype.createElement : null;
    const nativeCanvasGetContext = typeof HTMLCanvasElement !== 'undefined' && HTMLCanvasElement.prototype ? HTMLCanvasElement.prototype.getContext : null;
    const nativeDrawImage = typeof CanvasRenderingContext2D !== 'undefined' && CanvasRenderingContext2D.prototype ? CanvasRenderingContext2D.prototype.drawImage : null;
    const NativeOffscreenCanvas = typeof OffscreenCanvas !== 'undefined' ? OffscreenCanvas : null;
    const nativeOffscreenGetContext = NativeOffscreenCanvas && NativeOffscreenCanvas.prototype ? NativeOffscreenCanvas.prototype.getContext : null;
    const NativeBlob = typeof Blob !== 'undefined' ? Blob : null;
    const NativeURL = typeof URL !== 'undefined' ? URL : null;
    const nativeCreateObjectURL = NativeURL && typeof NativeURL.createObjectURL === 'function' ? NativeURL.createObjectURL.bind(NativeURL) : null;
    const nativeRevokeObjectURL = NativeURL && typeof NativeURL.revokeObjectURL === 'function' ? NativeURL.revokeObjectURL.bind(NativeURL) : null;

    const overriddenFns = new WeakMap();
    const origToString = Function.prototype.toString;
    const nativeToStringTemplate = origToString.call(origToString);
    const formatNativeFn = (name) => nativeStrReplace.call(nativeToStringTemplate, 'toString', name);

    function registerNative(fn, name, origFn) {
        const targetLen = origFn && typeof origFn.length === 'number' ? origFn.length : fn.length;
        const wrapper = targetLen === 0
            ? {
                [name]() {
                    return arguments.length === 0 ? fn.call(this) : fn.apply(this, arguments);
                }
            }[name]
            : targetLen === 1
            ? {
                [name](a0) {
                    return arguments.length === 0
                        ? fn.call(this)
                        : arguments.length === 1
                        ? fn.call(this, a0)
                        : fn.apply(this, arguments);
                }
            }[name]
            : targetLen === 2
            ? {
                [name](a0, a1) {
                    return arguments.length === 0
                        ? fn.call(this)
                        : arguments.length === 1
                        ? fn.call(this, a0)
                        : arguments.length === 2
                        ? fn.call(this, a0, a1)
                        : fn.apply(this, arguments);
                }
            }[name]
            : {
                [name]() {
                    return fn.apply(this, arguments);
                }
            }[name];
        if (wrapper.length !== targetLen) {
            try {
                nativeDefineProperty(wrapper, 'length', { value: targetLen, configurable: true });
            } catch (_) {}
        }
        const nativeStr = formatNativeFn(name);
        overriddenFns.set(wrapper, nativeStr);
        overriddenFns.set(fn, nativeStr);
        return wrapper;
    }

    function registerNativeCtor(ctorProxy, name) {
        overriddenFns.set(ctorProxy, formatNativeFn(name));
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
            return origToString.apply(this, arguments);
        }
    }.toString;

    overriddenFns.set(stealthToString, formatNativeFn('toString'));

    try {
        nativeDefineProperty(Function.prototype, 'toString', {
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
            const wOrig = w.Function.prototype.toString;
            if (typeof wOrig !== 'function' || overriddenFns.has(wOrig)) return;
            const WTypeError = w.TypeError || TypeError;
            const wStealth = {
                toString() {
                    if (typeof this !== 'function') {
                        throw new WTypeError("Function.prototype.toString requires that 'this' be a Function");
                    }
                    if (overriddenFns.has(this)) {
                        return overriddenFns.get(this);
                    }
                    return wOrig.apply(this, arguments);
                }
            }.toString;
            overriddenFns.set(wStealth, formatNativeFn('toString'));
            overriddenFns.set(wOrig, formatNativeFn('toString'));
            nativeDefineProperty(w.Function.prototype, 'toString', {
                value: wStealth,
                writable: true,
                enumerable: false,
                configurable: true
            });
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
            const origDesc = nativeGetOwnPropertyDescriptor(obj, prop);
            const origGetter = origDesc && origDesc.get;
            const gname = 'get ' + prop;
            const getter = {
                [gname]() {
                    if (origGetter) {
                        origGetter.call(this);
                    } else if (typeof Navigator !== 'undefined' && obj === Navigator.prototype && !(this instanceof Navigator)) {
                        throw new TypeError('Illegal invocation');
                    } else if (typeof Screen !== 'undefined' && obj === Screen.prototype && !(this instanceof Screen)) {
                        throw new TypeError('Illegal invocation');
                    } else if (typeof ScreenOrientation !== 'undefined' && obj === ScreenOrientation.prototype && !(this instanceof ScreenOrientation)) {
                        throw new TypeError('Illegal invocation');
                    }
                    return value;
                }
            }[gname];
            const wrapped = registerNative(getter, gname, origGetter);
            nativeDefineProperty(obj, prop, {
                get: wrapped,
                enumerable: true,
                configurable: true
            });
        } catch (_) {}
    }

    let cachedSeedHost = null;
    let cachedDomainSeed = 0;

    function getDomainSeed() {
        const quickHost = (typeof window !== 'undefined' && window.location && window.location.hostname) || '';
        const hostname = quickHost || getEffectiveHostname();
        if (hostname === cachedSeedHost) {
            return cachedDomainSeed;
        }
        let hash = 2166136261;
        const key = SESSION_SALT + ':' + hostname;
        for (let i = 0; i < key.length; i++) {
            hash ^= key.charCodeAt(i);
            hash = nativeImul(hash, 16777619);
        }
        hash ^= hash >>> 16;
        hash = nativeImul(hash, 0x85ebca6b);
        hash ^= hash >>> 13;
        hash = nativeImul(hash, 0xc2b2ae35);
        hash ^= hash >>> 16;
        cachedSeedHost = hostname;
        cachedDomainSeed = hash >>> 0;
        return cachedDomainSeed;
    }

    function createPrng(seed) {
        let s = seed >>> 0;
        return function() {
            s = (s + 0x6D2B79F5) | 0;
            let t = nativeImul(s ^ (s >>> 15), 1 | s);
            t = (t + nativeImul(t ^ (t >>> 7), 61 | t)) ^ t;
            return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
        };
    }

    function getSessionSeed() {
        let hash = 2166136261;
        for (let i = 0; i < SESSION_SALT.length; i++) {
            hash ^= SESSION_SALT.charCodeAt(i);
            hash = nativeImul(hash, 16777619);
        }
        hash ^= hash >>> 16;
        hash = nativeImul(hash, 0x85ebca6b);
        hash ^= hash >>> 13;
        hash = nativeImul(hash, 0xc2b2ae35);
        hash ^= hash >>> 16;
        return hash >>> 0;
    }

