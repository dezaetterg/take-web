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
