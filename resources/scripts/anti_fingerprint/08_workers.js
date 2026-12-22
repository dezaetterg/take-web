    // --- 18. Web Worker & SharedWorker Anti-Fingerprinting Insulation ---
    (function() {
        if (typeof window === 'undefined' || !window.Worker) return;

        function getEffectiveWorkerContext(targetWin) {
            const w = targetWin || window;
            try {
                if (w.location && w.location.origin && w.location.origin !== 'null' && /^https?:/i.test(w.location.href)) {
                    return { baseHref: w.location.href, origin: w.location.origin };
                }
            } catch (_) {}
            let ancestorOrigin = '';
            try {
                const ancestors = w.location && w.location.ancestorOrigins;
                if (ancestors && ancestors.length > 0) {
                    for (let i = 0; i < ancestors.length; i++) {
                        if (ancestors[i] && ancestors[i] !== 'null') {
                            ancestorOrigin = ancestors[i];
                            break;
                        }
                    }
                }
            } catch (_) {}
            try {
                let cur = w;
                for (let d = 0; d < 8 && cur && cur.parent && cur.parent !== cur; d++) {
                    cur = cur.parent;
                    try {
                        if (cur.location && cur.location.origin && cur.location.origin !== 'null' && /^https?:/i.test(cur.location.href)) {
                            return { baseHref: cur.location.href, origin: cur.location.origin };
                        }
                    } catch (_) {
                        break;
                    }
                }
            } catch (_) {}
            if (ancestorOrigin) {
                return { baseHref: ancestorOrigin + '/', origin: ancestorOrigin };
            }
            try {
                if (w.location && w.location.href) {
                    return { baseHref: w.location.href, origin: '' };
                }
            } catch (_) {}
            return { baseHref: 'https://localhost/', origin: '' };
        }

        const effectiveWorkerCtx = getEffectiveWorkerContext(window);
        const workerBaseHref = effectiveWorkerCtx.baseHref;

        const workerPrelude = `function(BASE_HREF, SCRIPT_HREF, DEPTH) {
            const _selfBootstrapBlob = (typeof self.location !== 'undefined' && self.location
                && typeof self.location.href === 'string' && self.location.href.indexOf('blob:') === 0)
                ? self.location.href
                : '';
            const wInternalBlobs = new Set();
            if (_selfBootstrapBlob) {
                wInternalBlobs.add(_selfBootstrapBlob);
                const _hi = _selfBootstrapBlob.indexOf('#');
                const _nh = _hi !== -1 ? _selfBootstrapBlob.slice(0, _hi) : _selfBootstrapBlob;
                const _qi = _nh.indexOf('?');
                const _sb = _qi !== -1 ? _nh.slice(0, _qi) : _nh;
                if (_sb && _sb !== _selfBootstrapBlob) wInternalBlobs.add(_sb);
            }
            try {
                if (!(typeof SharedWorkerGlobalScope !== 'undefined' && self instanceof SharedWorkerGlobalScope)
                    && _selfBootstrapBlob
                    && self.URL && typeof self.URL.revokeObjectURL === 'function') {
                    self.URL.revokeObjectURL(_selfBootstrapBlob);
                }
            } catch (_) {}
            try {
                const TARGET_UA = ${JSON.stringify(TARGET_UA)};
                const TARGET_APP = ${JSON.stringify(TARGET_APP_VERSION)};
                const NAV_LANG = ${JSON.stringify(window.__TAKE_LANG__ || '/*__TAKE_NAV_LANG__*/' || 'en-US')};
                const NAV_LANGS = Object.freeze(${JSON.stringify(window.__TAKE_LANGS__ || /*__TAKE_NAV_LANGS__*/)});
                const DOMAIN_SEED = ${getDomainSeed() >>> 0};
                const HW_CONCURRENCY = ${Number(TARGET_HW_CONCURRENCY)};
                const TIMER_MS = ${TIMER_RESOLUTION_MS};
                const STRICT_MODE = ${STRICT_FP_MODE ? 'true' : 'false'};
                const WORKER_CANONICAL_WEBGL1_EXTS = ${JSON.stringify(CANONICAL_WEBGL1_EXTS)};
                const WORKER_CANONICAL_WEBGL2_EXTS = ${JSON.stringify(CANONICAL_WEBGL2_EXTS)};

                const OrigBlob = self.Blob;
                const OrigURL = self.URL;
                const origCreateObjUrl = OrigURL && typeof OrigURL.createObjectURL === 'function' ? OrigURL.createObjectURL.bind(OrigURL) : null;
                const origRevokeObjUrl = OrigURL && typeof OrigURL.revokeObjectURL === 'function' ? OrigURL.revokeObjectURL.bind(OrigURL) : null;
                const nativeImul = Math.imul;
                const nativeFloor = Math.floor;
                const nativeMax = Math.max;
                const nativeMin = Math.min;
                const nativeAbs = Math.abs;
                const nativeRound = Math.round;
                const nativeReflectConstruct = Reflect.construct;

                const wOverridden = new WeakMap();
                const wOrigToString = Function.prototype.toString;
                const wNativeTpl = wOrigToString.call(wOrigToString);
                const wStrReplace = String.prototype.replace;
                const wFmt = function(name) { return wStrReplace.call(wNativeTpl, 'toString', name); };

                function wScrubStack(err) {
                    try {
                        if (!err || (typeof err !== 'object' && typeof err !== 'function')) return err;
                        const raw = err.stack;
                        if (typeof raw !== 'string') return err;
                        const hasSelf = _selfBootstrapBlob && raw.indexOf(_selfBootstrapBlob) !== -1;
                        if (!hasSelf && raw.indexOf('user-script:') === -1 && raw.indexOf('blob:') === -1) return err;
                        const lines = raw.split('\\n');
                        const clean = [];
                        for (let i = 0; i < lines.length; i++) {
                            const line = lines[i];
                            const isSelfLine = _selfBootstrapBlob && line.indexOf(_selfBootstrapBlob) !== -1;
                            const isScriptLine = line.indexOf('user-script:') !== -1;
                            const isWrappedBlob = line.indexOf('blob:') !== -1 && clean.length > 0 && clean[clean.length - 1] === 'importScripts@[native code]';
                            if (isSelfLine || isScriptLine || isWrappedBlob) {
                                while (
                                    clean.length > 0 &&
                                    (clean[clean.length - 1] === 'importScripts@[native code]' ||
                                        clean[clean.length - 1] === 'construct@[native code]' ||
                                        clean[clean.length - 1] === 'apply@[native code]')
                                ) {
                                    clean.pop();
                                }
                                continue;
                            }
                            if (isSelfLine && i > 0) continue;
                            clean.push(line);
                        }
                        if (clean.length > 0 && clean[0] === '@[native code]') {
                            clean.shift();
                        }
                        Object.defineProperty(err, 'stack', {
                            value: clean.join('\\n'),
                            writable: true,
                            enumerable: false,
                            configurable: true
                        });
                    } catch (_) {}
                    return err;
                }

                function wInstallErrorStackScrubber(scope) {
                    if (!scope) return;
                    const names = ['Error', 'TypeError', 'RangeError', 'SyntaxError', 'ReferenceError', 'URIError', 'EvalError'];
                    for (let i = 0; i < names.length; i++) {
                        const name = names[i];
                        const OrigErr = scope[name];
                        if (typeof OrigErr !== 'function') continue;
                        try {
                            const errProxy = wRegCtor(new Proxy(OrigErr, {
                                construct(target, args, newTarget) {
                                    const inst = nativeReflectConstruct(target, args, newTarget === errProxy ? target : newTarget);
                                    return wScrubStack(inst);
                                },
                                apply(target, thisArg, args) {
                                    const inst = Reflect.apply(target, thisArg, args);
                                    return wScrubStack(inst);
                                }
                            }), name);
                            if (OrigErr.prototype) {
                                Object.defineProperty(OrigErr.prototype, 'constructor', {
                                    value: errProxy,
                                    writable: true,
                                    enumerable: false,
                                    configurable: true
                                });
                            }
                            Object.defineProperty(scope, name, {
                                value: errProxy,
                                writable: true,
                                enumerable: false,
                                configurable: true
                            });
                        } catch (_) {}
                    }
                }
                wInstallErrorStackScrubber(typeof self !== 'undefined' ? self : globalThis);

                function stripBlobSuffix(u) {
                    const t = u.trim();
                    const hi = t.indexOf('#');
                    const nh = hi !== -1 ? t.slice(0, hi) : t;
                    const qi = nh.indexOf('?');
                    return qi !== -1 ? nh.slice(0, qi) : nh;
                }

                function isBlockedBootstrapUrl(raw) {
                    if (wInternalBlobs.size === 0 || raw == null) return false;
                    let s = '';
                    try {
                        s = typeof raw === 'string'
                            ? raw
                            : (typeof raw.url === 'string' ? raw.url : (typeof raw.href === 'string' ? raw.href : String(raw)));
                    } catch (_) {
                        return false;
                    }
                    if (!s) return false;
                    const stripped = stripBlobSuffix(s);
                    if (wInternalBlobs.has(s) || (stripped && wInternalBlobs.has(stripped))) return true;
                    if (OrigURL) {
                        try {
                            const abs = new OrigURL(s, BASE_HREF).href;
                            const absStripped = stripBlobSuffix(abs);
                            if (wInternalBlobs.has(abs) || (absStripped && wInternalBlobs.has(absStripped))) return true;
                        } catch (_) {}
                        if (_selfBootstrapBlob) {
                            try {
                                const absSelf = new OrigURL(s, _selfBootstrapBlob).href;
                                const absSelfStripped = stripBlobSuffix(absSelf);
                                if (wInternalBlobs.has(absSelf) || (absSelfStripped && wInternalBlobs.has(absSelfStripped))) return true;
                            } catch (_) {}
                        }
                    }
                    return false;
                }

                function wRegNative(fn, name, origFn) {
                    const targetLen = origFn && typeof origFn.length === 'number' ? origFn.length : fn.length;
                    const wrapper = targetLen === 0
                        ? { [name]() { try { return arguments.length === 0 ? fn.call(this) : fn.apply(this, arguments); } catch (err) { wScrubStack(err); throw err; } } }[name]
                        : targetLen === 1
                        ? { [name](a0) { try { return arguments.length === 0 ? fn.call(this) : arguments.length === 1 ? fn.call(this, a0) : fn.apply(this, arguments); } catch (err) { wScrubStack(err); throw err; } } }[name]
                        : targetLen === 2
                        ? { [name](a0, a1) { try { return arguments.length === 0 ? fn.call(this) : arguments.length === 1 ? fn.call(this, a0) : arguments.length === 2 ? fn.call(this, a0, a1) : fn.apply(this, arguments); } catch (err) { wScrubStack(err); throw err; } } }[name]
                        : { [name]() { try { return fn.apply(this, arguments); } catch (err) { wScrubStack(err); throw err; } } }[name];
                    if (wrapper.length !== targetLen) {
                        try { Object.defineProperty(wrapper, 'length', { value: targetLen, configurable: true }); } catch (_) {}
                    }
                    const nativeStr = wFmt(name);
                    wOverridden.set(wrapper, nativeStr);
                    wOverridden.set(fn, nativeStr);
                    return wrapper;
                }

                function wRegCtor(ctorProxy, name) {
                    wOverridden.set(ctorProxy, wFmt(name));
                    return ctorProxy;
                }

                const wStealthToString = {
                    toString() {
                        if (typeof this !== 'function') {
                            throw new TypeError("Function.prototype.toString requires that 'this' be a Function");
                        }
                        if (wOverridden.has(this)) {
                            return wOverridden.get(this);
                        }
                        return wOrigToString.apply(this, arguments);
                    }
                }.toString;
                wOverridden.set(wStealthToString, wFmt('toString'));
                try {
                    Object.defineProperty(Function.prototype, 'toString', {
                        value: wStealthToString,
                        writable: true,
                        enumerable: false,
                        configurable: true
                    });
                } catch (_) {}

                function defStealth(obj, prop, val) {
                    try {
                        const origDesc = Object.getOwnPropertyDescriptor(obj, prop);
                        const origG = origDesc && origDesc.get;
                        const gname = 'get ' + prop;
                        const g = {
                            [gname]() {
                                if (origG) {
                                    origG.call(this);
                                } else if (typeof WorkerNavigator !== 'undefined' && obj === WorkerNavigator.prototype && !(this instanceof WorkerNavigator)) {
                                    throw new TypeError('Illegal invocation');
                                }
                                return val;
                            }
                        }[gname];
                        Object.defineProperty(obj, prop, {
                            get: wRegNative(g, gname, origG),
                            enumerable: origDesc ? origDesc.enumerable : true,
                            configurable: true
                        });
                    } catch (_) {}
                }

                if (typeof SCRIPT_HREF === 'string' && /^https?:/i.test(SCRIPT_HREF) && OrigURL) {
                    try {
                        if (typeof WorkerLocation !== 'undefined' && WorkerLocation.prototype) {
                            const parsedLoc = new OrigURL(SCRIPT_HREF);
                            const locProto = WorkerLocation.prototype;
                            const locProps = ['href', 'origin', 'protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash'];
                            for (let li = 0; li < locProps.length; li++) {
                                const lk = locProps[li];
                                const lVal = parsedLoc[lk];
                                const lDesc = Object.getOwnPropertyDescriptor(locProto, lk);
                                if (lDesc && lDesc.configurable) {
                                    const gname = 'get ' + lk;
                                    const origG = lDesc.get;
                                    const g = {
                                        [gname]() {
                                            if (origG) origG.call(this);
                                            return lVal;
                                        }
                                    }[gname];
                                    Object.defineProperty(locProto, lk, {
                                        get: wRegNative(g, gname, origG),
                                        enumerable: lDesc.enumerable !== undefined ? lDesc.enumerable : true,
                                        configurable: true
                                    });
                                }
                            }
                            if (typeof locProto.toString === 'function') {
                                const origLocToString = locProto.toString;
                                Object.defineProperty(locProto, 'toString', {
                                    value: wRegNative(function() {
                                        origLocToString.call(this);
                                        return parsedLoc.href;
                                    }, 'toString', origLocToString),
                                    writable: true,
                                    configurable: true,
                                    enumerable: true
                                });
                            }
                        }
                    } catch (_) {}
                }
                const resolveWorkerReq = (typeof SCRIPT_HREF === 'string' && /^https?:/i.test(SCRIPT_HREF) && OrigURL);
                try {
                    if (typeof self.importScripts === 'function') {
                        const origImportScripts = self.importScripts;
                        self.importScripts = wRegNative(function() {
                            const resolved = [];
                            for (let ii = 0; ii < arguments.length; ii++) {
                                const rawArg = arguments[ii];
                                const arg = (rawArg != null && typeof rawArg !== 'string')
                                    ? ((typeof rawArg === 'object' && typeof rawArg.href === 'string') ? rawArg.href : String(rawArg))
                                    : rawArg;
                                if (isBlockedBootstrapUrl(arg)) {
                                    throw new DOMException('Failed to execute importScripts', 'NetworkError');
                                }
                                if (resolveWorkerReq) {
                                    try {
                                        resolved.push(new OrigURL(String(arg), SCRIPT_HREF).href);
                                    } catch (_) {
                                        resolved.push(arg);
                                    }
                                } else {
                                    resolved.push(arg);
                                }
                            }
                            return origImportScripts.apply(this, resolved);
                        }, 'importScripts', origImportScripts);
                    }
                } catch (_) {}
                try {
                    if (typeof self.fetch === 'function') {
                        const origFetch = self.fetch;
                        self.fetch = wRegNative(function(input, init) {
                            let target = input;
                            if (target != null && typeof target !== 'string' && !(typeof target === 'object' && typeof target.url === 'string')) {
                                target = (typeof target === 'object' && typeof target.href === 'string') ? target.href : String(target);
                            }
                            if (isBlockedBootstrapUrl(target)) {
                                return Promise.reject(new TypeError('Load failed'));
                            }
                            if (resolveWorkerReq && typeof target === 'string') {
                                try {
                                    const resolvedUrl = new OrigURL(target, SCRIPT_HREF).href;
                                    return arguments.length > 1
                                        ? origFetch.call(this, resolvedUrl, init)
                                        : origFetch.call(this, resolvedUrl);
                                } catch (_) {}
                            }
                            if (target !== input) {
                                return arguments.length > 1
                                    ? origFetch.call(this, target, init)
                                    : origFetch.call(this, target);
                            }
                            return origFetch.apply(this, arguments);
                        }, 'fetch', origFetch);
                    }
                } catch (_) {}
                try {
                    if (typeof XMLHttpRequest !== 'undefined' && XMLHttpRequest.prototype && XMLHttpRequest.prototype.open) {
                        const origXhrOpen = XMLHttpRequest.prototype.open;
                        XMLHttpRequest.prototype.open = wRegNative(function(method, url) {
                            let target = url;
                            if (target != null && typeof target !== 'string') {
                                target = (typeof target === 'object' && typeof target.href === 'string') ? target.href : String(target);
                            }
                            if (isBlockedBootstrapUrl(target)) {
                                throw new DOMException('Failed to load', 'NetworkError');
                            }
                            if (resolveWorkerReq && typeof target === 'string') {
                                try {
                                    const args = Array.prototype.slice.call(arguments);
                                    args[1] = new OrigURL(target, SCRIPT_HREF).href;
                                    return origXhrOpen.apply(this, args);
                                } catch (_) {}
                            }
                            if (target !== url) {
                                const args = Array.prototype.slice.call(arguments);
                                args[1] = target;
                                return origXhrOpen.apply(this, args);
                            }
                            return origXhrOpen.apply(this, arguments);
                        }, 'open', origXhrOpen);
                    }
                } catch (_) {}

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

                const nativeCreate = Object.create;
                const nativeHasOwn = Object.prototype.hasOwnProperty;
                const rawDefineProperty = Object.defineProperty;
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

                ${tzOffsetMinutes.toString()}
                ${utcWall.toString()}
                ${installDateAndIntlSpoof.toString()}
                try {
                    installDateAndIntlSpoof(typeof self !== 'undefined' ? self : globalThis, ${JSON.stringify(SPOOFED_TIMEZONE)}, ${JSON.stringify(SAFE_DEFAULT_LOCALE)}, wRegNative, wRegCtor);
                } catch (_) {}

                if (typeof Performance !== 'undefined' && Performance.prototype && Performance.prototype.now) {
                    const origPerfNow = Performance.prototype.now;
                    Performance.prototype.now = wRegNative(function() {
                        return nativeFloor(origPerfNow.call(this) / TIMER_MS) * TIMER_MS;
                    }, 'now', origPerfNow);
                }
                if (STRICT_MODE) {
                    const wQuantizeMs = function(v) {
                        return (typeof v === 'number' && Number.isFinite(v))
                            ? nativeFloor(v / TIMER_MS) * TIMER_MS
                            : v;
                    };
                    if (typeof Date !== 'undefined' && typeof Date.now === 'function') {
                        const origWDateNow = Date.now;
                        const wPageStartMs = origWDateNow.call(Date);
                        Date.now = wRegNative(function() {
                            return wQuantizeMs(origWDateNow.call(this));
                        }, 'now', origWDateNow);
                        const wDp = Date.prototype;
                        if (wDp && typeof wDp.getTime === 'function') {
                            const WOrigDate = Date;
                            const wOrigGetTime = wDp.getTime;
                            const wOrigValueOf = wDp.valueOf;
                            const wOrigGetMs = wDp.getMilliseconds;
                            const wOrigGetUtcMs = wDp.getUTCMilliseconds;
                            const wOrigToISO = wDp.toISOString;
                            const wToPrimSym = typeof Symbol === 'function' && Symbol.toPrimitive;
                            const wOrigToPrim = wToPrimSym ? wDp[wToPrimSym] : null;
                            const wCoarsenDate = function(dateObj) {
                                const raw = wOrigGetTime.call(dateObj);
                                if (typeof raw === 'number' && Number.isFinite(raw) && raw >= wPageStartMs && raw <= origWDateNow.call(WOrigDate)) {
                                    return wQuantizeMs(raw);
                                }
                                return raw;
                            };
                            const wOrigSetTime = wDp.setTime;
                            if (typeof wOrigSetTime === 'function') {
                                const wSetSpecs = [
                                    ['setSeconds', 2], ['setUTCSeconds', 2],
                                    ['setMinutes', 3], ['setUTCMinutes', 3],
                                    ['setHours', 4], ['setUTCHours', 4],
                                    ['setDate', 99], ['setUTCDate', 99],
                                    ['setMonth', 99], ['setUTCMonth', 99],
                                    ['setFullYear', 99], ['setUTCFullYear', 99]
                                ];
                                for (let si = 0; si < wSetSpecs.length; si++) {
                                    const sn = wSetSpecs[si][0];
                                    const minMs = wSetSpecs[si][1];
                                    const wOrigSet = wDp[sn];
                                    if (typeof wOrigSet !== 'function') continue;
                                    wDp[sn] = wRegNative(function() {
                                        if (arguments.length < minMs) {
                                            const raw = wOrigGetTime.call(this);
                                            if (typeof raw === 'number' && Number.isFinite(raw) && raw >= wPageStartMs && raw <= origWDateNow.call(WOrigDate)) {
                                                wOrigSetTime.call(this, wQuantizeMs(raw));
                                            }
                                        }
                                        return wOrigSet.apply(this, arguments);
                                    }, sn, wOrigSet);
                                }
                            }
                            wDp.getTime = wRegNative(function() { return wCoarsenDate(this); }, 'getTime', wOrigGetTime);
                            if (typeof wOrigValueOf === 'function') {
                                wDp.valueOf = wRegNative(function() { return wCoarsenDate(this); }, 'valueOf', wOrigValueOf);
                            }
                            if (typeof wOrigGetMs === 'function') {
                                wDp.getMilliseconds = wRegNative(function() {
                                    const raw = wOrigGetTime.call(this);
                                    const c = wCoarsenDate(this);
                                    return c !== raw ? (((c % 1000) + 1000) % 1000) : wOrigGetMs.call(this);
                                }, 'getMilliseconds', wOrigGetMs);
                            }
                            if (typeof wOrigGetUtcMs === 'function') {
                                wDp.getUTCMilliseconds = wRegNative(function() {
                                    const raw = wOrigGetTime.call(this);
                                    const c = wCoarsenDate(this);
                                    return c !== raw ? (((c % 1000) + 1000) % 1000) : wOrigGetUtcMs.call(this);
                                }, 'getUTCMilliseconds', wOrigGetUtcMs);
                            }
                            if (typeof wOrigToISO === 'function') {
                                wDp.toISOString = wRegNative(function() {
                                    const raw = wOrigGetTime.call(this);
                                    const c = wCoarsenDate(this);
                                    return c !== raw ? wOrigToISO.call(new WOrigDate(c)) : wOrigToISO.call(this);
                                }, 'toISOString', wOrigToISO);
                            }
                            if (wToPrimSym && typeof wOrigToPrim === 'function') {
                                nativeDefineProperty(wDp, wToPrimSym, {
                                    value: wRegNative(function(hint) {
                                        if (hint === 'number') return wCoarsenDate(this);
                                        return wOrigToPrim.call(this, hint);
                                    }, '[Symbol.toPrimitive]', wOrigToPrim),
                                    writable: false,
                                    enumerable: false,
                                    configurable: true
                                });
                            }
                        }
                    }
                    if (typeof Temporal !== 'undefined' && Temporal.Now && typeof Temporal.Now.instant === 'function' && Temporal.Instant && typeof Temporal.Instant.fromEpochMilliseconds === 'function') {
                        const origWTempInst = Temporal.Now.instant;
                        const wFromEpochMs = Temporal.Instant.fromEpochMilliseconds;
                        const WTempInstant = Temporal.Instant;
                        const wTNow = Temporal.Now;
                        const getWQuantizedInstant = function() {
                            return wFromEpochMs.call(WTempInstant, wQuantizeMs(origWTempInst.call(wTNow).epochMilliseconds));
                        };
                        try {
                            nativeDefineProperty(wTNow, 'instant', {
                                value: wRegNative(function() {
                                    return getWQuantizedInstant();
                                }, 'instant', origWTempInst),
                                writable: true,
                                enumerable: false,
                                configurable: true
                            });
                            const deriveWZdt = function(tzLike) {
                                return getWQuantizedInstant().toZonedDateTimeISO(tzLike === undefined ? 'UTC' : tzLike);
                            };
                            const wDerived = [
                                ['zonedDateTimeISO', function(tzLike) { return deriveWZdt(tzLike); }],
                                ['plainDateTimeISO', function(tzLike) { return deriveWZdt(tzLike).toPlainDateTime(); }],
                                ['plainTimeISO', function(tzLike) { return deriveWZdt(tzLike).toPlainTime(); }],
                                ['plainDateISO', function(tzLike) { return deriveWZdt(tzLike).toPlainDate(); }]
                            ];
                            for (let wi = 0; wi < wDerived.length; wi++) {
                                const wmName = wDerived[wi][0];
                                const wmFn = wDerived[wi][1];
                                const wOrigFn = wTNow[wmName];
                                if (typeof wOrigFn !== 'function') continue;
                                nativeDefineProperty(wTNow, wmName, {
                                    value: wRegNative(wmFn, wmName, wOrigFn),
                                    writable: true,
                                    enumerable: false,
                                    configurable: true
                                });
                            }
                        } catch (_) {}
                    }
                    const wQuantizeGetters = function(proto, props) {
                        if (!proto) return;
                        for (let i = 0; i < props.length; i++) {
                            const prop = props[i];
                            const d = Object.getOwnPropertyDescriptor(proto, prop);
                            if (d && d.get && d.configurable) {
                                const origG = d.get;
                                try {
                                    nativeDefineProperty(proto, prop, {
                                        get: wRegNative(function() {
                                            return wQuantizeMs(origG.call(this));
                                        }, 'get ' + prop, origG),
                                        enumerable: d.enumerable,
                                        configurable: true
                                    });
                                } catch (_) {}
                            }
                        }
                    };
                    if (typeof Performance !== 'undefined' && Performance.prototype) {
                        wQuantizeGetters(Performance.prototype, ['timeOrigin']);
                    }
                    if (typeof PerformanceEntry !== 'undefined' && PerformanceEntry.prototype) {
                        wQuantizeGetters(PerformanceEntry.prototype, ['startTime', 'duration']);
                    }
                    if (typeof PerformanceResourceTiming !== 'undefined' && PerformanceResourceTiming.prototype) {
                        wQuantizeGetters(PerformanceResourceTiming.prototype, [
                            'workerStart', 'redirectStart', 'redirectEnd', 'fetchStart',
                            'domainLookupStart', 'domainLookupEnd', 'connectStart', 'connectEnd',
                            'secureConnectionStart', 'requestStart', 'finalResponseHeadersStart',
                            'firstInterimResponseStart', 'responseStart', 'responseEnd',
                            'workerRouterEvaluationStart', 'workerCacheLookupStart'
                        ]);
                    }
                }

                ${createPrng.toString()}
                ${hashColor.toString()}
                ${applyRgbaPixelNoise.toString()}
                ${applyWebGLReadbackNoise.toString()}
                ${spoofWebGLParameter.toString()}
                ${isBlockedWebGLExtension.toString()}
                ${isPrivateOrLocalHost.toString()}

                if (typeof self.WebSocket === 'function' && OrigURL) {
                    const OrigWWS = self.WebSocket;
                    const refHref = (typeof SCRIPT_HREF === 'string' && /^https?:/i.test(SCRIPT_HREF))
                        ? SCRIPT_HREF
                        : ((typeof BASE_HREF === 'string' && /^https?:/i.test(BASE_HREF)) ? BASE_HREF : '');
                    let refParsed = null;
                    try { if (refHref) refParsed = new OrigURL(refHref); } catch (_) {}
                    const WrappedWWS = function WebSocket(url, protocols) {
                        if (!(this instanceof WrappedWWS)) {
                            throw new TypeError("Failed to construct 'WebSocket': Please use the 'new' operator.");
                        }
                        let targetUrl = url;
                        try {
                            if (refParsed && (refParsed.protocol === 'http:' || refParsed.protocol === 'https:')) {
                                const pageIsLocal = isPrivateOrLocalHost(refParsed.hostname || '');
                                const parsed = new OrigURL(String(url), refParsed.href);
                                if (parsed.protocol === 'ws:' || parsed.protocol === 'wss:') {
                                    const targetIsLocal = isPrivateOrLocalHost(parsed.hostname);
                                    if (!pageIsLocal && targetIsLocal) {
                                        if (typeof DOMException === 'function') {
                                            throw new DOMException('The operation is insecure.', 'SecurityError');
                                        }
                                        const err = new Error('The operation is insecure.');
                                        err.name = 'SecurityError';
                                        throw err;
                                    }
                                    if (refParsed.protocol === 'https:' && parsed.protocol === 'ws:' && !targetIsLocal) {
                                        parsed.protocol = 'wss:';
                                        targetUrl = parsed.href;
                                    }
                                }
                            }
                        } catch (err) {
                            if (err && err.name === 'SecurityError') throw err;
                        }
                        return arguments.length >= 2 ? new OrigWWS(targetUrl, protocols) : new OrigWWS(targetUrl);
                    };
                    try {
                        WrappedWWS.prototype = OrigWWS.prototype;
                        nativeDefineProperty(OrigWWS.prototype, 'constructor', {
                            value: WrappedWWS,
                            writable: true,
                            enumerable: false,
                            configurable: true
                        });
                        for (const c of [['CONNECTING', 0], ['OPEN', 1], ['CLOSING', 2], ['CLOSED', 3]]) {
                            nativeDefineProperty(WrappedWWS, c[0], {
                                value: c[1],
                                writable: false,
                                enumerable: true,
                                configurable: false
                            });
                        }
                        nativeDefineProperty(self, 'WebSocket', {
                            value: wRegCtor(WrappedWWS, 'WebSocket'),
                            writable: true,
                            enumerable: false,
                            configurable: true
                        });
                    } catch (_) {}
                }

                const wPrecisionOverrides = new WeakMap();
                if (typeof WebGLShaderPrecisionFormat !== 'undefined' && WebGLShaderPrecisionFormat.prototype) {
                    const wSpfProto = WebGLShaderPrecisionFormat.prototype;
                    for (const prop of ['rangeMin', 'rangeMax', 'precision']) {
                        const d = Object.getOwnPropertyDescriptor(wSpfProto, prop);
                        if (d && d.get && d.configurable) {
                            const origG = d.get;
                            Object.defineProperty(wSpfProto, prop, {
                                get: wRegNative(function() {
                                    const raw = origG.call(this);
                                    const ov = wPrecisionOverrides.get(this);
                                    return ov ? ov[prop] : raw;
                                }, 'get ' + prop, origG),
                                enumerable: d.enumerable,
                                configurable: d.configurable
                            });
                        }
                    }
                }

                const hookWorkerWebGL = function(proto, isWebGL2) {
                    if (!proto) return;
                    const workerVendor = 'Apple Inc.';
                    const workerRenderer = 'Apple GPU';
                    const ctxEnabledExts = new WeakMap();
                    const emptyExtSet = new Set();
                    if (proto.getParameter) {
                        const origGetParam = proto.getParameter;
                        proto.getParameter = wRegNative(function(pname) {
                            if (arguments.length === 0) return origGetParam.apply(this, arguments);
                            origGetParam.call(this, 0x1F00);
                            const exts = ctxEnabledExts.get(this) || emptyExtSet;
                            const spoofed = spoofWebGLParameter(pname, workerVendor, workerRenderer, isWebGL2, exts);
                            if (spoofed !== undefined) return spoofed;
                            return origGetParam.apply(this, arguments);
                        }, 'getParameter', origGetParam);
                    }
                    if (proto.getSupportedExtensions) {
                        const origExts = proto.getSupportedExtensions;
                        proto.getSupportedExtensions = wRegNative(function() {
                            const exts = origExts.apply(this, arguments);
                            if (!Array.isArray(exts)) return exts;
                            if (STRICT_MODE) {
                                const realSet = new Set();
                                for (let i = 0; i < exts.length; i++) {
                                    if (typeof exts[i] === 'string') {
                                        realSet.add(exts[i].toLowerCase());
                                    }
                                }
                                const canonical = isWebGL2 ? WORKER_CANONICAL_WEBGL2_EXTS : WORKER_CANONICAL_WEBGL1_EXTS;
                                return canonical.filter(function(e) { return realSet.has(e.toLowerCase()); });
                            }
                            return exts.filter(function(e) { return !isBlockedWebGLExtension(e); });
                        }, 'getSupportedExtensions', origExts);
                    }
                    if (proto.getExtension) {
                        const origExt = proto.getExtension;
                        proto.getExtension = wRegNative(function(name) {
                            if (isBlockedWebGLExtension(name)) return null;
                            const res = origExt.apply(this, arguments);
                            if (res && typeof name === 'string') {
                                let set = ctxEnabledExts.get(this);
                                if (!set) {
                                    set = new Set();
                                    ctxEnabledExts.set(this, set);
                                }
                                set.add(name.toLowerCase());
                            }
                            return res;
                        }, 'getExtension', origExt);
                    }
                    if (proto.getShaderPrecisionFormat) {
                        const origPrec = proto.getShaderPrecisionFormat;
                        proto.getShaderPrecisionFormat = wRegNative(function(shaderType, precisionType) {
                            const res = origPrec.apply(this, arguments);
                            if (!res) return res;
                            const isFloat = (precisionType === 0x8DF0 || precisionType === 0x8DF1 || precisionType === 0x8DF2);
                            const isHigh = (precisionType === 0x8DF2 || precisionType === 0x8DF5);
                            const isMed = (precisionType === 0x8DF1 || precisionType === 0x8DF4);
                            const rMin = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 31 : 15);
                            const rMax = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 30 : 14);
                            const prec = isFloat ? (isHigh ? 23 : (isMed ? 10 : 8)) : 0;
                            wPrecisionOverrides.set(res, { rangeMin: rMin, rangeMax: rMax, precision: prec });
                            return res;
                        }, 'getShaderPrecisionFormat', origPrec);
                    }
                    if (proto.readPixels) {
                        const origReadPixels = proto.readPixels;
                        proto.readPixels = wRegNative(function(x, y, width, height, format, type, pixels) {
                            origReadPixels.apply(this, arguments);
                            try {
                                const isTiny = (this.drawingBufferWidth <= 0 || this.drawingBufferHeight <= 0);
                                if (!isTiny && pixels && ArrayBuffer.isView(pixels)) {
                                    applyWebGLReadbackNoise(pixels, format, DOMAIN_SEED, 0, undefined, x | 0, y | 0, width | 0, height | 0);
                                }
                            } catch (_) {}
                        }, 'readPixels', origReadPixels);
                    }
                    if (isWebGL2 && proto.getBufferSubData) {
                        const origGetBufferSubData = proto.getBufferSubData;
                        proto.getBufferSubData = wRegNative(function(target, srcByteOffset, dstBuffer, dstOffset, length) {
                            origGetBufferSubData.apply(this, arguments);
                            try {
                                if (target === 0x88EB && dstBuffer && ArrayBuffer.isView(dstBuffer)) {
                                    const isTiny = (this.drawingBufferWidth <= 0 || this.drawingBufferHeight <= 0);
                                    if (!isTiny) {
                                        const seed = (DOMAIN_SEED ^ nativeImul(srcByteOffset | 0, 131) ^ 0x50424F31) >>> 0;
                                        applyWebGLReadbackNoise(dstBuffer, 0, seed, dstOffset || 0, length);
                                    }
                                }
                            } catch (_) {}
                        }, 'getBufferSubData', origGetBufferSubData);
                    }
                };
                if (typeof WebGLRenderingContext !== 'undefined') hookWorkerWebGL(WebGLRenderingContext.prototype, false);
                if (typeof WebGL2RenderingContext !== 'undefined') hookWorkerWebGL(WebGL2RenderingContext.prototype, true);

                if (typeof OffscreenCanvasRenderingContext2D !== 'undefined') {
                    if (STRICT_MODE) {
                        const wAllowedFonts = new Set([
                            'arial', 'times new roman', 'courier new',
                            '-webkit-standard', '-webkit-body', '-webkit-pictograph',
                            'sans-serif', 'serif', 'monospace', 'cursive', 'fantasy', 'system-ui',
                            'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded', 'emoji', 'math', 'fangsong'
                        ]);
                        const wSanitizeFontList = function(rawList) {
                            const kept = [];
                            const parts = rawList.split(',');
                            for (let i = 0; i < parts.length; i++) {
                                const trimmed = parts[i].trim();
                                const cleaned = trimmed.replace(/^['"]|['"]$/g, '').toLowerCase();
                                if (cleaned && wAllowedFonts.has(cleaned)) kept.push(trimmed);
                            }
                            return kept.length > 0 ? kept.join(', ') : 'sans-serif';
                        };
                        const wSanitizeFontStr = function(fontStr) {
                            if (typeof fontStr !== 'string') return fontStr;
                            const m = /^(\\s*(?:[\\w-]+\\s+)*[\\d.]+(?:px|pt|em|rem|ex|ch|vw|vh|vmin|vmax|%)(?:\\s*\\/\\s*[\\d.]+(?:px|pt|em|rem|%)?)?\\s+)(.+)$/i.exec(fontStr);
                            return m ? (m[1] + wSanitizeFontList(m[2])) : wSanitizeFontList(fontStr);
                        };
                        const wOcFontDesc = Object.getOwnPropertyDescriptor(OffscreenCanvasRenderingContext2D.prototype, 'font');
                        if (wOcFontDesc && wOcFontDesc.get && wOcFontDesc.set && wOcFontDesc.configurable) {
                            const wOrigFontGet = wOcFontDesc.get;
                            const wOrigFontSet = wOcFontDesc.set;
                            Object.defineProperty(OffscreenCanvasRenderingContext2D.prototype, 'font', {
                                get: wRegNative(function() { return wOrigFontGet.call(this); }, 'get font', wOrigFontGet),
                                set: wRegNative(function(val) {
                                    return wOrigFontSet.call(this, typeof val === 'string' ? wSanitizeFontStr(val) : val);
                                }, 'set font', wOrigFontSet),
                                enumerable: wOcFontDesc.enumerable,
                                configurable: true
                            });
                        }
                        if (typeof OffscreenCanvasRenderingContext2D.prototype.measureText === 'function') {
                            const wOrigMT = OffscreenCanvasRenderingContext2D.prototype.measureText;
                            OffscreenCanvasRenderingContext2D.prototype.measureText = wRegNative(function() {
                                try {
                                    if (wOcFontDesc && wOcFontDesc.get && wOcFontDesc.set) {
                                        const cur = wOcFontDesc.get.call(this);
                                        const san = wSanitizeFontStr(cur);
                                        if (cur && san !== cur) {
                                            wOcFontDesc.set.call(this, san);
                                            try { return wOrigMT.apply(this, arguments); }
                                            finally { wOcFontDesc.set.call(this, cur); }
                                        }
                                    }
                                } catch (_) {}
                                return wOrigMT.apply(this, arguments);
                            }, 'measureText', wOrigMT);
                        }
                    }
                    const origOffGetImg = OffscreenCanvasRenderingContext2D.prototype.getImageData;
                    const origOffPutImg = OffscreenCanvasRenderingContext2D.prototype.putImageData;
                    OffscreenCanvasRenderingContext2D.prototype.getImageData = wRegNative(function(sx, sy, sw, sh) {
                        const res = origOffGetImg.apply(this, arguments);
                        try {
                            const d = res && res.data;
                            if (d && d.length >= 4) {
                                const dw = res.width || nativeAbs(sw | 0) || 1;
                                const dh = res.height || nativeAbs(sh | 0) || 1;
                                const rawSx = sx | 0;
                                const rawSy = sy | 0;
                                const rawSw = sw | 0;
                                const rawSh = sh | 0;
                                const nx = rawSw < 0 ? (rawSx + rawSw) : rawSx;
                                const ny = rawSh < 0 ? (rawSy + rawSh) : rawSy;
                                applyRgbaPixelNoise(d, DOMAIN_SEED, dw, dh, nx, ny);
                            }
                        } catch (_) {}
                        return res;
                    }, 'getImageData', origOffGetImg);
                    if (typeof OffscreenCanvas !== 'undefined' && OffscreenCanvas.prototype.convertToBlob) {
                        const origConvToBlob = OffscreenCanvas.prototype.convertToBlob;
                        OffscreenCanvas.prototype.convertToBlob = wRegNative(function() {
                            try {
                                if (this.width > 0 && this.height > 0) {
                                    const clone = new OffscreenCanvas(this.width, this.height);
                                    const cctx = clone.getContext('2d');
                                    if (cctx) {
                                        cctx.drawImage(this, 0, 0);
                                        const img = origOffGetImg.call(cctx, 0, 0, clone.width, clone.height);
                                        if (img && img.data && img.data.length >= 4) {
                                            applyRgbaPixelNoise(img.data, DOMAIN_SEED, img.width || clone.width, img.height || clone.height, 0, 0);
                                            origOffPutImg.call(cctx, img, 0, 0);
                                            return origConvToBlob.apply(clone, arguments);
                                        }
                                    }
                                }
                            } catch (_) {}
                            return origConvToBlob.apply(this, arguments);
                        }, 'convertToBlob', origConvToBlob);
                    }
                }

                if (typeof self !== 'undefined' && typeof self.Worker === 'function') {
                    if (DEPTH >= 8) {
                        self.Worker = wRegCtor(function() {
                            throw new DOMException('Worker nesting limit exceeded', 'SecurityError');
                        }, 'Worker');
                    } else {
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
                            if (!new.target) {
                                throw new TypeError("Constructor Worker requires 'new'");
                            }
                            const target = new.target;
                            const uStr = typeof scriptURL === 'string'
                                ? scriptURL
                                : (OrigURL && scriptURL instanceof OrigURL ? scriptURL.href : (scriptURL != null ? String(scriptURL) : ''));
                            const hasNestedOpts = arguments.length > 1 && options !== undefined;
                            const constructNestedNative = (targetUrl) => nativeReflectConstruct(
                                OrigNestedWorker,
                                hasNestedOpts ? [targetUrl, options] : [targetUrl],
                                target
                            );
                            if (!uStr || childInternalBlobs.has(uStr)) {
                                return constructNestedNative(scriptURL);
                            }
                            const isData = /^data:/i.test(uStr);
                            const isBlob = /^blob:/i.test(uStr);
                            const isMod = Boolean(options && options.type === 'module');
                            let childAbs = null;
                            let childBase = BASE_HREF;
                            let childScriptHref = '';
                            if (!isData) {
                                try {
                                    childAbs = new OrigURL(uStr, BASE_HREF).href;
                                    const baseOrigin = new OrigURL(BASE_HREF).origin;
                                    const childOrigin = isBlob ? baseOrigin : new OrigURL(childAbs).origin;
                                    if (childOrigin !== baseOrigin) {
                                        return constructNestedNative(scriptURL);
                                    }
                                    if (!isBlob) {
                                        childBase = childAbs;
                                        childScriptHref = childAbs;
                                    }
                                } catch (_) {
                                    return constructNestedNative(scriptURL);
                                }
                            }
                            const childPrelude = '(function(){const _w=' + _w.toString() + ';_w(' + JSON.stringify(childBase) + ', ' + JSON.stringify(childScriptHref) + ', ' + (DEPTH + 1) + ');})();\\n';
                            let createdBlob = null;
                            let innerModBlob = null;
                            try {
                                let childBootstrap = null;
                                if (isData) {
                                    const rawCode = decodeChildData(uStr);
                                    if (rawCode === null) {
                                        return constructNestedNative(scriptURL);
                                    }
                                    if (isMod) {
                                        innerModBlob = origCreateObjUrl(new OrigBlob([rawCode], { type: 'application/javascript' }));
                                        childBootstrap = childPrelude + '(function(){const _p=[];const _eh=function(e){_p.push(e);};const _rv=function(){try{if(self.URL&&self.URL.revokeObjectURL)self.URL.revokeObjectURL(' + JSON.stringify(innerModBlob) + ');}catch(_){}};self.addEventListener("message",_eh);import(' + JSON.stringify(innerModBlob) + ').then(function(){_rv();self.removeEventListener("message",_eh);for(let i=0;i<_p.length;i++){try{self.dispatchEvent(_p[i]);}catch(_){if(typeof self.onmessage==="function"){try{self.onmessage(_p[i]);}catch(_2){}}}}},_rv);})();\\n';
                                    } else {
                                        childBootstrap = childPrelude + '\\n' + rawCode + '\\n';
                                    }
                                } else if (isMod) {
                                    childBootstrap = childPrelude + '(function(){const _p=[];const _eh=function(e){_p.push(e);};self.addEventListener("message",_eh);import(' + JSON.stringify(childAbs) + ').then(function(){self.removeEventListener("message",_eh);for(let i=0;i<_p.length;i++){try{self.dispatchEvent(_p[i]);}catch(_){if(typeof self.onmessage==="function"){try{self.onmessage(_p[i]);}catch(_2){}}}}});})();\\n';
                                } else {
                                    childBootstrap = childPrelude + 'importScripts(' + JSON.stringify(childAbs) + ');\\n';
                                }
                                createdBlob = origCreateObjUrl(new OrigBlob([childBootstrap], { type: 'application/javascript' }));
                                childInternalBlobs.add(createdBlob);
                                wInternalBlobs.add(createdBlob);
                                if (innerModBlob) wInternalBlobs.add(innerModBlob);
                                const inst = constructNestedNative(createdBlob);
                                setTimeout(function() {
                                    childInternalBlobs.delete(createdBlob);
                                    wInternalBlobs.delete(createdBlob);
                                    if (innerModBlob) wInternalBlobs.delete(innerModBlob);
                                    try { origRevokeObjUrl(createdBlob); } catch (_) {}
                                    if (innerModBlob) { try { origRevokeObjUrl(innerModBlob); } catch (_) {} }
                                }, 500);
                                return inst;
                            } catch (err) {
                                if (createdBlob) {
                                    childInternalBlobs.delete(createdBlob);
                                    wInternalBlobs.delete(createdBlob);
                                    try { origRevokeObjUrl(createdBlob); } catch (_) {}
                                }
                                if (innerModBlob) {
                                    wInternalBlobs.delete(innerModBlob);
                                    try { origRevokeObjUrl(innerModBlob); } catch (_) {}
                                }
                                if (err && (err.name === 'SecurityError' || (typeof DOMException !== 'undefined' && err instanceof DOMException && err.code === 18))) {
                                    if (STRICT_MODE) {
                                        throw err;
                                    }
                                    return constructNestedNative(scriptURL);
                                }
                                throw err;
                            }
                        };
                        try {
                            Object.defineProperty(NestedWrapper, 'prototype', {
                                value: OrigNestedWorker.prototype,
                                writable: false,
                                enumerable: false,
                                configurable: false
                            });
                            Object.defineProperty(OrigNestedWorker.prototype, 'constructor', {
                                value: NestedWrapper,
                                writable: true,
                                enumerable: false,
                                configurable: true
                            });
                            Object.setPrototypeOf(NestedWrapper, Object.getPrototypeOf(OrigNestedWorker));
                            Object.defineProperty(NestedWrapper, 'name', { value: 'Worker', configurable: true });
                            const nestedLen = typeof OrigNestedWorker.length === 'number' ? OrigNestedWorker.length : 1;
                            Object.defineProperty(NestedWrapper, 'length', { value: nestedLen, configurable: true });
                        } catch (_) {}
                        self.Worker = wRegCtor(NestedWrapper, 'Worker');
                    }
                }
            } catch (_) {}
        }`;

        let cspBlocksBlobWorkers = false;
        try {
            if (typeof document !== 'undefined' && document && document.addEventListener) {
                document.addEventListener('securitypolicyviolation', (ev) => {
                    try {
                        const dir = ev && ev.effectiveDirective;
                        if (ev && ev.isTrusted
                            && (dir === 'worker-src' || dir === 'child-src' || dir === 'default-src')
                            && typeof ev.blockedURI === 'string'
                            && (ev.blockedURI === 'blob' || ev.blockedURI.startsWith('blob:'))) {
                            cspBlocksBlobWorkers = true;
                        }
                    } catch (_) {}
                }, true);
            }
        } catch (_) {}

        const internalWorkerBlobUrls = new Set();
        const activeWorkerBlobTargets = new Set();
        const deferredWorkerRevokes = new Set();
        const sharedWorkerBlobs = new Map();
        const workerStates = new WeakMap();
        const portStates = new WeakMap();
        const realmWorkerOps = new WeakMap();

        function installWorkerFallbackProtos(win) {
            if (!win || realmWorkerOps.has(win)) {
                return win ? realmWorkerOps.get(win) : null;
            }
            const ops = {
                addEventListener: null,
                removeEventListener: null,
                workerPostMessage: null,
                workerTerminate: null,
                workerErrGet: null,
                workerErrSet: null,
                workerMsgGet: null,
                workerMsgSet: null,
                workerMsgErrGet: null,
                workerMsgErrSet: null,
                sharedPortGet: null,
                sharedErrGet: null,
                sharedErrSet: null,
                portPostMessage: null,
                portStart: null,
                portClose: null,
                portMsgGet: null,
                portMsgSet: null,
                portMsgErrGet: null,
                portMsgErrSet: null
            };
            realmWorkerOps.set(win, ops);

            const wrapErrFn = function(st, fn) {
                if (!fn) return fn;
                let wrapped = st.listenerWrappers.get(fn);
                if (!wrapped) {
                    wrapped = typeof fn === 'function'
                        ? function(ev) {
                            if (!st.switched && cspBlocksBlobWorkers) return;
                            return fn.apply(this, arguments);
                        }
                        : {
                            handleEvent(ev) {
                                if (!st.switched && cspBlocksBlobWorkers) return;
                                return fn.handleEvent(ev);
                            }
                        };
                    st.listenerWrappers.set(fn, wrapped);
                }
                return wrapped;
            };

            const Et = win.EventTarget;
            if (Et && Et.prototype) {
                const origAdd = Et.prototype.addEventListener;
                const origRem = Et.prototype.removeEventListener;
                ops.addEventListener = origAdd;
                ops.removeEventListener = origRem;
                if (origAdd) {
                    Et.prototype.addEventListener = registerNative(function(type, listener, opts) {
                        const st = workerStates.get(this);
                        if (st) {
                            if (!st.settled && listener) {
                                st.pendingListeners.push([type, listener, opts]);
                            }
                            const targetListener = (type === 'error' && !st.switched && listener)
                                ? wrapErrFn(st, listener)
                                : listener;
                            return origAdd.call(st.active, type, targetListener, opts);
                        }
                        const pst = portStates.get(this);
                        if (pst) {
                            if (!pst.settled && listener) {
                                pst.pendingPortListeners.push([type, listener, opts]);
                            }
                            return origAdd.call(pst.activePort, type, listener, opts);
                        }
                        return origAdd.apply(this, arguments);
                    }, 'addEventListener', origAdd);
                }
                if (origRem) {
                    Et.prototype.removeEventListener = registerNative(function(type, listener, opts) {
                        const st = workerStates.get(this);
                        if (st) {
                            for (let li = st.pendingListeners.length - 1; li >= 0; li--) {
                                if (st.pendingListeners[li][0] === type && st.pendingListeners[li][1] === listener) {
                                    st.pendingListeners.splice(li, 1);
                                }
                            }
                            const targetListener = (type === 'error' && listener && st.listenerWrappers.has(listener))
                                ? st.listenerWrappers.get(listener)
                                : listener;
                            return origRem.call(st.active, type, targetListener, opts);
                        }
                        const pst = portStates.get(this);
                        if (pst) {
                            for (let li = pst.pendingPortListeners.length - 1; li >= 0; li--) {
                                if (pst.pendingPortListeners[li][0] === type && pst.pendingPortListeners[li][1] === listener) {
                                    pst.pendingPortListeners.splice(li, 1);
                                }
                            }
                            return origRem.call(pst.activePort, type, listener, opts);
                        }
                        return origRem.apply(this, arguments);
                    }, 'removeEventListener', origRem);
                }
            }

            const W = win.Worker;
            if (W && W.prototype) {
                const wp = W.prototype;
                if (wp.postMessage) {
                    const origPost = wp.postMessage;
                    ops.workerPostMessage = origPost;
                    wp.postMessage = registerNative(function() {
                        const st = workerStates.get(this);
                        if (st) {
                            if (!st.settled && st.pendingPosts.length < 64 && (arguments.length < 2 || !arguments[1])) {
                                st.pendingPosts.push(Array.prototype.slice.call(arguments));
                            }
                            return origPost.apply(st.active, arguments);
                        }
                        return origPost.apply(this, arguments);
                    }, 'postMessage', origPost);
                }
                if (wp.terminate) {
                    const origTerm = wp.terminate;
                    ops.workerTerminate = origTerm;
                    wp.terminate = registerNative(function() {
                        const st = workerStates.get(this);
                        if (st) {
                            st.settled = true;
                            st.pendingPosts.length = 0;
                            st.pendingListeners.length = 0;
                            return origTerm.call(st.active);
                        }
                        return origTerm.apply(this, arguments);
                    }, 'terminate', origTerm);
                }
                const errDesc = nativeGetOwnPropertyDescriptor(wp, 'onerror');
                if (errDesc && errDesc.get && errDesc.set) {
                    ops.workerErrGet = errDesc.get;
                    ops.workerErrSet = errDesc.set;
                    nativeDefineProperty(wp, 'onerror', {
                        get: registerNative(function() {
                            const st = workerStates.get(this);
                            if (st) return st.switched ? errDesc.get.call(st.active) : st.onErr;
                            return errDesc.get.call(this);
                        }, 'get onerror', errDesc.get),
                        set: registerNative(function(val) {
                            const st = workerStates.get(this);
                            if (st) {
                                st.onErr = typeof val === 'function' ? val : null;
                                if (st.switched) errDesc.set.call(st.active, val);
                                return;
                            }
                            errDesc.set.call(this, val);
                        }, 'set onerror', errDesc.set),
                        enumerable: errDesc.enumerable,
                        configurable: errDesc.configurable
                    });
                }
                const msgDesc = nativeGetOwnPropertyDescriptor(wp, 'onmessage');
                if (msgDesc && msgDesc.get && msgDesc.set) {
                    ops.workerMsgGet = msgDesc.get;
                    ops.workerMsgSet = msgDesc.set;
                    nativeDefineProperty(wp, 'onmessage', {
                        get: registerNative(function() {
                            const st = workerStates.get(this);
                            return msgDesc.get.call(st ? st.active : this);
                        }, 'get onmessage', msgDesc.get),
                        set: registerNative(function(val) {
                            const st = workerStates.get(this);
                            if (st) {
                                st.onMsg = typeof val === 'function' ? val : null;
                                msgDesc.set.call(st.active, val);
                                return;
                            }
                            msgDesc.set.call(this, val);
                        }, 'set onmessage', msgDesc.set),
                        enumerable: msgDesc.enumerable,
                        configurable: msgDesc.configurable
                    });
                }
                const msgErrDesc = nativeGetOwnPropertyDescriptor(wp, 'onmessageerror');
                if (msgErrDesc && msgErrDesc.get && msgErrDesc.set) {
                    ops.workerMsgErrGet = msgErrDesc.get;
                    ops.workerMsgErrSet = msgErrDesc.set;
                    nativeDefineProperty(wp, 'onmessageerror', {
                        get: registerNative(function() {
                            const st = workerStates.get(this);
                            return msgErrDesc.get.call(st ? st.active : this);
                        }, 'get onmessageerror', msgErrDesc.get),
                        set: registerNative(function(val) {
                            const st = workerStates.get(this);
                            if (st) {
                                st.onMsgErr = typeof val === 'function' ? val : null;
                                msgErrDesc.set.call(st.active, val);
                                return;
                            }
                            msgErrDesc.set.call(this, val);
                        }, 'set onmessageerror', msgErrDesc.set),
                        enumerable: msgErrDesc.enumerable,
                        configurable: msgErrDesc.configurable
                    });
                }
            }

            const SW = win.SharedWorker;
            if (SW && SW.prototype) {
                const swp = SW.prototype;
                const portDesc = nativeGetOwnPropertyDescriptor(swp, 'port');
                if (portDesc && portDesc.get) {
                    ops.sharedPortGet = portDesc.get;
                    nativeDefineProperty(swp, 'port', {
                        get: registerNative(function() {
                            const st = workerStates.get(this);
                            if (st && st.switched) return st.activePort;
                            return portDesc.get.call(this);
                        }, 'get port', portDesc.get),
                        enumerable: portDesc.enumerable,
                        configurable: portDesc.configurable
                    });
                }
                const swErrDesc = nativeGetOwnPropertyDescriptor(swp, 'onerror');
                if (swErrDesc && swErrDesc.get && swErrDesc.set) {
                    ops.sharedErrGet = swErrDesc.get;
                    ops.sharedErrSet = swErrDesc.set;
                    nativeDefineProperty(swp, 'onerror', {
                        get: registerNative(function() {
                            const st = workerStates.get(this);
                            if (st) return st.switched ? swErrDesc.get.call(st.active) : st.onErr;
                            return swErrDesc.get.call(this);
                        }, 'get onerror', swErrDesc.get),
                        set: registerNative(function(val) {
                            const st = workerStates.get(this);
                            if (st) {
                                st.onErr = typeof val === 'function' ? val : null;
                                if (st.switched) swErrDesc.set.call(st.active, val);
                                return;
                            }
                            swErrDesc.set.call(this, val);
                        }, 'set onerror', swErrDesc.set),
                        enumerable: swErrDesc.enumerable,
                        configurable: swErrDesc.configurable
                    });
                }
            }

            const MP = win.MessagePort;
            if (MP && MP.prototype) {
                const mpp = MP.prototype;
                if (mpp.postMessage) {
                    const origPortPost = mpp.postMessage;
                    ops.portPostMessage = origPortPost;
                    mpp.postMessage = registerNative(function() {
                        const pst = portStates.get(this);
                        if (pst) {
                            if (!pst.settled && pst.pendingPosts.length < 64 && (arguments.length < 2 || !arguments[1])) {
                                pst.pendingPosts.push(Array.prototype.slice.call(arguments));
                            }
                            return origPortPost.apply(pst.activePort, arguments);
                        }
                        return origPortPost.apply(this, arguments);
                    }, 'postMessage', origPortPost);
                }
                if (mpp.start) {
                    const origStart = mpp.start;
                    ops.portStart = origStart;
                    mpp.start = registerNative(function() {
                        const pst = portStates.get(this);
                        if (pst) {
                            pst.portStarted = true;
                            return origStart.call(pst.activePort);
                        }
                        return origStart.apply(this, arguments);
                    }, 'start', origStart);
                }
                if (mpp.close) {
                    const origClose = mpp.close;
                    ops.portClose = origClose;
                    mpp.close = registerNative(function() {
                        const pst = portStates.get(this);
                        if (pst) {
                            pst.settled = true;
                            return origClose.call(pst.activePort);
                        }
                        return origClose.apply(this, arguments);
                    }, 'close', origClose);
                }
                const pMsgDesc = nativeGetOwnPropertyDescriptor(mpp, 'onmessage');
                if (pMsgDesc && pMsgDesc.get && pMsgDesc.set) {
                    ops.portMsgGet = pMsgDesc.get;
                    ops.portMsgSet = pMsgDesc.set;
                    nativeDefineProperty(mpp, 'onmessage', {
                        get: registerNative(function() {
                            const pst = portStates.get(this);
                            return pMsgDesc.get.call(pst ? pst.activePort : this);
                        }, 'get onmessage', pMsgDesc.get),
                        set: registerNative(function(val) {
                            const pst = portStates.get(this);
                            if (pst) {
                                pst.onMsg = typeof val === 'function' ? val : null;
                                pst.portStarted = true;
                                pMsgDesc.set.call(pst.activePort, val);
                                return;
                            }
                            pMsgDesc.set.call(this, val);
                        }, 'set onmessage', pMsgDesc.set),
                        enumerable: pMsgDesc.enumerable,
                        configurable: pMsgDesc.configurable
                    });
                }
                const pMsgErrDesc = nativeGetOwnPropertyDescriptor(mpp, 'onmessageerror');
                if (pMsgErrDesc && pMsgErrDesc.get && pMsgErrDesc.set) {
                    ops.portMsgErrGet = pMsgErrDesc.get;
                    ops.portMsgErrSet = pMsgErrDesc.set;
                    nativeDefineProperty(mpp, 'onmessageerror', {
                        get: registerNative(function() {
                            const pst = portStates.get(this);
                            return pMsgErrDesc.get.call(pst ? pst.activePort : this);
                        }, 'get onmessageerror', pMsgErrDesc.get),
                        set: registerNative(function(val) {
                            const pst = portStates.get(this);
                            if (pst) {
                                pst.onMsgErr = typeof val === 'function' ? val : null;
                                pMsgErrDesc.set.call(pst.activePort, val);
                                return;
                            }
                            pMsgErrDesc.set.call(this, val);
                        }, 'set onmessageerror', pMsgErrDesc.set),
                        enumerable: pMsgErrDesc.enumerable,
                        configurable: pMsgErrDesc.configurable
                    });
                }
            }
            return ops;
        }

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

        function buildWorkerPrelude(baseHref, scriptHref) {
            return '(function(){const _w=' + workerPrelude + ';_w(' + JSON.stringify(baseHref) + ', ' + JSON.stringify(scriptHref) + ', 0);})();\n';
        }

        function buildModuleBootstrap(prefix, importTarget, revokeInner) {
            const revokeStmt = revokeInner
                ? '  const _rv=function(){try{if(self.URL&&self.URL.revokeObjectURL)self.URL.revokeObjectURL(' + JSON.stringify(importTarget) + ');}catch(_){}};\n'
                : '  const _rv=function(){};\n';
            return prefix + '\n(function() {\n' +
                '  const _pendingMsgs = [];\n' +
                '  const _pendingConnects = [];\n' +
                '  const _isSw = typeof SharedWorkerGlobalScope !== "undefined" && self instanceof SharedWorkerGlobalScope;\n' +
                '  const _earlyMsg = function(e) { _pendingMsgs.push(e); };\n' +
                '  const _earlyConn = function(e) { _pendingConnects.push(e); };\n' +
                revokeStmt +
                '  if (_isSw) { self.addEventListener("connect", _earlyConn); } else { self.addEventListener("message", _earlyMsg); }\n' +
                '  import(' + JSON.stringify(importTarget) + ').then(function() {\n' +
                '    _rv();\n' +
                '    if (_isSw) {\n' +
                '      self.removeEventListener("connect", _earlyConn);\n' +
                '      for (let i = 0; i < _pendingConnects.length; i++) {\n' +
                '        try { self.dispatchEvent(_pendingConnects[i]); } catch (_) {\n' +
                '          if (typeof self.onconnect === "function") { try { self.onconnect(_pendingConnects[i]); } catch (_2) {} }\n' +
                '        }\n' +
                '      }\n' +
                '    } else {\n' +
                '      self.removeEventListener("message", _earlyMsg);\n' +
                '      for (let i = 0; i < _pendingMsgs.length; i++) {\n' +
                '        try { self.dispatchEvent(_pendingMsgs[i]); } catch (_) {\n' +
                '          if (typeof self.onmessage === "function") { try { self.onmessage(_pendingMsgs[i]); } catch (_2) {} }\n' +
                '        }\n' +
                '      }\n' +
                '    }\n' +
                '  }).catch(function() { _rv(); });\n' +
                '})();\n';
        }

        function wrapWorkerConstructor(OrigClass, className, protoOps) {
            if (!OrigClass) return;
            const Wrapper = function(scriptURL, options) {
                if (!new.target) {
                    throw new TypeError("Constructor " + className + " requires 'new'");
                }
                const target = new.target;
                const urlStr = typeof scriptURL === 'string'
                    ? scriptURL
                    : (NativeURL && scriptURL instanceof NativeURL ? scriptURL.href : (scriptURL != null ? String(scriptURL) : ''));
                if (isMainInternalWorkerBlob(urlStr)) {
                    const WDOMExc = typeof DOMException !== 'undefined' ? DOMException : Error;
                    throw new WDOMExc('Failed to load', 'NetworkError');
                }
                const isDataUrl = /^data:/i.test(urlStr);
                const effCtx = getEffectiveWorkerContext(window);
                let resolvedAbs = null;
                try {
                    if (!isDataUrl && urlStr.length > 0 && effCtx.baseHref && NativeURL) {
                        resolvedAbs = new NativeURL(urlStr, effCtx.baseHref);
                    }
                } catch (_) {}
                const isSameOrigin = Boolean(
                    resolvedAbs && effCtx.origin && resolvedAbs.origin === effCtx.origin
                );
                const isModule = Boolean(options && options.type === 'module');
                const isInternalWrap = internalWorkerBlobUrls.has(urlStr);
                const canWrap = !cspBlocksBlobWorkers
                    && !isInternalWrap
                    && urlStr.length > 0
                    && (isSameOrigin || isDataUrl);

                const hasOptions = arguments.length > 1 && options !== undefined;
                const constructNative = (targetUrl) => nativeReflectConstruct(
                    OrigClass,
                    hasOptions ? [targetUrl, options] : [targetUrl],
                    target
                );

                if (!canWrap) {
                    return constructNative(scriptURL);
                }

                const isShared = className === 'SharedWorker';
                const isExternalBlob = urlStr.startsWith('blob:');
                let workerUrl = scriptURL;
                let createdBlobUrl = null;
                let innerModuleBlobUrl = null;
                let sharedCacheKey = null;
                let cachedSharedEntry = null;
                try {
                    if (isShared && !isDataUrl && !isExternalBlob && resolvedAbs) {
                        sharedCacheKey = (isModule ? 'm:' : 'c:') + resolvedAbs.href;
                        cachedSharedEntry = sharedWorkerBlobs.get(sharedCacheKey) || null;
                    }
                    if (cachedSharedEntry) {
                        workerUrl = cachedSharedEntry.blobUrl;
                        createdBlobUrl = cachedSharedEntry.blobUrl;
                        innerModuleBlobUrl = cachedSharedEntry.innerModUrl;
                    } else {
                        let bootstrap = null;
                        if (isDataUrl) {
                            const rawCode = decodeDataWorkerUrl(urlStr);
                            if (rawCode === null) {
                                return constructNative(scriptURL);
                            }
                            const prefix = buildWorkerPrelude(effCtx.baseHref, '');
                            if (isModule) {
                                innerModuleBlobUrl = nativeCreateObjectURL(new NativeBlob([rawCode], { type: 'application/javascript' }));
                                bootstrap = buildModuleBootstrap(prefix, innerModuleBlobUrl, !isShared);
                            } else {
                                bootstrap = prefix + '\n' + rawCode + '\n';
                            }
                        } else {
                            const absUrl = isExternalBlob ? urlStr : resolvedAbs.href;
                            if (isExternalBlob) {
                                activeWorkerBlobTargets.add(absUrl);
                            }
                            const baseHrefForWorker = isExternalBlob ? effCtx.baseHref : absUrl;
                            const scriptHrefForWorker = isExternalBlob ? '' : absUrl;
                            const prefix = buildWorkerPrelude(baseHrefForWorker, scriptHrefForWorker);
                            bootstrap = isModule
                                ? buildModuleBootstrap(prefix, absUrl)
                                : (prefix + 'importScripts(' + JSON.stringify(absUrl) + ');\n');
                        }
                        const blob = new NativeBlob([bootstrap], { type: 'application/javascript' });
                        workerUrl = nativeCreateObjectURL(blob);
                        createdBlobUrl = workerUrl;
                        internalWorkerBlobUrls.add(createdBlobUrl);
                        if (sharedCacheKey) {
                            if (sharedWorkerBlobs.size >= 32) {
                                const oldestKey = sharedWorkerBlobs.keys().next().value;
                                const oldest = sharedWorkerBlobs.get(oldestKey);
                                sharedWorkerBlobs.delete(oldestKey);
                                if (oldest) {
                                    internalWorkerBlobUrls.delete(oldest.blobUrl);
                                    try { nativeRevokeObjectURL(oldest.blobUrl); } catch (_) {}
                                    if (oldest.innerModUrl) { try { nativeRevokeObjectURL(oldest.innerModUrl); } catch (_) {} }
                                }
                            }
                            sharedWorkerBlobs.set(sharedCacheKey, { blobUrl: createdBlobUrl, innerModUrl: innerModuleBlobUrl });
                        }
                    }
                } catch (_) {
                    if (innerModuleBlobUrl && !sharedCacheKey) { try { nativeRevokeObjectURL(innerModuleBlobUrl); } catch (_) {} }
                    return constructNative(scriptURL);
                }

                try {
                    const instance = constructNative(workerUrl);
                    if (createdBlobUrl && !sharedCacheKey) {
                        nativeSetTimeout(() => {
                            internalWorkerBlobUrls.delete(createdBlobUrl);
                            try { nativeRevokeObjectURL(createdBlobUrl); } catch (_) {}
                            if (innerModuleBlobUrl) { try { nativeRevokeObjectURL(innerModuleBlobUrl); } catch (_) {} }
                        }, 500);
                    }
                    if (isExternalBlob) {
                        nativeSetTimeout(() => {
                            activeWorkerBlobTargets.delete(urlStr);
                            if (deferredWorkerRevokes.has(urlStr)) {
                                deferredWorkerRevokes.delete(urlStr);
                                try { nativeRevokeObjectURL(urlStr); } catch (_) {}
                            }
                        }, 2000);
                    }
                    if ((className !== 'Worker' && className !== 'SharedWorker') || isDataUrl || isExternalBlob) {
                        return instance;
                    }

                    const origAdd = protoOps && protoOps.addEventListener;
                    const origPortGet = protoOps && protoOps.sharedPortGet;
                    const origPortClose = protoOps && protoOps.portClose;
                    const origWorkerTerminate = protoOps && protoOps.workerTerminate;
                    const origSetWorkerErr = isShared ? (protoOps && protoOps.sharedErrSet) : (protoOps && protoOps.workerErrSet);
                    const origSetPortMsg = protoOps && protoOps.portMsgSet;
                    const origSetPortMsgErr = protoOps && protoOps.portMsgErrSet;
                    const origSetWorkerMsg = protoOps && protoOps.workerMsgSet;
                    const origSetWorkerMsgErr = protoOps && protoOps.workerMsgErrSet;
                    const origPortStart = protoOps && protoOps.portStart;
                    const origPortPost = isShared ? (protoOps && protoOps.portPostMessage) : (protoOps && protoOps.workerPostMessage);

                    const nativePort = isShared ? (origPortGet ? origPortGet.call(instance) : instance.port) : instance;
                    const state = {
                        isShared,
                        active: instance,
                        activePort: nativePort,
                        settled: false,
                        switched: false,
                        onErr: null,
                        onMsg: null,
                        onMsgErr: null,
                        portStarted: false,
                        pendingPosts: [],
                        pendingListeners: [],
                        pendingPortListeners: [],
                        listenerWrappers: new WeakMap()
                    };
                    workerStates.set(instance, state);
                    if (isShared && nativePort) {
                        portStates.set(nativePort, state);
                    }

                    const clearPending = function() {
                        state.settled = true;
                        state.pendingPosts.length = 0;
                        state.pendingListeners.length = 0;
                        state.pendingPortListeners.length = 0;
                    };

                    const triggerCspFallback = function(ev) {
                        if (state.switched) return;
                        state.switched = true;
                        state.settled = true;
                        if (ev && typeof ev.stopImmediatePropagation === 'function') {
                            ev.stopImmediatePropagation();
                        }
                        if (ev && typeof ev.preventDefault === 'function') {
                            ev.preventDefault();
                        }
                        if (sharedCacheKey) {
                            const cached = sharedWorkerBlobs.get(sharedCacheKey);
                            if (cached) {
                                sharedWorkerBlobs.delete(sharedCacheKey);
                                internalWorkerBlobUrls.delete(cached.blobUrl);
                                try { nativeRevokeObjectURL(cached.blobUrl); } catch (_) {}
                                if (cached.innerModUrl) { try { nativeRevokeObjectURL(cached.innerModUrl); } catch (_) {} }
                            }
                        } else if (createdBlobUrl) {
                            internalWorkerBlobUrls.delete(createdBlobUrl);
                            try { nativeRevokeObjectURL(createdBlobUrl); } catch (_) {}
                        }
                        try {
                            if (isShared) {
                                if (origPortClose && nativePort) origPortClose.call(nativePort);
                            } else if (origWorkerTerminate) {
                                origWorkerTerminate.call(instance);
                            }
                        } catch (_) {}
                        if (STRICT_FP_MODE) {
                            const errEv = (typeof ErrorEvent === 'function')
                                ? new ErrorEvent('error')
                                : { type: 'error', message: '' };
                            if (typeof state.onErr === 'function') {
                                try { state.onErr.call(instance, errEv); } catch (_) {}
                            }
                            for (let li = 0; li < state.pendingListeners.length; li++) {
                                const entry = state.pendingListeners[li];
                                if (entry[0] === 'error' && typeof entry[1] === 'function') {
                                    try { entry[1].call(instance, errEv); } catch (_) {}
                                }
                            }
                            clearPending();
                            return;
                        }
                        try {
                            const fallback = constructNative(scriptURL);
                            workerStates.set(fallback, state);
                            if (state.onErr && origSetWorkerErr) origSetWorkerErr.call(fallback, state.onErr);
                            for (let li = 0; li < state.pendingListeners.length; li++) {
                                const entry = state.pendingListeners[li];
                                try {
                                    if (origAdd) {
                                        origAdd.call(fallback, entry[0], entry[1], entry[2]);
                                    } else {
                                        fallback.addEventListener(entry[0], entry[1], entry[2]);
                                    }
                                } catch (_) {}
                            }
                            state.active = fallback;
                            const fallbackPort = isShared ? (origPortGet ? origPortGet.call(fallback) : fallback.port) : fallback;
                            state.activePort = fallbackPort;
                            if (isShared && fallbackPort) {
                                portStates.set(fallbackPort, state);
                            }
                            if (state.onMsg) {
                                const setMsg = isShared ? origSetPortMsg : origSetWorkerMsg;
                                if (setMsg) setMsg.call(fallbackPort, state.onMsg);
                            }
                            if (state.onMsgErr) {
                                const setMsgErr = isShared ? origSetPortMsgErr : origSetWorkerMsgErr;
                                if (setMsgErr) setMsgErr.call(fallbackPort, state.onMsgErr);
                            }
                            if (isShared) {
                                for (let pi = 0; pi < state.pendingPortListeners.length; pi++) {
                                    const pEntry = state.pendingPortListeners[pi];
                                    try {
                                        if (origAdd) {
                                            origAdd.call(fallbackPort, pEntry[0], pEntry[1], pEntry[2]);
                                        } else {
                                            fallbackPort.addEventListener(pEntry[0], pEntry[1], pEntry[2]);
                                        }
                                    } catch (_) {}
                                }
                                if (state.portStarted && origPortStart) {
                                    try { origPortStart.call(fallbackPort); } catch (_) {}
                                }
                            }
                            if (origPortPost) {
                                for (let mi = 0; mi < state.pendingPosts.length; mi++) {
                                    try { origPortPost.apply(fallbackPort, state.pendingPosts[mi]); } catch (_) {}
                                }
                            }
                            clearPending();
                        } catch (_) {}
                    };

                    nativeSetTimeout(clearPending, 1500);
                    if (origAdd) {
                        origAdd.call(nativePort, 'message', clearPending, { once: true });
                        origAdd.call(instance, 'error', function(ev) {
                            if (cspBlocksBlobWorkers && !state.switched) {
                                triggerCspFallback(ev);
                                return;
                            }
                            if (!state.switched && ev && !ev.filename && !ev.lineno) {
                                nativeSetTimeout(() => {
                                    if (cspBlocksBlobWorkers && !state.switched) {
                                        triggerCspFallback(ev);
                                        return;
                                    }
                                    state.settled = true;
                                    if (typeof state.onErr === 'function') {
                                        try { state.onErr.call(state.active, ev); } catch (_) {}
                                    }
                                }, 0);
                                return;
                            }
                            state.settled = true;
                            if (typeof state.onErr === 'function') {
                                return state.onErr.call(state.active, ev);
                            }
                        });
                    }
                    return instance;
                } catch (err) {
                    if (createdBlobUrl && !sharedCacheKey) {
                        internalWorkerBlobUrls.delete(createdBlobUrl);
                        try { nativeRevokeObjectURL(createdBlobUrl); } catch (_) {}
                        if (innerModuleBlobUrl) { try { nativeRevokeObjectURL(innerModuleBlobUrl); } catch (_) {} }
                    }
                    if (isExternalBlob) {
                        activeWorkerBlobTargets.delete(urlStr);
                        if (deferredWorkerRevokes.has(urlStr)) {
                            deferredWorkerRevokes.delete(urlStr);
                            try { nativeRevokeObjectURL(urlStr); } catch (_) {}
                        }
                    }
                    const isCspErr = Boolean(
                        err && (err.name === 'SecurityError' || (typeof DOMException !== 'undefined' && err instanceof DOMException && err.code === 18))
                    );
                    if (isCspErr) {
                        cspBlocksBlobWorkers = true;
                        if (STRICT_FP_MODE) {
                            throw err;
                        }
                        return constructNative(scriptURL);
                    }
                    throw err;
                }
            };
            try {
                nativeDefineProperty(Wrapper, 'prototype', {
                    value: OrigClass.prototype,
                    writable: false,
                    enumerable: false,
                    configurable: false
                });
                nativeDefineProperty(OrigClass.prototype, 'constructor', {
                    value: Wrapper,
                    writable: true,
                    enumerable: false,
                    configurable: true
                });
                Object.setPrototypeOf(Wrapper, nativeGetPrototypeOf(OrigClass));
                nativeDefineProperty(Wrapper, 'name', { value: className, configurable: true });
                const origLen = typeof OrigClass.length === 'number' ? OrigClass.length : 1;
                nativeDefineProperty(Wrapper, 'length', { value: origLen, configurable: true });
            } catch (_) {}
            overriddenFns.set(Wrapper, formatNativeFn(className));
            return Wrapper;
        }

        function stripMainBlobSuffix(u) {
            const t = u.trim();
            const hi = t.indexOf('#');
            const nh = hi !== -1 ? t.slice(0, hi) : t;
            const qi = nh.indexOf('?');
            return qi !== -1 ? nh.slice(0, qi) : nh;
        }

        function isMainInternalWorkerBlob(raw) {
            if (internalWorkerBlobUrls.size === 0 || raw == null) return false;
            let s = '';
            try {
                s = typeof raw === 'string'
                    ? raw
                    : (typeof raw.url === 'string' ? raw.url : (typeof raw.href === 'string' ? raw.href : String(raw)));
            } catch (_) {
                return false;
            }
            if (!s) return false;
            const stripped = stripMainBlobSuffix(s);
            if (internalWorkerBlobUrls.has(s) || (stripped && internalWorkerBlobUrls.has(stripped))) {
                return true;
            }
            if (NativeURL) {
                try {
                    const abs = new NativeURL(s, window.location.href).href;
                    const absStripped = stripMainBlobSuffix(abs);
                    if (internalWorkerBlobUrls.has(abs) || (absStripped && internalWorkerBlobUrls.has(absStripped))) {
                        return true;
                    }
                } catch (_) {}
            }
            return false;
        }

        const guardedMainBlobWins = new WeakSet();
        function installMainWorkerBlobGuard(win) {
            if (!win || guardedMainBlobWins.has(win)) return;
            guardedMainBlobWins.add(win);
            try {
                if (typeof win.fetch === 'function') {
                    const origFetch = win.fetch;
                    const WTypeError = win.TypeError || TypeError;
                    const WPromise = win.Promise || Promise;
                    win.fetch = registerNative(function(input) {
                        let target = input;
                        if (target != null && typeof target !== 'string' && !(typeof target === 'object' && typeof target.url === 'string')) {
                            target = (typeof target === 'object' && typeof target.href === 'string') ? target.href : String(target);
                        }
                        if (isMainInternalWorkerBlob(target)) {
                            return WPromise.reject(new WTypeError('Load failed'));
                        }
                        if (target !== input) {
                            const args = Array.prototype.slice.call(arguments);
                            args[0] = target;
                            return origFetch.apply(this, args);
                        }
                        return origFetch.apply(this, arguments);
                    }, 'fetch', origFetch);
                }
            } catch (_) {}
            try {
                if (win.XMLHttpRequest && win.XMLHttpRequest.prototype && typeof win.XMLHttpRequest.prototype.open === 'function') {
                    const origOpen = win.XMLHttpRequest.prototype.open;
                    const WDOMExc = win.DOMException || DOMException;
                    win.XMLHttpRequest.prototype.open = registerNative(function(method, url) {
                        let target = url;
                        if (target != null && typeof target !== 'string') {
                            target = (typeof target === 'object' && typeof target.href === 'string') ? target.href : String(target);
                        }
                        if (isMainInternalWorkerBlob(target)) {
                            throw new WDOMExc('Failed to load', 'NetworkError');
                        }
                        if (target !== url) {
                            const args = Array.prototype.slice.call(arguments);
                            args[1] = target;
                            return origOpen.apply(this, args);
                        }
                        return origOpen.apply(this, arguments);
                    }, 'open', origOpen);
                }
            } catch (_) {}
        }

        function applyWorkerPatch(win) {
            if (!win || !win.Worker) return;
            installMainWorkerBlobGuard(win);
            const protoOps = installWorkerFallbackProtos(win);
            try {
                const WrappedWorker = wrapWorkerConstructor(win.Worker, 'Worker', protoOps);
                if (WrappedWorker) win.Worker = WrappedWorker;
            } catch (_) {}
            try {
                if (typeof win.SharedWorker !== 'undefined') {
                    const WrappedShared = wrapWorkerConstructor(win.SharedWorker, 'SharedWorker', protoOps);
                    if (WrappedShared) win.SharedWorker = WrappedShared;
                }
            } catch (_) {}
            if (STRICT_FP_MODE && win.ServiceWorkerContainer &&
                win.ServiceWorkerContainer.prototype && win.ServiceWorkerContainer.prototype.register) {
                try {
                    const origSwRegister = win.ServiceWorkerContainer.prototype.register;
                    const WDOMException = win.DOMException || DOMException;
                    win.ServiceWorkerContainer.prototype.register = registerNative(function() {
                        return Promise.reject(
                            new WDOMException('ServiceWorker registration is disabled in Strict privacy mode.', 'SecurityError')
                        );
                    }, 'register', origSwRegister);
                } catch (_) {}
            }
        }

        applyWorkerPatch(window);
        realmPatchers.push(applyWorkerPatch);
    })();
})();
