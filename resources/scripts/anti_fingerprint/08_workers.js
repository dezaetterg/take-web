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
                const DOMAIN_SEED = ${getDomainSeed() >>> 0};
                const HW_CONCURRENCY = ${Number(TARGET_HW_CONCURRENCY)};
                const TIMER_MS = ${TIMER_RESOLUTION_MS};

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

                ${tzOffsetMinutes.toString()}
                ${utcWall.toString()}
                ${installDateAndIntlSpoof.toString()}
                installDateAndIntlSpoof(typeof self !== 'undefined' ? self : globalThis, ${JSON.stringify(SPOOFED_TIMEZONE)}, ${JSON.stringify(SAFE_DEFAULT_LOCALE)}, null);

                if (typeof Performance !== 'undefined' && Performance.prototype && Performance.prototype.now) {
                    const origPerfNow = Performance.prototype.now;
                    Performance.prototype.now = function() {
                        return nativeFloor(origPerfNow.call(this) / TIMER_MS) * TIMER_MS;
                    };
                }

                ${createPrng.toString()}
                ${applyRgbaPixelNoise.toString()}
                ${spoofWebGLParameter.toString()}
                ${isBlockedWebGLExtension.toString()}

                const hookWorkerWebGL = function(proto, isWebGL2) {
                    if (!proto) return;
                    const workerVendor = 'Apple Inc.';
                    const workerRenderer = 'Apple GPU';
                    const ctxEnabledExts = new WeakMap();
                    const emptyExtSet = new Set();
                    if (proto.getParameter) {
                        const origGetParam = proto.getParameter;
                        proto.getParameter = function(pname) {
                            if (arguments.length === 0) return origGetParam.apply(this, arguments);
                            origGetParam.call(this, 0x1F00);
                            const exts = ctxEnabledExts.get(this) || emptyExtSet;
                            const spoofed = spoofWebGLParameter(pname, workerVendor, workerRenderer, isWebGL2, exts);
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
                                rangeMin: { value: rMin, enumerable: false, configurable: true },
                                rangeMax: { value: rMax, enumerable: false, configurable: true },
                                precision: { value: prec, enumerable: false, configurable: true }
                            });
                            return wrapped;
                        };
                    }
                    if (proto.readPixels) {
                        const origReadPixels = proto.readPixels;
                        proto.readPixels = function(x, y, width, height, format, type, pixels) {
                            origReadPixels.apply(this, arguments);
                            try {
                                const isByteBuffer = (pixels instanceof Uint8Array) || (pixels instanceof Uint8ClampedArray);
                                const isTiny = (this.drawingBufferWidth <= 4 && this.drawingBufferHeight <= 4);
                                if (isByteBuffer && pixels.length >= 4 && !isTiny) {
                                    const seed = (DOMAIN_SEED ^ nativeImul(x | 0, 19) ^ nativeImul(y | 0, 43) ^ nativeImul(width | 0, 109) ^ nativeImul(height | 0, 307)) >>> 0;
                                    if (format === 0x1908) {
                                        applyRgbaPixelNoise(pixels, seed);
                                    } else {
                                        const prng = createPrng(seed);
                                        const cnt = nativeMin(256, nativeMax(1, nativeFloor(pixels.length / 4)));
                                        for (let k = 0; k < cnt; k++) {
                                            const idx = nativeFloor(prng() * pixels.length);
                                            pixels[idx] = nativeMax(0, nativeMin(255, pixels[idx] + (prng() < 0.5 ? 1 : -1)));
                                        }
                                    }
                                }
                            } catch (_) {}
                        };
                    }
                };
                if (typeof WebGLRenderingContext !== 'undefined') hookWorkerWebGL(WebGLRenderingContext.prototype, false);
                if (typeof WebGL2RenderingContext !== 'undefined') hookWorkerWebGL(WebGL2RenderingContext.prototype, true);

                if (typeof OffscreenCanvasRenderingContext2D !== 'undefined') {
                    const origOffGetImg = OffscreenCanvasRenderingContext2D.prototype.getImageData;
                    const origOffPutImg = OffscreenCanvasRenderingContext2D.prototype.putImageData;
                    OffscreenCanvasRenderingContext2D.prototype.getImageData = function(sx, sy, sw, sh) {
                        const res = origOffGetImg.apply(this, arguments);
                        try {
                            const d = res && res.data;
                            if (d && d.length >= 4 && (sw > 4 || sh > 4)) {
                                const seed = (DOMAIN_SEED ^ nativeImul(sx | 0, 17) ^ nativeImul(sy | 0, 37) ^ nativeImul(sw | 0, 131) ^ nativeImul(sh | 0, 7919)) >>> 0;
                                applyRgbaPixelNoise(d, seed);
                            }
                        } catch (_) {}
                        return res;
                    };
                    if (typeof OffscreenCanvas !== 'undefined' && OffscreenCanvas.prototype.convertToBlob) {
                        const origConvToBlob = OffscreenCanvas.prototype.convertToBlob;
                        OffscreenCanvas.prototype.convertToBlob = function() {
                            try {
                                if (this.width > 4 && this.height > 4) {
                                    const clone = new OffscreenCanvas(this.width, this.height);
                                    const cctx = clone.getContext('2d');
                                    if (cctx) {
                                        cctx.drawImage(this, 0, 0);
                                        const img = origOffGetImg.call(cctx, 0, 0, clone.width, clone.height);
                                        if (img && img.data && img.data.length >= 4) {
                                            const seed = (DOMAIN_SEED ^ (clone.width * 131) ^ (clone.height * 7919)) >>> 0;
                                            applyRgbaPixelNoise(img.data, seed);
                                            origOffPutImg.call(cctx, img, 0, 0);
                                            return origConvToBlob.apply(clone, arguments);
                                        }
                                    }
                                }
                            } catch (_) {}
                            return origConvToBlob.apply(this, arguments);
                        };
                    }
                }

                if (typeof self !== 'undefined' && typeof self.Worker === 'function') {
                    if (DEPTH >= 8) {
                        self.Worker = function() {
                            throw new DOMException('Worker nesting limit exceeded', 'SecurityError');
                        };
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
                            if (!(this instanceof NestedWrapper)) {
                                return new NestedWrapper(scriptURL, options);
                            }
                            const target = new.target || NestedWrapper;
                            const uStr = typeof scriptURL === 'string'
                                ? scriptURL
                                : (OrigURL && scriptURL instanceof OrigURL ? scriptURL.href : (scriptURL != null ? String(scriptURL) : ''));
                            if (!uStr || childInternalBlobs.has(uStr)) {
                                return nativeReflectConstruct(OrigNestedWorker, [scriptURL, options], target);
                            }
                            const isData = /^data:/i.test(uStr);
                            const isBlob = /^blob:/i.test(uStr);
                            const isMod = Boolean(options && options.type === 'module');
                            let childAbs = null;
                            let childBase = BASE_HREF;
                            if (!isData) {
                                try {
                                    childAbs = new OrigURL(uStr, BASE_HREF).href;
                                    const baseOrigin = new OrigURL(BASE_HREF).origin;
                                    const childOrigin = isBlob ? baseOrigin : new OrigURL(childAbs).origin;
                                    if (childOrigin !== baseOrigin) {
                                        return nativeReflectConstruct(OrigNestedWorker, [scriptURL, options], target);
                                    }
                                    if (!isBlob) childBase = childAbs;
                                } catch (_) {
                                    return nativeReflectConstruct(OrigNestedWorker, [scriptURL, options], target);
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
                                        return nativeReflectConstruct(OrigNestedWorker, [scriptURL, options], target);
                                    }
                                    if (isMod) {
                                        innerModBlob = origCreateObjUrl(new OrigBlob([rawCode], { type: 'application/javascript' }));
                                        childBootstrap = childPrelude + '(function(){const _p=[];const _eh=function(e){_p.push(e);};self.addEventListener("message",_eh);import(' + JSON.stringify(innerModBlob) + ').then(function(){self.removeEventListener("message",_eh);if(typeof self.onmessage==="function"){for(let i=0;i<_p.length;i++){try{self.onmessage(_p[i]);}catch(_){}}}});})();\\n';
                                    } else {
                                        childBootstrap = childPrelude + '\\n' + rawCode + '\\n';
                                    }
                                } else if (isMod) {
                                    childBootstrap = childPrelude + '(function(){const _p=[];const _eh=function(e){_p.push(e);};self.addEventListener("message",_eh);import(' + JSON.stringify(childAbs) + ').then(function(){self.removeEventListener("message",_eh);if(typeof self.onmessage==="function"){for(let i=0;i<_p.length;i++){try{self.onmessage(_p[i]);}catch(_){}}}});})();\\n';
                                } else {
                                    childBootstrap = childPrelude + 'importScripts(' + JSON.stringify(childAbs) + ');\\n';
                                }
                                createdBlob = origCreateObjUrl(new OrigBlob([childBootstrap], { type: 'application/javascript' }));
                                childInternalBlobs.add(createdBlob);
                                const inst = nativeReflectConstruct(OrigNestedWorker, [createdBlob, options], target);
                                setTimeout(function() {
                                    childInternalBlobs.delete(createdBlob);
                                    try { origRevokeObjUrl(createdBlob); } catch (_) {}
                                    if (innerModBlob) { try { origRevokeObjUrl(innerModBlob); } catch (_) {} }
                                }, 5000);
                                return inst;
                            } catch (_) {
                                if (createdBlob) {
                                    childInternalBlobs.delete(createdBlob);
                                    try { origRevokeObjUrl(createdBlob); } catch (_) {}
                                }
                                if (innerModBlob) { try { origRevokeObjUrl(innerModBlob); } catch (_) {} }
                                return nativeReflectConstruct(OrigNestedWorker, [scriptURL, options], target);
                            }
                        };
                        try {
                            Object.defineProperty(NestedWrapper, 'prototype', {
                                value: OrigNestedWorker.prototype,
                                writable: false,
                                enumerable: false,
                                configurable: false
                            });
                            Object.setPrototypeOf(NestedWrapper, OrigNestedWorker);
                            Object.defineProperty(NestedWrapper, 'name', { value: 'Worker', configurable: true });
                        } catch (_) {}
                        self.Worker = NestedWrapper;
                    }
                }
            } catch (_) {}
        })(typeof __takeBaseHref === 'string' ? __takeBaseHref : ${JSON.stringify(workerBaseHref)}, 0);\n`;

        let cspBlocksBlobWorkers = false;
        try {
            if (typeof document !== 'undefined' && document && document.addEventListener) {
                document.addEventListener('securitypolicyviolation', (ev) => {
                    try {
                        if (ev && ev.isTrusted && (ev.effectiveDirective === 'worker-src' || ev.effectiveDirective === 'script-src')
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
                    : (NativeURL && scriptURL instanceof NativeURL ? scriptURL.href : (scriptURL != null ? String(scriptURL) : ''));
                const isDataUrl = /^data:/i.test(urlStr);
                let resolvedAbs = null;
                try {
                    if (!isDataUrl && urlStr.length > 0 && typeof window.location === 'object' && window.location.href && NativeURL) {
                        resolvedAbs = new NativeURL(urlStr, window.location.href);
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
                    return nativeReflectConstruct(OrigClass, [scriptURL, options], target);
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
                            return nativeReflectConstruct(OrigClass, [scriptURL, options], target);
                        }
                        const prefix = 'var __takeBaseHref = ' + JSON.stringify(workerBaseHref) + ';\n' + workerPrelude;
                        if (isModule) {
                            innerModuleBlobUrl = nativeCreateObjectURL(new NativeBlob([rawCode], { type: 'application/javascript' }));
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
                    const blob = new NativeBlob([bootstrap], { type: 'application/javascript' });
                    workerUrl = nativeCreateObjectURL(blob);
                    createdBlobUrl = workerUrl;
                    internalWorkerBlobUrls.add(createdBlobUrl);
                } catch (_) {
                    if (innerModuleBlobUrl) { try { nativeRevokeObjectURL(innerModuleBlobUrl); } catch (_) {} }
                    return nativeReflectConstruct(OrigClass, [scriptURL, options], target);
                }

                try {
                    const instance = nativeReflectConstruct(OrigClass, [workerUrl, options], target);
                    if (createdBlobUrl) {
                        nativeSetTimeout(() => {
                            internalWorkerBlobUrls.delete(createdBlobUrl);
                            try { nativeRevokeObjectURL(createdBlobUrl); } catch (_) {}
                            if (innerModuleBlobUrl) { try { nativeRevokeObjectURL(innerModuleBlobUrl); } catch (_) {} }
                        }, 5000);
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
                    return instance;
                } catch (err) {
                    if (createdBlobUrl) {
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
                    cspBlocksBlobWorkers = true;
                    return nativeReflectConstruct(OrigClass, [scriptURL, options], target);
                }
            };
            try {
                nativeDefineProperty(Wrapper, 'prototype', {
                    value: OrigClass.prototype,
                    writable: false,
                    enumerable: false,
                    configurable: false
                });
                Object.setPrototypeOf(Wrapper, OrigClass);
                nativeDefineProperty(Wrapper, 'name', { value: className, configurable: true });
                const origLen = typeof OrigClass.length === 'number' ? OrigClass.length : 1;
                nativeDefineProperty(Wrapper, 'length', { value: origLen, configurable: true });
            } catch (_) {}
            overriddenFns.set(Wrapper, formatNativeFn(className));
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
