    const OUTER_CHROME_HEIGHT_OFFSET = 88;
    const applyWindowGeometryPatch = (w) => {
        if (!w) return;
        try {
            const origOuterWDesc = nativeGetOwnPropertyDescriptor(w, 'outerWidth');
            const origOuterHDesc = nativeGetOwnPropertyDescriptor(w, 'outerHeight');
            const origOuterW = origOuterWDesc && origOuterWDesc.get;
            const origOuterH = origOuterHDesc && origOuterHDesc.get;
            nativeDefineProperty(w, 'outerWidth', {
                get: registerNative(function() {
                    let isSubframe = false;
                    try {
                        isSubframe = Boolean(w.top && w.top !== w);
                    } catch (_) {
                        isSubframe = true;
                    }
                    if (isSubframe) {
                        try {
                            return w.top.outerWidth;
                        } catch (_) {
                            if (STRICT_FP_MODE) return 1920;
                            if (origOuterW) return origOuterW.call(w);
                        }
                    }
                    return w.innerWidth || 1920;
                }, 'get outerWidth', origOuterW),
                enumerable: true,
                configurable: true
            });
            nativeDefineProperty(w, 'outerHeight', {
                get: registerNative(function() {
                    let isSubframe = false;
                    try {
                        isSubframe = Boolean(w.top && w.top !== w);
                    } catch (_) {
                        isSubframe = true;
                    }
                    if (isSubframe) {
                        try {
                            return w.top.outerHeight;
                        } catch (_) {
                            if (STRICT_FP_MODE) return 1080 + OUTER_CHROME_HEIGHT_OFFSET;
                            if (origOuterH) return origOuterH.call(w);
                        }
                    }
                    return (w.innerHeight || 1080) + OUTER_CHROME_HEIGHT_OFFSET;
                }, 'get outerHeight', origOuterH),
                enumerable: true,
                configurable: true
            });
            definePropertyStealth(w, 'screenX', 0);
            definePropertyStealth(w, 'screenY', 0);
            definePropertyStealth(w, 'screenLeft', 0);
            definePropertyStealth(w, 'screenTop', 0);
        } catch (_) {}
    };
    if (typeof window !== 'undefined') applyWindowGeometryPatch(window);
    realmPatchers.push(applyWindowGeometryPatch);

    if (STRICT_FP_MODE) {
        const getSpoofScreenWidth = (w) => {
            const win = w || (typeof window !== 'undefined' ? window : null);
            const iw = (win && typeof win.innerWidth === 'number' && win.innerWidth > 0)
                ? nativeRound(win.innerWidth)
                : 0;
            return nativeMax(1920, iw);
        };
        const getSpoofScreenHeight = (w) => {
            const win = w || (typeof window !== 'undefined' ? window : null);
            const ih = (win && typeof win.innerHeight === 'number' && win.innerHeight > 0)
                ? nativeRound(win.innerHeight)
                : 0;
            return nativeMax(1080, ih);
        };
        const defineScreenMetricGetter = (obj, prop, computeFn, expectedCtor) => {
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
                        } else if (typeof Screen !== 'undefined' && obj === Screen.prototype && !(this instanceof Screen)) {
                            throw new TypeError('Illegal invocation');
                        }
                        return computeFn();
                    }
                }[gname];
                nativeDefineProperty(obj, prop, {
                    get: registerNative(getter, gname, origGetter),
                    enumerable: origDesc ? origDesc.enumerable : true,
                    configurable: origDesc ? origDesc.configurable : true
                });
            } catch (_) {}
        };

        const applyScreenPatch = (w) => {
            try {
                const ScrCtor = w && w.Screen;
                const scrProto = ScrCtor && ScrCtor.prototype;
                if (scrProto) {
                    defineScreenMetricGetter(scrProto, 'width', () => getSpoofScreenWidth(w), ScrCtor);
                    defineScreenMetricGetter(scrProto, 'height', () => getSpoofScreenHeight(w), ScrCtor);
                    defineScreenMetricGetter(scrProto, 'availWidth', () => getSpoofScreenWidth(w), ScrCtor);
                    defineScreenMetricGetter(scrProto, 'availHeight', () => getSpoofScreenHeight(w), ScrCtor);
                    definePropertyStealth(scrProto, 'availLeft', 0, ScrCtor);
                    definePropertyStealth(scrProto, 'availTop', 0, ScrCtor);
                    definePropertyStealth(scrProto, 'colorDepth', 24, ScrCtor);
                    definePropertyStealth(scrProto, 'pixelDepth', 24, ScrCtor);
                }
                if (w.VisualViewport && w.VisualViewport.prototype) {
                    const vvProto = w.VisualViewport.prototype;
                    definePropertyStealth(vvProto, 'scale', 1, w.VisualViewport);
                    definePropertyStealth(vvProto, 'offsetLeft', 0, w.VisualViewport);
                    definePropertyStealth(vvProto, 'offsetTop', 0, w.VisualViewport);
                    definePropertyStealth(vvProto, 'pageLeft', 0, w.VisualViewport);
                    definePropertyStealth(vvProto, 'pageTop', 0, w.VisualViewport);
                }
                if (w) {
                    definePropertyStealth(w, 'devicePixelRatio', 1);
                }
            } catch (_) {}
        };
        realmPatchers.push(applyScreenPatch);

        // --- 4. Screen Size & Display Geometry (Strict mode only; clamped >= viewport) ---
        if (typeof Screen !== 'undefined') {
            defineScreenMetricGetter(Screen.prototype, 'width', () => getSpoofScreenWidth(window));
            defineScreenMetricGetter(Screen.prototype, 'height', () => getSpoofScreenHeight(window));
            defineScreenMetricGetter(Screen.prototype, 'availWidth', () => getSpoofScreenWidth(window));
            defineScreenMetricGetter(Screen.prototype, 'availHeight', () => getSpoofScreenHeight(window));
            definePropertyStealth(Screen.prototype, 'availLeft', 0);
            definePropertyStealth(Screen.prototype, 'availTop', 0);
            definePropertyStealth(Screen.prototype, 'colorDepth', 24);
            definePropertyStealth(Screen.prototype, 'pixelDepth', 24);
        }
        if (typeof VisualViewport !== 'undefined' && VisualViewport.prototype) {
            definePropertyStealth(VisualViewport.prototype, 'scale', 1, VisualViewport);
            definePropertyStealth(VisualViewport.prototype, 'offsetLeft', 0, VisualViewport);
            definePropertyStealth(VisualViewport.prototype, 'offsetTop', 0, VisualViewport);
            definePropertyStealth(VisualViewport.prototype, 'pageLeft', 0, VisualViewport);
            definePropertyStealth(VisualViewport.prototype, 'pageTop', 0, VisualViewport);
        }

        try {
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

        // --- 4b. CSS Media Query Normalization (window.matchMedia, Strict mode only) ---
        if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
            const origMatchMedia = window.matchMedia;
            const mqlOverrides = typeof WeakMap === 'function' ? new WeakMap() : null;
            const origMqlMatchesDesc = (typeof MediaQueryList !== 'undefined' && MediaQueryList.prototype)
                ? nativeGetOwnPropertyDescriptor(MediaQueryList.prototype, 'matches')
                : null;
            if (origMqlMatchesDesc && origMqlMatchesDesc.get && origMqlMatchesDesc.configurable && mqlOverrides) {
                const origMqlMatchesGet = origMqlMatchesDesc.get;
                nativeDefineProperty(MediaQueryList.prototype, 'matches', {
                    get: registerNative(function() {
                        const nativeVal = origMqlMatchesGet.call(this);
                        return mqlOverrides.has(this) ? mqlOverrides.get(this) : nativeVal;
                    }, 'get matches', origMqlMatchesGet),
                    enumerable: origMqlMatchesDesc.enumerable,
                    configurable: true
                });
            }

            const evalSpoofedMedia = (queryStr) => {
                if (typeof queryStr !== 'string') return null;
                const fullQ = nativeStrToLower.call(queryStr.trim());
                if (!fullQ) return null;
                const branches = nativeStrSplit.call(fullQ, ',');

                const parsePx = (v) => {
                    const n = parseFloat(v);
                    if (!Number.isFinite(n)) return null;
                    if (v.endsWith('em') || v.endsWith('rem')) return n * 16;
                    if (v.endsWith('pt')) return n * (96 / 72);
                    if (v.endsWith('pc')) return n * 16;
                    if (v.endsWith('in')) return n * 96;
                    if (v.endsWith('cm')) return n * (96 / 2.54);
                    if (v.endsWith('mm')) return n * (96 / 25.4);
                    if (v.endsWith('q')) return n * (96 / 101.6);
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
                    const parts = nativeStrSplit.call(v, '/');
                    if (parts.length === 2) {
                        const a = parseFloat(parts[0]);
                        const b = parseFloat(parts[1]);
                        return (a > 0 && b > 0) ? (a / b) : null;
                    }
                    const f = parseFloat(v);
                    return Number.isFinite(f) ? f : null;
                };
                const cmpRange = (actual, op, target, tol) => {
                    if (op === '=' || op === 'exact') return nativeAbs(actual - target) <= tol;
                    if (op === '>=' || op === 'min') return actual >= target - tol;
                    if (op === '<=' || op === 'max') return actual <= target + tol;
                    if (op === '>') return actual > target + tol;
                    if (op === '<') return actual < target - tol;
                    return null;
                };
                const flipOp = (op) => {
                    if (op === '<') return '>';
                    if (op === '>') return '<';
                    if (op === '<=') return '>=';
                    if (op === '>=') return '<=';
                    return op;
                };

                const splitTopLevelKw = (src, kw) => {
                    const out = [];
                    let depth = 0;
                    let start = 0;
                    const re = new RegExp('\\b' + kw + '\\b', 'gi');
                    for (let i = 0; i < src.length; i++) {
                        const ch = src[i];
                        if (ch === '(') depth++;
                        else if (ch === ')') depth = Math.max(0, depth - 1);
                    }
                    depth = 0;
                    let m;
                    let scanPos = 0;
                    while ((m = re.exec(src)) !== null) {
                        for (let i = scanPos; i < m.index; i++) {
                            if (src[i] === '(') depth++;
                            else if (src[i] === ')') depth = Math.max(0, depth - 1);
                        }
                        scanPos = m.index;
                        if (depth === 0) {
                            out.push(src.slice(start, m.index).trim());
                            start = m.index + m[0].length;
                        }
                    }
                    out.push(src.slice(start).trim());
                    return out.filter(Boolean);
                };

                const isBalancedOuterParens = (s) => {
                    if (!s || s[0] !== '(' || s[s.length - 1] !== ')') return false;
                    let d = 0;
                    for (let i = 0; i < s.length; i++) {
                        if (s[i] === '(') d++;
                        else if (s[i] === ')') {
                            d--;
                            if (d === 0 && i !== s.length - 1) return false;
                        }
                    }
                    return d === 0;
                };

                const evalSingleFeature = (inner, rawClause) => {
                    const spoofW = getSpoofScreenWidth(window);
                    const spoofH = getSpoofScreenHeight(window);
                    let feat = '';
                    let op = '';
                    let val = '';
                    let m = /^([a-z-]+)\s*:\s*(.+)$/.exec(inner);
                    if (m) {
                        feat = m[1].trim();
                        val = m[2].trim();
                        if (feat.startsWith('min-')) { op = 'min'; feat = feat.slice(4); }
                        else if (feat.startsWith('max-')) { op = 'max'; feat = feat.slice(4); }
                        else if (feat === '-webkit-min-device-pixel-ratio') { op = 'min'; feat = '-webkit-device-pixel-ratio'; }
                        else if (feat === '-webkit-max-device-pixel-ratio') { op = 'max'; feat = '-webkit-device-pixel-ratio'; }
                        else { op = 'exact'; }
                    } else if ((m = /^(.+?)\s*(<=|>=|<|>)\s*([a-z-]+)\s*(<=|>=|<|>)\s*(.+)$/.exec(inner))) {
                        const op1 = m[2];
                        const op2 = m[4];
                        const bothAsc = (op1 === '<' || op1 === '<=') && (op2 === '<' || op2 === '<=');
                        const bothDesc = (op1 === '>' || op1 === '>=') && (op2 === '>' || op2 === '>=');
                        if (!bothAsc && !bothDesc) return null;
                        const lClause = m[1].trim() + ' ' + op1 + ' ' + m[3].trim();
                        const rClause = m[3].trim() + ' ' + op2 + ' ' + m[5].trim();
                        const lr = evalSingleFeature(lClause, '(' + lClause + ')');
                        const rr = evalSingleFeature(rClause, '(' + rClause + ')');
                        if (!lr || !rr) return null;
                        return { matched: lr.matched && rr.matched, touched: lr.touched || rr.touched };
                    } else if ((m = /^([a-z-]+)\s*(<=|>=|<|>|=)\s*(.+)$/.exec(inner))) {
                        feat = m[1].trim(); op = m[2]; val = m[3].trim();
                    } else if ((m = /^(.+?)\s*(<=|>=|<|>|=)\s*([a-z-]+)$/.exec(inner))) {
                        feat = m[3].trim(); op = flipOp(m[2]); val = m[1].trim();
                    } else if (/^[a-z-]+$/.test(inner)) {
                        const single = origMatchMedia.call(window, rawClause);
                        return { matched: Boolean(single && single.matches), touched: false };
                    } else {
                        return null;
                    }

                    let res = null;
                    let touched = false;
                    if (feat === 'device-width') {
                        const px = parsePx(val);
                        if (px === null) return null;
                        res = cmpRange(spoofW, op, px, 0); touched = true;
                    } else if (feat === 'device-height') {
                        const px = parsePx(val);
                        if (px === null) return null;
                        res = cmpRange(spoofH, op, px, 0); touched = true;
                    } else if (feat === 'device-aspect-ratio') {
                        const r = parseRatio(val);
                        if (r === null) return null;
                        res = cmpRange(spoofW / spoofH, op, r, op === 'exact' || op === '=' ? 0.01 : 0.001); touched = true;
                    } else if (feat === 'resolution' || feat === '-webkit-device-pixel-ratio') {
                        const d = parseDpr(val);
                        if (d === null) return null;
                        res = cmpRange(1, op, d, 0.001); touched = true;
                    } else if (feat === 'color') {
                        const c = parseFloat(val);
                        if (!Number.isFinite(c)) return null;
                        res = cmpRange(8, op, c, 0); touched = true;
                    } else if (feat === 'orientation' && op === 'exact') {
                        if (val !== 'landscape' && val !== 'portrait') return null;
                        const isLandscape = (typeof window.innerWidth === 'number' && typeof window.innerHeight === 'number')
                            ? (window.innerWidth >= window.innerHeight) : true;
                        res = val === (isLandscape ? 'landscape' : 'portrait'); touched = true;
                    } else if ((feat === 'pointer' || feat === 'any-pointer') && op === 'exact') {
                        res = (val === 'fine'); touched = true;
                    } else if ((feat === 'hover' || feat === 'any-hover') && op === 'exact') {
                        res = (val === 'hover'); touched = true;
                    } else if (feat === 'prefers-color-scheme' && op === 'exact') {
                        res = (val === 'light'); touched = true;
                    } else if (feat === 'color-gamut' && op === 'exact') {
                        res = (val === 'srgb'); touched = true;
                    } else if (feat === 'prefers-reduced-motion' && op === 'exact') {
                        res = (val === 'no-preference'); touched = true;
                    } else if (feat === 'prefers-contrast' && op === 'exact') {
                        res = (val === 'no-preference'); touched = true;
                    } else if (feat === 'dynamic-range' && op === 'exact') {
                        res = (val === 'standard'); touched = true;
                    } else {
                        const single = origMatchMedia.call(window, rawClause);
                        res = Boolean(single && single.matches);
                    }
                    if (res === null) return null;
                    return { matched: res, touched };
                };

                const evalCond = (rawExpr) => {
                    const expr = rawExpr.trim();
                    if (!expr) return null;
                    const orParts = splitTopLevelKw(expr, 'or');
                    if (orParts.length > 1) {
                        let anyM = false;
                        let anyT = false;
                        for (let i = 0; i < orParts.length; i++) {
                            const r = evalCond(orParts[i]);
                            if (r === null) return null;
                            if (r.touched) anyT = true;
                            if (r.matched) anyM = true;
                        }
                        return { matched: anyM, touched: anyT };
                    }
                    const andParts = splitTopLevelKw(expr, 'and');
                    if (andParts.length > 1) {
                        let allM = true;
                        let anyT = false;
                        for (let i = 0; i < andParts.length; i++) {
                            const r = evalCond(andParts[i]);
                            if (r === null) return null;
                            if (r.touched) anyT = true;
                            if (!r.matched) allM = false;
                        }
                        return { matched: allM, touched: anyT };
                    }
                    if (/^not\s+/i.test(expr)) {
                        const r = evalCond(expr.slice(4));
                        if (r === null) return null;
                        return { matched: !r.matched, touched: r.touched };
                    }
                    if (isBalancedOuterParens(expr)) {
                        const inner = expr.slice(1, -1).trim();
                        if (!inner) return null;
                        if (inner.indexOf('(') !== -1 || /^not\s+/i.test(inner) || splitTopLevelKw(inner, 'or').length > 1 || splitTopLevelKw(inner, 'and').length > 1) {
                            return evalCond(inner);
                        }
                        return evalSingleFeature(inner, expr);
                    }
                    return null;
                };

                const evalBranch = (rawBranch) => {
                    let q = rawBranch.trim();
                    if (!q) return null;
                    let negated = false;
                    if (/^not\s+/i.test(q)) {
                        negated = true;
                        q = q.slice(4).trim();
                    } else if (/^only\s+/i.test(q)) {
                        q = q.slice(5).trim();
                    }
                    const typeMatch = /^(all|screen)(?:\s+and\s+([\s\S]+))?$/i.exec(q);
                    if (typeMatch) {
                        if (!typeMatch[2]) {
                            return { matched: !negated, touched: false };
                        }
                        q = typeMatch[2].trim();
                    } else if (/^[a-z-]+(?:\s|$)/i.test(q) && !/^not\s+/i.test(q)) {
                        return null;
                    }
                    const cond = evalCond(q);
                    if (cond === null) return null;
                    return { matched: negated ? !cond.matched : cond.matched, touched: cond.touched };
                };

                let anyMatch = false;
                let anyTouched = false;
                for (let i = 0; i < branches.length; i++) {
                    const br = evalBranch(branches[i]);
                    if (br === null) return null;
                    if (br.touched) anyTouched = true;
                    if (br.matched) anyMatch = true;
                }
                return anyTouched ? anyMatch : null;
            };

            const hookedMatchMedia = function(query) {
                const mql = origMatchMedia.apply(this, arguments);
                try {
                    const overrideMatch = evalSpoofedMedia(query);
                    if (overrideMatch !== null && mql && typeof mql === 'object') {
                        if (mqlOverrides) {
                            mqlOverrides.set(mql, overrideMatch);
                        } else {
                            nativeDefineProperty(mql, 'matches', {
                                get: registerNative(function() { return overrideMatch; }, 'get matches'),
                                configurable: true,
                                enumerable: true
                            });
                        }
                    }
                } catch (_) {}
                return mql;
            };
            window.matchMedia = registerNative(hookedMatchMedia, 'matchMedia', origMatchMedia);
        }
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

