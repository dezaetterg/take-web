(function() {
    'use strict';
    if (
        typeof window !== 'undefined' &&
        window.location &&
        (window.location.protocol === 'take:' || window.location.protocol === 'take-bergamot:')
    ) {
        return;
    }
    // Injected by BrowserEngine at runtime or fallback seed
    const SESSION_SALT = "/*__TAKE_SESSION_SECRET__*/";
    const NativeRealmCustomEvent = typeof CustomEvent === 'function' ? CustomEvent : null;
    const nativeRealmAddEventListener = (typeof EventTarget !== 'undefined' && EventTarget.prototype && typeof EventTarget.prototype.addEventListener === 'function')
        ? EventTarget.prototype.addEventListener
        : (typeof window !== 'undefined' && typeof window.addEventListener === 'function' ? window.addEventListener : null);
    const nativeRealmDispatchEvent = (typeof EventTarget !== 'undefined' && EventTarget.prototype && typeof EventTarget.prototype.dispatchEvent === 'function')
        ? EventTarget.prototype.dispatchEvent
        : (typeof window !== 'undefined' && typeof window.dispatchEvent === 'function' ? window.dispatchEvent : null);
    const STRICT_FP_MODE = /*__TAKE_STRICT_FP_MODE__*/;
    const ADBLOCK_ENABLED = /*__TAKE_ADBLOCK_ENABLED__*/;
    const WEB_EXTENSION_ACTIVE = /*__TAKE_WEB_EXTENSION_ACTIVE__*/;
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

    function computeRealmPingChannel(host) {
        const key = 'realm:' + SESSION_SALT + ':' + (host || '');
        let h1 = 2166136261;
        let h2 = 0x9e3779b9;
        for (let i = 0; i < key.length; i++) {
            const c = key.charCodeAt(i);
            h1 ^= c;
            h1 = Math.imul(h1, 16777619);
            h2 ^= (c + i) & 0xff;
            h2 = Math.imul(h2, 2246822519);
        }
        return '__take_r_' + (h1 >>> 0).toString(16).padStart(8, '0') + (h2 >>> 0).toString(16).padStart(8, '0');
    }

    const nativeCreate = Object.create;
    const nativeHasOwn = Object.prototype.hasOwnProperty;
    const nativeGetOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
    const nativeCustomEventDetailGet = (NativeRealmCustomEvent && NativeRealmCustomEvent.prototype)
        ? (nativeGetOwnPropertyDescriptor(NativeRealmCustomEvent.prototype, 'detail') || {}).get
        : null;
    const REALM_PING_CH = computeRealmPingChannel(getEffectiveHostname());
    if (typeof window !== 'undefined' && nativeRealmAddEventListener) {
        try {
            const pingOpts = nativeCreate(null);
            pingOpts.capture = true;
            nativeRealmAddEventListener.call(window, REALM_PING_CH, function(ev) {
                try {
                    const det = (typeof nativeCustomEventDetailGet === 'function')
                        ? nativeCustomEventDetailGet.call(ev)
                        : (ev && ev.detail);
                    if (det && typeof det === 'object') {
                        det.installed = true;
                    }
                } catch (_) {}
            }, pingOpts);
        } catch (_) {}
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

    function getTopLevelFrameHostname() {
        try {
            if (typeof window !== 'undefined' && window.location) {
                const ancestors = window.location.ancestorOrigins;
                if (ancestors && ancestors.length > 0) {
                    for (let i = ancestors.length - 1; i >= 0; i--) {
                        const ao = ancestors[i];
                        if (!ao || ao === 'null') continue;
                        try {
                            const h = new URL(ao).hostname;
                            if (h) return h;
                        } catch (_) {}
                    }
                }
            }
        } catch (_) {}
        try {
            let cur = typeof window !== 'undefined' ? window : null;
            let topHost = '';
            for (let depth = 0; depth < 8 && cur; depth++) {
                try {
                    if (cur.location && cur.location.hostname) {
                        topHost = cur.location.hostname;
                    }
                } catch (_) {
                    break;
                }
                if (!cur.parent || cur.parent === cur) break;
                cur = cur.parent;
            }
            if (topHost && (typeof window === 'undefined' || cur === window.top)) {
                return topHost;
            }
        } catch (_) {}
        return getEffectiveHostname();
    }

    const IS_FP_EXCEPTED = hostMatchesDomainList(getTopLevelFrameHostname(), __fpDisabled);
    const IS_ADBLOCK_EXCEPTED = isCurrentDomainExcepted(__adblockDisabled);
    __fpDisabled = null;
    __adblockDisabled = null;
    if (IS_FP_EXCEPTED) {
        return;
    }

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
    const rawDefineProperty = Object.defineProperty;
    const rawDefineProperties = Object.defineProperties;
    const nativeGetOwnPropertyNames = Object.getOwnPropertyNames;
    const nativeGetPrototypeOf = Object.getPrototypeOf;
    const nativeAssign = Object.assign;
    const nativeEntries = Object.entries;
    const nativeReflectApply = Reflect.apply;
    const nativeReflectConstruct = Reflect.construct;
    const nativeRegExpTest = RegExp.prototype.test;
    const nativeRegExpExec = RegExp.prototype.exec;
    const nativeStrReplace = String.prototype.replace;
    const nativeStrSlice = String.prototype.slice;
    const nativeStrSplit = String.prototype.split;
    const nativeStrToLower = String.prototype.toLowerCase;

    function toNullDesc(desc) {
        if (!desc || typeof desc !== 'object') return desc;
        const clean = nativeCreate(null);
        if (nativeHasOwn.call(desc, 'get')) clean.get = desc.get;
        if (nativeHasOwn.call(desc, 'set')) clean.set = desc.set;
        if (nativeHasOwn.call(desc, 'value')) clean.value = desc.value;
        if (nativeHasOwn.call(desc, 'writable')) clean.writable = desc.writable;
        if (nativeHasOwn.call(desc, 'enumerable')) clean.enumerable = desc.enumerable;
        if (nativeHasOwn.call(desc, 'configurable')) clean.configurable = desc.configurable;
        return clean;
    }

    function nativeDefineProperty(target, prop, desc) {
        return rawDefineProperty(target, prop, toNullDesc(desc));
    }

    function nativeDefineProperties(target, props) {
        if (!props || typeof props !== 'object') {
            return rawDefineProperties(target, props);
        }
        const cleanMap = nativeCreate(null);
        const keys = nativeGetOwnPropertyNames(props);
        for (let i = 0; i < keys.length; i++) {
            const k = keys[i];
            cleanMap[k] = toNullDesc(props[k]);
        }
        return rawDefineProperties(target, cleanMap);
    }

    function safeRegexTest(re, str) {
        if (typeof str !== 'string') return false;
        re.lastIndex = 0;
        return nativeRegExpExec.call(re, str) !== null;
    }

    function safeRegexReplace(str, re, repl) {
        if (typeof str !== 'string') return str;
        re.lastIndex = 0;
        let out = '';
        let lastIdx = 0;
        let m;
        while ((m = nativeRegExpExec.call(re, str)) !== null) {
            out += nativeStrSlice.call(str, lastIdx, m.index);
            out += (typeof repl === 'function') ? repl(m) : repl;
            lastIdx = re.lastIndex;
            if (m[0].length === 0) {
                re.lastIndex++;
                if (re.lastIndex > str.length) break;
            }
            if (!re.global) break;
        }
        out += nativeStrSlice.call(str, lastIdx);
        return out;
    }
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
    const realmToStrings = new WeakMap();
    let inCrossRealmToString = false;
    const origToString = Function.prototype.toString;
    const nativeToStringTemplate = origToString.call(origToString);
    const formatNativeFn = (name) => nativeStrReplace.call(nativeToStringTemplate, 'toString', name);

    function registerNative(fn, name, origFn) {
        const targetLen = origFn && typeof origFn.length === 'number' ? origFn.length : fn.length;
        const wrapper = targetLen === 0
            ? {
                [name]() {
                    try {
                        return arguments.length === 0 ? fn.call(this) : fn.apply(this, arguments);
                    } catch (err) {
                        scrubUserScriptStack(err);
                        throw err;
                    }
                }
            }[name]
            : targetLen === 1
            ? {
                [name](a0) {
                    try {
                        return arguments.length === 0
                            ? fn.call(this)
                            : arguments.length === 1
                            ? fn.call(this, a0)
                            : fn.apply(this, arguments);
                    } catch (err) {
                        scrubUserScriptStack(err);
                        throw err;
                    }
                }
            }[name]
            : targetLen === 2
            ? {
                [name](a0, a1) {
                    try {
                        return arguments.length === 0
                            ? fn.call(this)
                            : arguments.length === 1
                            ? fn.call(this, a0)
                            : arguments.length === 2
                            ? fn.call(this, a0, a1)
                            : fn.apply(this, arguments);
                    } catch (err) {
                        scrubUserScriptStack(err);
                        throw err;
                    }
                }
            }[name]
            : {
                [name]() {
                    try {
                        return fn.apply(this, arguments);
                    } catch (err) {
                        scrubUserScriptStack(err);
                        throw err;
                    }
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

    function scrubUserScriptStack(err) {
        try {
            if (!err || (typeof err !== 'object' && typeof err !== 'function')) return err;
            const raw = err.stack;
            if (typeof raw !== 'string' || raw.indexOf('user-script:') === -1) return err;
            const lines = raw.split('\n');
            const clean = [];
            for (let i = 0; i < lines.length; i++) {
                const line = lines[i];
                if (line.indexOf('user-script:') !== -1) {
                    if (
                        clean.length > 0 &&
                        (clean[clean.length - 1] === 'construct@[native code]' ||
                            clean[clean.length - 1] === 'apply@[native code]')
                    ) {
                        clean.pop();
                    }
                    continue;
                }
                clean.push(line);
            }
            nativeDefineProperty(err, 'stack', {
                value: clean.join('\n'),
                writable: true,
                enumerable: false,
                configurable: true
            });
        } catch (_) {}
        return err;
    }

    const wrappedErrorScopes = new WeakSet();
    function installErrorStackScrubber(scope) {
        if (!scope || wrappedErrorScopes.has(scope)) return;
        wrappedErrorScopes.add(scope);
        const names = ['Error', 'TypeError', 'RangeError', 'SyntaxError', 'ReferenceError', 'URIError', 'EvalError'];
        for (let i = 0; i < names.length; i++) {
            const name = names[i];
            const OrigErr = scope[name];
            if (typeof OrigErr !== 'function') continue;
            try {
                const errProxy = registerNativeCtor(new Proxy(OrigErr, {
                    construct(target, args, newTarget) {
                        const inst = Reflect.construct(target, args, newTarget === errProxy ? target : newTarget);
                        return scrubUserScriptStack(inst);
                    },
                    apply(target, thisArg, args) {
                        const inst = Reflect.apply(target, thisArg, args);
                        return scrubUserScriptStack(inst);
                    }
                }), name);
                if (OrigErr.prototype) {
                    nativeDefineProperty(OrigErr.prototype, 'constructor', {
                        value: errProxy,
                        writable: true,
                        configurable: true,
                        enumerable: false
                    });
                }
                nativeDefineProperty(scope, name, {
                    value: errProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
            } catch (_) {}
        }
    }

    const installedToStrings = new WeakSet();
    const patchedNavigators = new WeakSet();

    function findTopSameOriginWindow() {
        let cur = typeof window !== 'undefined' ? window : null;
        for (let depth = 0; depth < 8 && cur; depth++) {
            try {
                if (!cur.parent || cur.parent === cur) break;
                if (!cur.parent.Function) break;
                cur = cur.parent;
            } catch (_) {
                break;
            }
        }
        return cur;
    }

    function syncDescendantRealms(rootWin, depth) {
        if (!rootWin || depth >= 4) return;
        try {
            const len = rootWin.length;
            for (let i = 0; i < len; i++) {
                try {
                    const child = rootWin[i];
                    protectRealm(child);
                    syncDescendantRealms(child, depth + 1);
                } catch (_) {}
            }
        } catch (_) {}
    }

    function resolveForeignToString(fn, ownFnProto) {
        let p = nativeGetPrototypeOf(fn);
        let synced = false;
        for (let depth = 0; depth < 8 && p; depth++) {
            if (p !== ownFnProto && nativeHasOwn.call(p, 'apply')) {
                const protoTs = p.toString;
                if (typeof protoTs === 'function' && !installedToStrings.has(protoTs) && !synced) {
                    synced = true;
                    syncDescendantRealms(findTopSameOriginWindow(), 0);
                }
                const ts = realmToStrings.get(p);
                if (ts) return ts;
            }
            p = nativeGetPrototypeOf(p);
        }
        return null;
    }

    const stealthToString = {
        toString() {
            if (typeof this !== 'function') {
                throw new TypeError("Function.prototype.toString requires that 'this' be a Function");
            }
            if (overriddenFns.has(this)) {
                return overriddenFns.get(this);
            }
            if (!inCrossRealmToString) {
                const foreignTs = resolveForeignToString(this, Function.prototype);
                if (foreignTs) {
                    inCrossRealmToString = true;
                    try {
                        return foreignTs.call(this);
                    } finally {
                        inCrossRealmToString = false;
                    }
                }
            }
            return origToString.apply(this, arguments);
        }
    }.toString;

    installedToStrings.add(stealthToString);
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

    try {
        let anc = typeof window !== 'undefined' ? window : null;
        for (let depth = 0; depth < 8 && anc; depth++) {
            if (!anc.parent || anc.parent === anc) break;
            anc = anc.parent;
            const ancFnProto = anc.Function && anc.Function.prototype;
            if (ancFnProto && ancFnProto !== Function.prototype && typeof ancFnProto.toString === 'function') {
                realmToStrings.set(ancFnProto, ancFnProto.toString);
            }
        }
    } catch (_) {}

    const realmPatchers = [];

    function hookFrameRealmGetters(FrameCtor) {
        if (!FrameCtor || !FrameCtor.prototype) return;
        try {
            const iframeContentWindowDesc = nativeGetOwnPropertyDescriptor(FrameCtor.prototype, 'contentWindow');
            if (iframeContentWindowDesc && iframeContentWindowDesc.get) {
                const origGetContentWindow = iframeContentWindowDesc.get;
                nativeDefineProperty(FrameCtor.prototype, 'contentWindow', {
                    get: registerNative(function() {
                        const win = origGetContentWindow.call(this);
                        if (win) protectRealm(win);
                        return win;
                    }, 'get contentWindow', origGetContentWindow),
                    enumerable: iframeContentWindowDesc.enumerable,
                    configurable: iframeContentWindowDesc.configurable
                });
            }
            const iframeContentDocumentDesc = nativeGetOwnPropertyDescriptor(FrameCtor.prototype, 'contentDocument');
            if (iframeContentDocumentDesc && iframeContentDocumentDesc.get) {
                const origGetContentDocument = iframeContentDocumentDesc.get;
                nativeDefineProperty(FrameCtor.prototype, 'contentDocument', {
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

    let lastKnownFrameCount = 0;

    function syncWinFrames(w) {
        try {
            const len = w.length;
            for (let i = 0; i < len; i++) {
                try {
                    protectRealm(w[i]);
                } catch (_) {}
            }
            return len;
        } catch (_) {
            return 0;
        }
    }

    function syncFrameRealms() {
        lastKnownFrameCount = syncWinFrames(window);
    }

    function hookDomFrameMutators(targetWin) {
        if (!targetWin) return;
        const afterMutate = () => {
            try {
                const curLen = targetWin.length;
                if (curLen > 0) {
                    syncWinFrames(targetWin);
                }
                if (targetWin === window) lastKnownFrameCount = curLen;
            } catch (_) {}
        };
        const wrapMethod = (proto, prop) => {
            if (!proto || typeof proto[prop] !== 'function') return;
            const orig = proto[prop];
            proto[prop] = registerNative(function() {
                const ret = orig.apply(this, arguments);
                afterMutate();
                return ret;
            }, prop, orig);
        };
        const wrapSetter = (proto, prop) => {
            if (!proto) return;
            const desc = nativeGetOwnPropertyDescriptor(proto, prop);
            if (desc && desc.set && desc.configurable) {
                const origSet = desc.set;
                nativeDefineProperty(proto, prop, {
                    get: desc.get,
                    set: registerNative(function(val) {
                        const ret = origSet.call(this, val);
                        afterMutate();
                        return ret;
                    }, 'set ' + prop, origSet),
                    enumerable: desc.enumerable,
                    configurable: desc.configurable
                });
            }
        };
        if (targetWin.Node && targetWin.Node.prototype) {
            wrapMethod(targetWin.Node.prototype, 'appendChild');
            wrapMethod(targetWin.Node.prototype, 'insertBefore');
            wrapMethod(targetWin.Node.prototype, 'replaceChild');
            wrapMethod(targetWin.Node.prototype, 'removeChild');
            wrapSetter(targetWin.Node.prototype, 'textContent');
        }
        if (targetWin.Element && targetWin.Element.prototype) {
            for (const m of ['append', 'prepend', 'after', 'before', 'replaceWith', 'replaceChildren', 'remove', 'insertAdjacentElement', 'insertAdjacentHTML']) {
                wrapMethod(targetWin.Element.prototype, m);
            }
            wrapSetter(targetWin.Element.prototype, 'innerHTML');
            wrapSetter(targetWin.Element.prototype, 'outerHTML');
        }
        if (targetWin.ShadowRoot && targetWin.ShadowRoot.prototype) {
            for (const m of ['append', 'prepend', 'replaceChildren']) {
                wrapMethod(targetWin.ShadowRoot.prototype, m);
            }
            wrapSetter(targetWin.ShadowRoot.prototype, 'innerHTML');
        }
        if (targetWin.Range && targetWin.Range.prototype) {
            for (const m of ['insertNode', 'surroundContents', 'deleteContents', 'extractContents']) {
                wrapMethod(targetWin.Range.prototype, m);
            }
        }
        if (targetWin.Document && targetWin.Document.prototype) {
            for (const m of ['write', 'writeln', 'append', 'prepend', 'replaceChildren']) {
                wrapMethod(targetWin.Document.prototype, m);
            }
        }
    }

    function protectRealm(w) {
        if (!w || typeof w !== 'object') return;
        let wFnProto = null;
        try {
            wFnProto = w.Function && w.Function.prototype;
        } catch (_) {
            return;
        }
        if (!wFnProto || wFnProto === Function.prototype) return;
        try {
            const wOrig = wFnProto.toString;
            if (typeof wOrig === 'function' && !installedToStrings.has(wOrig)) {
                realmToStrings.set(wFnProto, wOrig);
                const WTypeError = w.TypeError || TypeError;
                const wStealth = {
                    toString() {
                        if (typeof this !== 'function') {
                            throw new WTypeError("Function.prototype.toString requires that 'this' be a Function");
                        }
                        if (overriddenFns.has(this)) {
                            return overriddenFns.get(this);
                        }
                        if (!inCrossRealmToString) {
                            const foreignTs = resolveForeignToString(this, wFnProto);
                            if (foreignTs) {
                                inCrossRealmToString = true;
                                try {
                                    return foreignTs.call(this);
                                } finally {
                                    inCrossRealmToString = false;
                                }
                            }
                        }
                        return wOrig.apply(this, arguments);
                    }
                }.toString;
                installedToStrings.add(wStealth);
                overriddenFns.set(wStealth, formatNativeFn('toString'));
                overriddenFns.set(wOrig, formatNativeFn('toString'));
                nativeDefineProperty(wFnProto, 'toString', {
                    value: wStealth,
                    writable: true,
                    enumerable: false,
                    configurable: true
                });
            }
        } catch (_) {}
        try {
            let nav = null;
            try {
                nav = w.navigator || null;
            } catch (_) {
                return;
            }
            if (nav && patchedNavigators.has(nav)) {
                return;
            }
            let hasOwnScript = false;
            try {
                if (NativeRealmCustomEvent && nativeRealmDispatchEvent) {
                    const probe = nativeCreate(null);
                    probe.installed = false;
                    const evInit = nativeCreate(null);
                    evInit.detail = probe;
                    const ev = new NativeRealmCustomEvent(REALM_PING_CH, evInit);
                    nativeRealmDispatchEvent.call(w, ev);
                    hasOwnScript = probe.installed === true;
                }
            } catch (_) {
                return;
            }
            if (hasOwnScript) {
                if (nav) patchedNavigators.add(nav);
                return;
            }
            if (nav) patchedNavigators.add(nav);
            for (let i = 0; i < realmPatchers.length; i++) {
                try {
                    realmPatchers[i](w);
                } catch (_) {}
            }
            hookFrameRealmGetters(w.HTMLIFrameElement);
            hookFrameRealmGetters(w.HTMLFrameElement);
            hookDomFrameMutators(w);
            if (typeof w.open === 'function') {
                try {
                    const origWOpen = w.open;
                    w.open = registerNative(function() {
                        const popupWin = origWOpen.apply(this, arguments);
                        if (popupWin) protectRealm(popupWin);
                        return popupWin;
                    }, 'open', origWOpen);
                } catch (_) {}
            }
        } catch (_) {}
    }

    if (typeof HTMLIFrameElement !== 'undefined' && HTMLIFrameElement.prototype) {
        hookFrameRealmGetters(HTMLIFrameElement);
    }
    if (typeof HTMLFrameElement !== 'undefined' && HTMLFrameElement.prototype) {
        hookFrameRealmGetters(HTMLFrameElement);
    }
    if (typeof window !== 'undefined') {
        hookDomFrameMutators(window);
        if (typeof window.open === 'function') {
            try {
                const origWindowOpen = window.open;
                window.open = registerNative(function() {
                    const popupWin = origWindowOpen.apply(this, arguments);
                    if (popupWin) protectRealm(popupWin);
                    return popupWin;
                }, 'open', origWindowOpen);
            } catch (_) {}
        }
        try {
            if (typeof window.addEventListener === 'function') {
                window.addEventListener('DOMContentLoaded', syncFrameRealms, true);
                window.addEventListener('load', syncFrameRealms, true);
            }
            if (typeof MutationObserver === 'function' && typeof document !== 'undefined' && document) {
                const frameObserver = new MutationObserver(() => {
                    if (window.length !== lastKnownFrameCount) {
                        syncFrameRealms();
                    }
                });
                const startTarget = document.documentElement || document;
                if (startTarget) {
                    frameObserver.observe(startTarget, { childList: true, subtree: true });
                }
            }
        } catch (_) {}
    }

    function definePropertyStealth(obj, prop, value, expectedCtor) {
        try {
            const origDesc = nativeGetOwnPropertyDescriptor(obj, prop);
            const origGetter = origDesc && origDesc.get;
            const gname = 'get ' + prop;
            const getter = {
                [gname]() {
                    if (origGetter) {
                        origGetter.call(this);
                    } else if (expectedCtor) {
                        if (!(this instanceof expectedCtor)) {
                            throw new TypeError('Illegal invocation');
                        }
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

    const TWO_PART_SUFFIXES = new Set([
        'co.uk', 'org.uk', 'gov.uk', 'ac.uk', 'me.uk',
        'com.au', 'net.au', 'org.au', 'edu.au',
        'co.jp', 'ne.jp', 'or.jp', 'ac.jp', 'go.jp',
        'com.br', 'net.br', 'org.br',
        'com.tr', 'org.tr', 'gov.tr',
        'co.nz', 'org.nz', 'net.nz',
        'com.cn', 'net.cn', 'org.cn',
        'co.kr', 'or.kr', 'go.kr',
        'com.mx', 'org.mx',
        'co.za', 'org.za',
        'co.in', 'net.in', 'org.in',
        'com.sg', 'com.hk', 'com.tw', 'com.ua', 'com.ar',
        'com.ru', 'org.ru', 'net.ru', 'spb.ru', 'msk.ru',
        'co.il', 'com.pl', 'co.id', 'com.vn', 'co.th',
        'com.my', 'com.ph', 'com.eg', 'com.sa', 'com.co',
        'com.pe', 'com.ve', 'com.cl', 'com.ec', 'com.pk',
        'com.bd', 'com.ng', 'co.ke', 'eu.org',
        'github.io', 'gitlab.io', 'vercel.app', 'netlify.app',
        'pages.dev', 'web.app', 'firebaseapp.com', 'herokuapp.com',
        'onrender.com', 'fly.dev', 'workers.dev', 'blogspot.com',
        'wordpress.com', 'tumblr.com', 'amazonaws.com', 'cloudfront.net',
        'azurewebsites.net', 'appspot.com', 'run.app', 'deno.dev',
        'railway.app', 'surge.sh', 'itch.io', 'neocities.org',
        'ddns.net', 'duckdns.org', 'nip.io', 'sslip.io'
    ]);

    function toRegistrableDomain(rawHost) {
        if (!rawHost || typeof rawHost !== 'string') return '';
        let h = nativeStrToLower.call(rawHost.trim()).replace(/\.+$/, '');
        if (!h) return '';
        if (h === 'localhost' || h.indexOf(':') !== -1 || /^\d{1,3}(?:\.\d{1,3}){3}$/.test(h)) {
            return h;
        }
        const parts = h.split('.').filter(Boolean);
        if (parts.length <= 2) return h;
        const lastTwo = parts[parts.length - 2] + '.' + parts[parts.length - 1];
        if (TWO_PART_SUFFIXES.has(lastTwo) && parts.length >= 3) {
            return parts[parts.length - 3] + '.' + lastTwo;
        }
        return lastTwo;
    }

    function getTopLevelSiteHostname() {
        try {
            if (typeof window !== 'undefined' && window.location) {
                const ancestors = window.location.ancestorOrigins;
                if (ancestors && ancestors.length > 0) {
                    for (let i = ancestors.length - 1; i >= 0; i--) {
                        const ao = ancestors[i];
                        if (!ao || ao === 'null') continue;
                        try {
                            const h = new URL(ao).hostname;
                            if (h) return toRegistrableDomain(h);
                        } catch (_) {}
                    }
                }
            }
        } catch (_) {}
        try {
            let cur = typeof window !== 'undefined' ? window : null;
            let topHost = '';
            for (let depth = 0; depth < 8 && cur; depth++) {
                try {
                    if (cur.location && cur.location.hostname) {
                        topHost = cur.location.hostname;
                    }
                } catch (_) {
                    break;
                }
                if (!cur.parent || cur.parent === cur) break;
                cur = cur.parent;
            }
            if (topHost && (typeof window === 'undefined' || cur === window.top)) {
                return toRegistrableDomain(topHost);
            }
        } catch (_) {}
        try {
            if (typeof document !== 'undefined' && document.referrer) {
                const refHost = new URL(document.referrer).hostname;
                if (refHost && typeof window !== 'undefined' && window.self !== window.top) {
                    return toRegistrableDomain(refHost);
                }
            }
        } catch (_) {}
        const fallback = (typeof window !== 'undefined' && window.location && window.location.hostname) || getEffectiveHostname();
        return toRegistrableDomain(fallback);
    }

    if (typeof window !== 'undefined') installErrorStackScrubber(window);
    realmPatchers.push(installErrorStackScrubber);

    let cachedSeedHost = null;
    let cachedDomainSeed = 0;

    function getDomainSeed() {
        const hostname = getTopLevelSiteHostname();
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

