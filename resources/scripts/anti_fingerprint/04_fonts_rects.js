    // --- 5. Font Enumeration Shield ---
    // Balanced constrains FontFaceSet.check to core Linux/web-safe families with zero layout overhead;
    // Strict applies Linux/web-safe allowlisting and blocks layout/canvas/CSS local font probing.
    if (typeof window !== 'undefined' && 'queryLocalFonts' in window) {
        const hookedQueryLocalFonts = function() {
            recordDefense('fonts', 1);
            return Promise.resolve([]);
        };
        window.queryLocalFonts = registerNative(hookedQueryLocalFonts, 'queryLocalFonts');
    }

    const GENERIC_FONT_FAMILIES = new Set([
        'sans-serif', 'serif', 'monospace', 'cursive', 'fantasy', 'system-ui',
        'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded', 'emoji', 'math', 'fangsong'
    ]);

    function extractCheckedFontFamilies(fontSpec) {
        if (typeof fontSpec !== 'string') return [];
        const match = fontSpec.match(/^\s*(?:[\w-]+\s+)*[\d.]+(?:px|pt|em|rem|ex|ch|vw|vh|vmin|vmax|%)(?:\s*\/\s*[\d.]+(?:px|pt|em|rem|%)?)?\s+(.+)$/i);
        const rawList = match ? match[1] : fontSpec;
        return rawList
            .split(',')
            .map(part => part.trim().replace(/^['"]|['"]$/g, '').toLowerCase())
            .filter(Boolean);
    }

    const fontSetCache = new WeakMap();
    let fontSetEpoch = 0;
    let bumpComputedFontEpoch = null;

    function getLoadedFontFamilies(fontSet) {
        const target = fontSet || (typeof document !== 'undefined' && document.fonts ? document.fonts : null);
        if (!target || typeof target.forEach !== 'function') return new Set();
        const curSize = typeof target.size === 'number' ? target.size : -1;
        let cached = fontSetCache.get(target);
        if (cached && !cached.dirty && cached.size === curSize) {
            return cached.loaded;
        }
        const loaded = new Set();
        try {
            target.forEach(face => {
                if (face && face.family) {
                    loaded.add(String(face.family).trim().replace(/^['"]|['"]$/g, '').toLowerCase());
                }
            });
        } catch (_) {}
        if (!cached) {
            cached = { size: curSize, dirty: false, loaded };
            fontSetCache.set(target, cached);
            if (typeof target.addEventListener === 'function') {
                const markDirty = () => {
                    cached.dirty = true;
                    fontSetEpoch++;
                    if (typeof bumpComputedFontEpoch === 'function') {
                        bumpComputedFontEpoch();
                    }
                };
                try {
                    target.addEventListener('loadingdone', markDirty);
                    target.addEventListener('loadingerror', markDirty);
                } catch (_) {}
            }
        } else {
            cached.size = curSize;
            cached.dirty = false;
            cached.loaded = loaded;
            fontSetEpoch++;
        }
        return loaded;
    }

    const ALLOWED_LINUX_FONTS = new Set([
        'liberation sans', 'liberation serif', 'liberation mono',
        'dejavu sans', 'dejavu serif', 'dejavu sans mono',
        'noto color emoji',
        'arial', 'helvetica', 'times', 'times new roman',
        'courier', 'courier new',
        'sans-serif', 'serif', 'monospace', 'system-ui',
        'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded', 'emoji', 'math', 'fangsong'
    ]);
    const ALLOWED_STRICT_FONTS = new Set([
        'arial', 'times new roman', 'courier new',
        '-webkit-standard', '-webkit-body', '-webkit-pictograph',
        'sans-serif', 'serif', 'monospace', 'cursive', 'fantasy', 'system-ui',
        'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded', 'emoji', 'math', 'fangsong'
    ]);

    let sanitizeRectTarget = (_owner, readFn) => readFn();

    if (STRICT_FP_MODE) {
        const blockedLocalFontFamilies = new Set();
        const normalizeLocalFontName = (raw) => String(raw || '').trim().replace(/^['"]|['"]$/g, '').toLowerCase();
        const FORBIDDEN_FONTS = new Set([
            'bookman old style', 'bookman', 'urw bookman',
            'century', 'century schoolbook', 'century gothic', 'c059',
            'palatino', 'palatino linotype', 'p052', 'z003', 'urw gothic',
            'bitstream vera sans mono', 'bitstream vera sans', 'bitstream vera serif',
            'apple color emoji', 'sf pro', 'sf pro text', 'sf pro display',
            'helvetica neue', 'lucida grande', 'monaco', 'menlo',
            'consolas', 'segoe ui', 'calibri', 'cambria',
            'georgia', 'verdana', 'tahoma', 'trebuchet ms', 'comic sans ms', 'impact',
            'droidsans', 'droid serif', 'freesans', 'freemono', 'freeserif', 'ubuntu'
        ]);

        const isAllowedStrictFont = (fam, loadedSet) => {
            if (!fam) return false;
            if (FORBIDDEN_FONTS.has(fam) || blockedLocalFontFamilies.has(fam)) return false;
            if (ALLOWED_STRICT_FONTS.has(fam)) return true;
            return loadedSet ? loadedSet.has(fam) : false;
        };

        const hasDisallowedFont = (fontStr, loadedSet) => {
            const loaded = loadedSet || getLoadedFontFamilies();
            const families = extractCheckedFontFamilies(fontStr);
            if (families.length === 0) return false;
            return families.some(f => !isAllowedStrictFont(f, loaded));
        };

        const sanitizeFontFamilyList = (rawList, loadedSet) => {
            if (typeof rawList !== 'string') return rawList;
            const loaded = loadedSet || getLoadedFontFamilies();
            const kept = [];
            for (const part of rawList.split(',')) {
                const trimmed = part.trim();
                const cleaned = trimmed.replace(/^['"]|['"]$/g, '').toLowerCase();
                if (cleaned && isAllowedStrictFont(cleaned, loaded)) {
                    kept.push(trimmed);
                }
            }
            if (kept.length > 0) return kept.join(', ');
            // Always collapse unknown font probes to uniform default without guessing mono/serif
            return 'sans-serif';
        };

        const sanitizeFontString = (fontStr) => {
            if (typeof fontStr !== 'string') return fontStr;
            const loaded = getLoadedFontFamilies();
            const match = fontStr.match(/^(\s*(?:[\w-]+\s+)*[\d.]+(?:px|pt|em|rem|ex|ch|vw|vh|vmin|vmax|%)(?:\s*\/\s*[\d.]+(?:px|pt|em|rem|%)?)?\s+)(.+)$/i);
            if (match) {
                return match[1] + sanitizeFontFamilyList(match[2], loaded);
            }
            return sanitizeFontFamilyList(fontStr, loaded);
        };

        const stripLocalFromFontFaceCss = (cssText) => {
            if (typeof cssText !== 'string' || !/font-face/i.test(cssText) || !/local\s*\(/i.test(cssText)) {
                return { changed: false, cssText };
            }
            let changed = false;
            const replaced = cssText.replace(/@font-face\s*\{([^}]*)\}/gi, (full, body) => {
                if (!/local\s*\(/i.test(body)) return full;
                const srcMatch = /(^|[;\s])src\s*:\s*([^;}]+)/i.exec(body);
                if (!srcMatch || !/local\s*\(/i.test(srcMatch[2])) return full;
                const origSrc = srcMatch[2];
                const hasUrl = /\burl\s*\(/i.test(origSrc);
                if (!hasUrl) {
                    const famMatch = /(^|[;\s])font-family\s*:\s*([^;}]+)/i.exec(body);
                    if (famMatch) {
                        const fam = normalizeLocalFontName(famMatch[2]);
                        if (fam) blockedLocalFontFamilies.add(fam);
                    }
                }
                const nextBody = body.replace(/(^|[;\s])(src\s*:\s*)([^;}]+)/i, (_m, pre, key, val) => {
                    return pre + key + val.replace(/local\s*\([^)]*\)/gi, 'url("data:,")');
                });
                changed = true;
                return '@font-face{' + nextBody + '}';
            });
            return { changed, cssText: replaced };
        };

        const sanitizeCssText = (cssText) => {
            if (typeof cssText !== 'string') return { changed: false, cssText };
            const ffRes = stripLocalFromFontFaceCss(cssText);
            let changed = ffRes.changed;
            const replaced = ffRes.cssText.replace(/(^|[;\s{])(font-family|font)\s*:\s*([^;!}]+)(!important)?/gi, (full, prefix, prop, val, imp) => {
                if (hasDisallowedFont(val)) {
                    changed = true;
                    return `${prefix}${prop}: ${sanitizeFontString(val)}${imp || ''}`;
                }
                return full;
            });
            return { changed, cssText: replaced };
        };

        // Capture native CSS setters BEFORE wrapping CSSStyleDeclaration so layout measurement
        // hooks can swap inline fonts cleanly without recursion or leaving dirty DOM state.
        let nativeSetProperty = null;
        let nativeRemoveProperty = null;
        let nativeSetFontFamily = null;
        let nativeSetFont = null;
        if (typeof CSSStyleDeclaration !== 'undefined' && CSSStyleDeclaration.prototype) {
            const styleProto = CSSStyleDeclaration.prototype;
            nativeSetProperty = styleProto.setProperty || null;
            nativeRemoveProperty = styleProto.removeProperty || null;
            const ffDesc = Object.getOwnPropertyDescriptor(styleProto, 'fontFamily');
            nativeSetFontFamily = (ffDesc && ffDesc.set)
                ? ffDesc.set
                : (nativeSetProperty ? function(v) { nativeSetProperty.call(this, 'font-family', v); } : null);
            const fDesc = Object.getOwnPropertyDescriptor(styleProto, 'font');
            nativeSetFont = (fDesc && fDesc.set)
                ? fDesc.set
                : (nativeSetProperty ? function(v) { nativeSetProperty.call(this, 'font', v); } : null);

            if (nativeSetProperty) {
                const hookedSetProperty = function(prop, val, priority) {
                    bumpComputedFontEpoch();
                    try {
                        if (typeof prop === 'string' && typeof val === 'string' && prop.length >= 4 && /font/i.test(prop)) {
                            const pLower = prop.trim().toLowerCase();
                            if ((pLower === 'font-family' || pLower === 'font') && hasDisallowedFont(val)) {
                                recordDefense('fonts', 1);
                                return nativeSetProperty.call(this, prop, sanitizeFontString(val), priority);
                            }
                        }
                    } catch (_) {}
                    return arguments.length <= 3
                        ? nativeSetProperty.call(this, prop, val, priority)
                        : nativeSetProperty.apply(this, arguments);
                };
                styleProto.setProperty = registerNative(hookedSetProperty, 'setProperty', nativeSetProperty);
            }
            if (nativeRemoveProperty) {
                styleProto.removeProperty = registerNative(function() {
                    bumpComputedFontEpoch();
                    return nativeRemoveProperty.apply(this, arguments);
                }, 'removeProperty', nativeRemoveProperty);
            }

            const hookStyleFontProp = (propName, desc) => {
                if (!desc || !desc.set || !desc.configurable) return;
                const origSet = desc.set;
                const hookedSet = function(val) {
                    bumpComputedFontEpoch();
                    try {
                        if (typeof val === 'string' && hasDisallowedFont(val)) {
                            recordDefense('fonts', 1);
                            return origSet.call(this, sanitizeFontString(val));
                        }
                    } catch (_) {}
                    return origSet.call(this, val);
                };
                try {
                    nativeDefineProperty(styleProto, propName, {
                        get: desc.get,
                        set: registerNative(hookedSet, 'set ' + propName, origSet),
                        enumerable: desc.enumerable,
                        configurable: true,
                    });
                } catch (_) {}
            };
            hookStyleFontProp('fontFamily', ffDesc);
            hookStyleFontProp('font', fDesc);

            const cssTextDesc = Object.getOwnPropertyDescriptor(styleProto, 'cssText');
            if (cssTextDesc && cssTextDesc.set && cssTextDesc.configurable) {
                const origCssTextSet = cssTextDesc.set;
                const hookedCssTextSet = function(val) {
                    bumpComputedFontEpoch();
                    try {
                        if (typeof val === 'string' && /font/i.test(val)) {
                            const res = sanitizeCssText(val);
                            if (res.changed) {
                                recordDefense('fonts', 1);
                                return origCssTextSet.call(this, res.cssText);
                            }
                        }
                    } catch (_) {}
                    return origCssTextSet.call(this, val);
                };
                try {
                    nativeDefineProperty(styleProto, 'cssText', {
                        get: cssTextDesc.get,
                        set: registerNative(hookedCssTextSet, 'set cssText', origCssTextSet),
                        enumerable: cssTextDesc.enumerable,
                        configurable: true,
                    });
                } catch (_) {}
            }
        }

        const cleanComputedFontCache = new WeakMap();
        let computedFontEpoch = 0;
        bumpComputedFontEpoch = () => { computedFontEpoch++; };
        const invalidationPatchedProtos = new WeakSet();
        const datasetProxyCache = new WeakMap();
        const nativeReflectSet = Reflect.set;
        const nativeReflectDelete = Reflect.deleteProperty;

        const installFontInvalidationHooks = (w) => {
            if (!w) return;
            try {
                if (w.StyleSheet && w.StyleSheet.prototype && !invalidationPatchedProtos.has(w.StyleSheet.prototype)) {
                    const ssProto = w.StyleSheet.prototype;
                    invalidationPatchedProtos.add(ssProto);
                    const disabledDesc = nativeGetOwnPropertyDescriptor(ssProto, 'disabled');
                    if (disabledDesc && disabledDesc.set && disabledDesc.configurable) {
                        const origDisabledSet = disabledDesc.set;
                        nativeDefineProperty(ssProto, 'disabled', {
                            get: disabledDesc.get,
                            set: registerNative(function(v) {
                                bumpComputedFontEpoch();
                                return origDisabledSet.call(this, v);
                            }, 'set disabled', origDisabledSet),
                            enumerable: disabledDesc.enumerable,
                            configurable: true,
                        });
                    }
                }
            } catch (_) {}

            try {
                if (w.Document && w.Document.prototype && !invalidationPatchedProtos.has(w.Document.prototype)) {
                    const docProto = w.Document.prototype;
                    invalidationPatchedProtos.add(docProto);
                    const adoptedDesc = nativeGetOwnPropertyDescriptor(docProto, 'adoptedStyleSheets');
                    if (adoptedDesc && adoptedDesc.set && adoptedDesc.configurable) {
                        const origAdoptedSet = adoptedDesc.set;
                        nativeDefineProperty(docProto, 'adoptedStyleSheets', {
                            get: adoptedDesc.get,
                            set: registerNative(function(v) {
                                bumpComputedFontEpoch();
                                return origAdoptedSet.call(this, v);
                            }, 'set adoptedStyleSheets', origAdoptedSet),
                            enumerable: adoptedDesc.enumerable,
                            configurable: true,
                        });
                    }
                }
            } catch (_) {}

            try {
                if (w.CSSStyleSheet && w.CSSStyleSheet.prototype && !invalidationPatchedProtos.has(w.CSSStyleSheet.prototype)) {
                    const sheetProto = w.CSSStyleSheet.prototype;
                    invalidationPatchedProtos.add(sheetProto);
                    for (const methodName of ['insertRule', 'deleteRule', 'replace', 'replaceSync']) {
                        if (typeof sheetProto[methodName] === 'function') {
                            const origMethod = sheetProto[methodName];
                            sheetProto[methodName] = registerNative(function() {
                                bumpComputedFontEpoch();
                                if (methodName === 'insertRule' || methodName === 'replace' || methodName === 'replaceSync') {
                                    try {
                                        if (arguments.length > 0 && typeof arguments[0] === 'string' && /@font-face/i.test(arguments[0]) && /local\s*\(/i.test(arguments[0])) {
                                            const ffRes = stripLocalFromFontFaceCss(arguments[0]);
                                            if (ffRes.changed) {
                                                recordDefense('fonts', 1);
                                                const args = Array.prototype.slice.call(arguments);
                                                args[0] = ffRes.cssText;
                                                return origMethod.apply(this, args);
                                            }
                                        }
                                    } catch (_) {}
                                }
                                return origMethod.apply(this, arguments);
                            }, methodName, origMethod);
                        }
                    }
                }
            } catch (_) {}

            try {
                if (w.DOMTokenList && w.DOMTokenList.prototype && !invalidationPatchedProtos.has(w.DOMTokenList.prototype)) {
                    const dtlProto = w.DOMTokenList.prototype;
                    invalidationPatchedProtos.add(dtlProto);
                    for (const methodName of ['add', 'remove', 'toggle', 'replace']) {
                        if (typeof dtlProto[methodName] === 'function') {
                            const origMethod = dtlProto[methodName];
                            dtlProto[methodName] = registerNative(function() {
                                bumpComputedFontEpoch();
                                return origMethod.apply(this, arguments);
                            }, methodName, origMethod);
                        }
                    }
                    const valDesc = nativeGetOwnPropertyDescriptor(dtlProto, 'value');
                    if (valDesc && valDesc.set && valDesc.configurable) {
                        const origValSet = valDesc.set;
                        nativeDefineProperty(dtlProto, 'value', {
                            get: valDesc.get,
                            set: registerNative(function(v) {
                                bumpComputedFontEpoch();
                                return origValSet.call(this, v);
                            }, 'set value', origValSet),
                            enumerable: valDesc.enumerable,
                            configurable: true,
                        });
                    }
                }
            } catch (_) {}

            try {
                if (w.Element && w.Element.prototype && !invalidationPatchedProtos.has(w.Element.prototype)) {
                    const elProto = w.Element.prototype;
                    invalidationPatchedProtos.add(elProto);
                    if (typeof elProto.setAttribute === 'function') {
                        const origSetAttr = elProto.setAttribute;
                        elProto.setAttribute = registerNative(function(name, value) {
                            bumpComputedFontEpoch();
                            try {
                                if (typeof name === 'string') {
                                    const lname = name === 'style' ? name : name.toLowerCase();
                                    if (lname === 'style' && typeof value === 'string' && /font/i.test(value)) {
                                        const res = sanitizeCssText(value);
                                        if (res.changed) {
                                            recordDefense('fonts', 1);
                                            return origSetAttr.call(this, name, res.cssText);
                                        }
                                    }
                                }
                            } catch (_) {}
                            return arguments.length === 2
                                ? origSetAttr.call(this, name, value)
                                : origSetAttr.apply(this, arguments);
                        }, 'setAttribute', origSetAttr);
                    }
                    for (const attrMethod of ['removeAttribute', 'setAttributeNS', 'removeAttributeNS', 'toggleAttribute', 'setAttributeNode', 'setAttributeNodeNS', 'removeAttributeNode', 'append', 'prepend', 'after', 'before', 'replaceWith', 'replaceChildren', 'insertAdjacentHTML', 'insertAdjacentElement', 'insertAdjacentText']) {
                        if (typeof elProto[attrMethod] === 'function') {
                            const origMethod = elProto[attrMethod];
                            elProto[attrMethod] = registerNative(function() {
                                bumpComputedFontEpoch();
                                return origMethod.apply(this, arguments);
                            }, attrMethod, origMethod);
                        }
                    }
                    for (const elProp of ['className', 'id', 'innerHTML', 'outerHTML']) {
                        const desc = nativeGetOwnPropertyDescriptor(elProto, elProp);
                        if (desc && desc.set && desc.configurable) {
                            const origSet = desc.set;
                            nativeDefineProperty(elProto, elProp, {
                                get: desc.get,
                                set: registerNative(function(v) {
                                    bumpComputedFontEpoch();
                                    if ((elProp === 'innerHTML' || elProp === 'outerHTML') && this && this.tagName === 'STYLE' && typeof v === 'string' && /@font-face/i.test(v) && /local\s*\(/i.test(v)) {
                                        const ffRes = stripLocalFromFontFaceCss(v);
                                        if (ffRes.changed) {
                                            recordDefense('fonts', 1);
                                            return origSet.call(this, ffRes.cssText);
                                        }
                                    }
                                    return origSet.call(this, v);
                                }, 'set ' + elProp, origSet),
                                enumerable: desc.enumerable,
                                configurable: true,
                            });
                        }
                    }
                }
            } catch (_) {}

            for (const ElemCtor of [w.HTMLElement, w.SVGElement]) {
                try {
                    const elemProto = ElemCtor && ElemCtor.prototype;
                    if (!elemProto || invalidationPatchedProtos.has(elemProto)) continue;
                    invalidationPatchedProtos.add(elemProto);
                    const dsDesc = nativeGetOwnPropertyDescriptor(elemProto, 'dataset');
                    if (dsDesc && dsDesc.get && dsDesc.configurable) {
                        const origDsGet = dsDesc.get;
                        nativeDefineProperty(elemProto, 'dataset', {
                            get: registerNative(function() {
                                const rawDs = origDsGet.call(this);
                                if (!rawDs || (typeof rawDs !== 'object' && typeof rawDs !== 'function')) {
                                    return rawDs;
                                }
                                let wrapped = datasetProxyCache.get(rawDs);
                                if (!wrapped) {
                                    wrapped = new Proxy(rawDs, {
                                        set(target, prop, value) {
                                            bumpComputedFontEpoch();
                                            return nativeReflectSet(target, prop, value, target);
                                        },
                                        deleteProperty(target, prop) {
                                            bumpComputedFontEpoch();
                                            return nativeReflectDelete(target, prop);
                                        }
                                    });
                                    datasetProxyCache.set(rawDs, wrapped);
                                }
                                return wrapped;
                            }, 'get dataset', origDsGet),
                            enumerable: dsDesc.enumerable,
                            configurable: true,
                        });
                    }
                } catch (_) {}
            }

            try {
                if (w.Node && w.Node.prototype && !invalidationPatchedProtos.has(w.Node.prototype)) {
                    const nodeProto = w.Node.prototype;
                    invalidationPatchedProtos.add(nodeProto);
                    for (const domMethod of ['appendChild', 'insertBefore', 'replaceChild', 'removeChild']) {
                        if (typeof nodeProto[domMethod] === 'function') {
                            const origDomMethod = nodeProto[domMethod];
                            nodeProto[domMethod] = registerNative(function(node) {
                                if (node && (node.nodeType === 1 || (this && this.tagName === 'STYLE'))) {
                                    bumpComputedFontEpoch();
                                }
                                return origDomMethod.apply(this, arguments);
                            }, domMethod, origDomMethod);
                        }
                    }
                    const tcDesc = nativeGetOwnPropertyDescriptor(nodeProto, 'textContent');
                    if (tcDesc && tcDesc.set && tcDesc.configurable) {
                        const origTcSet = tcDesc.set;
                        nativeDefineProperty(nodeProto, 'textContent', {
                            get: tcDesc.get,
                            set: registerNative(function(v) {
                                if (this && (this.tagName === 'STYLE' || (this.parentElement && this.parentElement.tagName === 'STYLE'))) {
                                    bumpComputedFontEpoch();
                                    if (typeof v === 'string' && /@font-face/i.test(v) && /local\s*\(/i.test(v)) {
                                        const ffRes = stripLocalFromFontFaceCss(v);
                                        if (ffRes.changed) {
                                            recordDefense('fonts', 1);
                                            return origTcSet.call(this, ffRes.cssText);
                                        }
                                    }
                                }
                                return origTcSet.call(this, v);
                            }, 'set textContent', origTcSet),
                            enumerable: tcDesc.enumerable,
                            configurable: true,
                        });
                    }
                }
                if (w.CharacterData && w.CharacterData.prototype && !invalidationPatchedProtos.has(w.CharacterData.prototype)) {
                    const cdProto = w.CharacterData.prototype;
                    invalidationPatchedProtos.add(cdProto);
                    const dataDesc = nativeGetOwnPropertyDescriptor(cdProto, 'data');
                    if (dataDesc && dataDesc.set && dataDesc.configurable) {
                        const origDataSet = dataDesc.set;
                        nativeDefineProperty(cdProto, 'data', {
                            get: dataDesc.get,
                            set: registerNative(function(v) {
                                if (this && this.parentElement && this.parentElement.tagName === 'STYLE') {
                                    bumpComputedFontEpoch();
                                }
                                return origDataSet.call(this, v);
                            }, 'set data', origDataSet),
                            enumerable: dataDesc.enumerable,
                            configurable: true,
                        });
                    }
                }
            } catch (_) {}
        };

        if (typeof window !== 'undefined') {
            installFontInvalidationHooks(window);
        }

        const sanitizedCleanStyles = new WeakMap();
        const activeObservers = new Set();
        const observerRefs = new WeakMap();
        const bufferedObserverRecords = new WeakMap();
        const observerCallbacks = new WeakMap();

        if (typeof MutationObserver === 'function' && MutationObserver.prototype) {
            const origObserve = MutationObserver.prototype.observe;
            const origDisconnect = MutationObserver.prototype.disconnect;
            const origTakeRecords = MutationObserver.prototype.takeRecords;
            const OrigMutationObserver = MutationObserver;

            const WrappedMutationObserver = registerNativeCtor(new Proxy(OrigMutationObserver, {
                construct(target, args, newTarget) {
                    const userCb = args[0];
                    let instance;
                    const wrappedCb = typeof userCb === 'function'
                        ? function(records, observer) {
                            const extra = bufferedObserverRecords.get(observer);
                            let combined = records;
                            if (extra && extra.length > 0) {
                                bufferedObserverRecords.delete(observer);
                                combined = records && records.length > 0 ? extra.concat(records) : extra;
                            }
                            if (!combined || combined.length === 0) return;
                            return userCb.call(this, combined, observer);
                        }
                        : userCb;
                    instance = nativeReflectConstruct(target, [wrappedCb], newTarget === WrappedMutationObserver ? target : newTarget);
                    if (typeof userCb === 'function') observerCallbacks.set(instance, wrappedCb);
                    return instance;
                }
            }), 'MutationObserver');
            nativeDefineProperty(OrigMutationObserver.prototype, 'constructor', {
                value: WrappedMutationObserver, writable: true, configurable: true, enumerable: false
            });
            nativeDefineProperty(window, 'MutationObserver', {
                value: WrappedMutationObserver, writable: true, configurable: true, enumerable: false
            });

            if (origObserve) {
                MutationObserver.prototype.observe = registerNative(function() {
                    const ret = origObserve.apply(this, arguments);
                    if (!observerRefs.has(this)) {
                        const ref = typeof WeakRef === 'function' ? new WeakRef(this) : { deref: () => this };
                        observerRefs.set(this, ref);
                        activeObservers.add(ref);
                    }
                    return ret;
                }, 'observe', origObserve);
            }
            if (origDisconnect) {
                MutationObserver.prototype.disconnect = registerNative(function() {
                    const ref = observerRefs.get(this);
                    if (ref) {
                        activeObservers.delete(ref);
                        observerRefs.delete(this);
                    }
                    bufferedObserverRecords.delete(this);
                    return origDisconnect.apply(this, arguments);
                }, 'disconnect', origDisconnect);
            }
            if (origTakeRecords) {
                MutationObserver.prototype.takeRecords = registerNative(function() {
                    const recs = origTakeRecords.apply(this, arguments);
                    const extra = bufferedObserverRecords.get(this);
                    if (extra && extra.length > 0) {
                        bufferedObserverRecords.delete(this);
                        return recs && recs.length > 0 ? extra.concat(recs) : extra;
                    }
                    return recs;
                }, 'takeRecords', origTakeRecords);
            }

            var runWithSuppressedStyleMutations = (targetEl, fn) => {
                if (activeObservers.size === 0) return fn();
                const snapshots = [];
                for (const ref of activeObservers) {
                    const mo = ref.deref();
                    if (!mo) {
                        activeObservers.delete(ref);
                        continue;
                    }
                    const prev = origTakeRecords ? origTakeRecords.call(mo) : [];
                    if (prev && prev.length > 0) {
                        let buf = bufferedObserverRecords.get(mo);
                        if (!buf) {
                            buf = [];
                            bufferedObserverRecords.set(mo, buf);
                        }
                        for (let i = 0; i < prev.length; i++) buf.push(prev[i]);
                    }
                    snapshots.push(mo);
                }
                try {
                    return fn();
                } finally {
                    for (let i = 0; i < snapshots.length; i++) {
                        const mo = snapshots[i];
                        const added = origTakeRecords ? origTakeRecords.call(mo) : [];
                        for (let j = 0; j < added.length; j++) {
                            const r = added[j];
                            if (!(r.type === 'attributes' && r.attributeName === 'style' && r.target === targetEl)) {
                                let buf = bufferedObserverRecords.get(mo);
                                if (!buf) {
                                    buf = [];
                                    bufferedObserverRecords.set(mo, buf);
                                }
                                buf.push(r);
                            }
                        }
                        const rem = bufferedObserverRecords.get(mo);
                        if (rem && rem.length > 0 && typeof queueMicrotask === 'function') {
                            const cb = observerCallbacks.get(mo);
                            if (cb) {
                                queueMicrotask(() => {
                                    const pending = bufferedObserverRecords.get(mo);
                                    if (pending && pending.length > 0) {
                                        bufferedObserverRecords.delete(mo);
                                        cb.call(mo, pending, mo);
                                    }
                                });
                            }
                        }
                    }
                }
            };
        } else {
            var runWithSuppressedStyleMutations = (_targetEl, fn) => fn();
        }

        const nativeGetComputedStyle = typeof window !== 'undefined' && typeof window.getComputedStyle === 'function'
            ? window.getComputedStyle.bind(window)
            : null;
        const nativeStyleProto = typeof CSSStyleDeclaration !== 'undefined' ? CSSStyleDeclaration.prototype : null;
        const nativeGetPropertyValue = nativeStyleProto && nativeStyleProto.getPropertyValue;
        const nativeGetPropertyPriority = nativeStyleProto && nativeStyleProto.getPropertyPriority;

        const origMeasureText = typeof CanvasRenderingContext2D !== 'undefined' &&
            CanvasRenderingContext2D.prototype &&
            typeof CanvasRenderingContext2D.prototype.measureText === 'function'
            ? CanvasRenderingContext2D.prototype.measureText
            : null;
        const ctxFontDesc = typeof CanvasRenderingContext2D !== 'undefined' && CanvasRenderingContext2D.prototype
            ? nativeGetOwnPropertyDescriptor(CanvasRenderingContext2D.prototype, 'font')
            : null;

        let fontProbeCtx = null;
        const compFamilySwapCache = new Map();
        const FONT_PROBE_SAMPLE = 'mmmmmmmmmmlli\u0410\u042f\u0416MW123\u4e2d\u6587\u65e5\u672c\u8a9e\u0627\u0644\u0639\u0631\u0628\u064a\u0629\u221e\u222b\u2211\u{1F600}';
        const FONT_PROBE_PREFIXES = ['72px ', 'italic 700 72px '];

        const metricsDiffer = (a, b) => {
            if (!a || !b) return true;
            if (!Number.isFinite(a.width) || !Number.isFinite(b.width) || a.width <= 0 || b.width <= 0) {
                return true;
            }
            if (Math.abs(a.width - b.width) > 1e-4) return true;
            const fields = [
                'actualBoundingBoxAscent',
                'actualBoundingBoxDescent',
                'fontBoundingBoxAscent',
                'fontBoundingBoxDescent'
            ];
            for (let i = 0; i < fields.length; i++) {
                const f = fields[i];
                const va = a[f];
                const vb = b[f];
                if (Number.isFinite(va) && Number.isFinite(vb) && Math.abs(va - vb) > 1e-4) {
                    return true;
                }
            }
            return false;
        };

        const getFontProbeCtx = () => {
            if (fontProbeCtx) return fontProbeCtx;
            if (typeof document === 'undefined' || !nativeCreateElement || !nativeCanvasGetContext) {
                return null;
            }
            try {
                const canvas = nativeCreateElement.call(document, 'canvas');
                const ctx = canvas ? nativeCanvasGetContext.call(canvas, '2d') : null;
                if (ctx) fontProbeCtx = ctx;
                return ctx;
            } catch (_) {
                return null;
            }
        };

        const compFamilyRequiresSwap = (compFamily, sanitized, loadedSet) => {
            const cacheKey = `${fontSetEpoch}|${loadedSet ? loadedSet.size : 0}|${compFamily}`;
            if (compFamilySwapCache.has(cacheKey)) {
                return compFamilySwapCache.get(cacheKey);
            }
            let needsSwap = true;
            const ctx = getFontProbeCtx();
            if (ctx && origMeasureText && ctxFontDesc && ctxFontDesc.get && ctxFontDesc.set) {
                try {
                    needsSwap = false;
                    for (let i = 0; i < FONT_PROBE_PREFIXES.length; i++) {
                        const prefix = FONT_PROBE_PREFIXES[i];
                        ctxFontDesc.set.call(ctx, prefix + compFamily);
                        const rawMetrics = origMeasureText.call(ctx, FONT_PROBE_SAMPLE);
                        ctxFontDesc.set.call(ctx, prefix + sanitized);
                        const sanMetrics = origMeasureText.call(ctx, FONT_PROBE_SAMPLE);
                        if (metricsDiffer(rawMetrics, sanMetrics)) {
                            needsSwap = true;
                            break;
                        }
                    }
                    if (compFamilySwapCache.size > 512) {
                        compFamilySwapCache.clear();
                    }
                    compFamilySwapCache.set(cacheKey, needsSwap);
                } catch (_) {
                    needsSwap = true;
                }
            }
            return needsSwap;
        };

        const getPendingInlineFontStyle = (el) => {
            if (!el || typeof el.hasAttribute !== 'function' || !el.hasAttribute('style')) {
                return null;
            }
            const raw = el.getAttribute('style');
            if (typeof raw !== 'string' || !/font/i.test(raw)) {
                return null;
            }
            if (sanitizedCleanStyles.get(el) === raw) {
                return null;
            }
            return raw;
        };

        let lastScannedFontEpoch = -1;
        let lastScannedSheetsLen = -1;
        let lastScannedAdoptedLen = -1;
        const scanAndNeutralizeLocalFontFaceRules = (doc) => {
            if (!doc || !nativeSetProperty) return;
            const sheets = doc.styleSheets;
            const adopted = doc.adoptedStyleSheets;
            const sLen = sheets ? sheets.length : 0;
            const aLen = adopted ? adopted.length : 0;
            if (lastScannedFontEpoch === computedFontEpoch && lastScannedSheetsLen === sLen && lastScannedAdoptedLen === aLen) {
                return;
            }
            lastScannedFontEpoch = computedFontEpoch;
            lastScannedSheetsLen = sLen;
            lastScannedAdoptedLen = aLen;
            const walkRules = (rules) => {
                if (!rules) return;
                for (let i = 0; i < rules.length; i++) {
                    const rule = rules[i];
                    if (!rule) continue;
                    if (rule.type === 5 && rule.style) {
                        const srcVal = nativeGetPropertyValue ? nativeGetPropertyValue.call(rule.style, 'src') : rule.style.getPropertyValue('src');
                        if (srcVal && /local\s*\(/i.test(srcVal)) {
                            const hasUrl = /\burl\s*\(/i.test(srcVal);
                            if (!hasUrl) {
                                const famVal = nativeGetPropertyValue ? nativeGetPropertyValue.call(rule.style, 'font-family') : rule.style.getPropertyValue('font-family');
                                const fam = normalizeLocalFontName(famVal);
                                if (fam) blockedLocalFontFamilies.add(fam);
                            }
                            try {
                                nativeSetProperty.call(rule.style, 'src', srcVal.replace(/local\s*\([^)]*\)/gi, 'url("data:,")'), '');
                            } catch (_) {}
                            recordDefense('fonts', 1);
                        }
                    } else if (rule.cssRules) {
                        walkRules(rule.cssRules);
                    }
                }
            };
            for (let i = 0; i < sLen; i++) {
                try { walkRules(sheets[i].cssRules); } catch (_) {}
            }
            for (let i = 0; i < aLen; i++) {
                try { walkRules(adopted[i].cssRules); } catch (_) {}
            }
        };

        const patchStrictFontFaceCtor = (w) => {
            if (!w || typeof w.FontFace !== 'function') return;
            const OrigFF = w.FontFace;
            try {
                const ffProxy = registerNativeCtor(new Proxy(OrigFF, {
                    construct(target, args, newTarget) {
                        const nextArgs = Array.prototype.slice.call(args);
                        if (nextArgs.length >= 2 && typeof nextArgs[1] === 'string' && /local\s*\(/i.test(nextArgs[1])) {
                            const hasUrl = /\burl\s*\(/i.test(nextArgs[1]);
                            if (!hasUrl) {
                                const fam = normalizeLocalFontName(nextArgs[0]);
                                if (fam) blockedLocalFontFamilies.add(fam);
                            }
                            nextArgs[1] = nextArgs[1].replace(/local\s*\([^)]*\)/gi, 'url("data:,")');
                            recordDefense('fonts', 1);
                        }
                        return nativeReflectConstruct(target, nextArgs, newTarget === ffProxy ? target : newTarget);
                    }
                }), 'FontFace');
                if (OrigFF.prototype) {
                    nativeDefineProperty(OrigFF.prototype, 'constructor', {
                        value: ffProxy, writable: true, configurable: true, enumerable: false
                    });
                }
                nativeDefineProperty(w, 'FontFace', {
                    value: ffProxy, writable: true, configurable: true, enumerable: false
                });
            } catch (_) {}
        };

        const callWithSanitizedInlineFont = (el, owner, origFn) => {
            try {
                const oDoc = (el && el.ownerDocument) || (typeof document !== 'undefined' ? document : null);
                if (oDoc) scanAndNeutralizeLocalFontFaceRules(oDoc);
            } catch (_) {}
            const raw = getPendingInlineFontStyle(el);
            const hasVarInInline = raw !== null && /var\s*\(/i.test(raw);
            const st = el && el.style;
            if (raw !== null && st && !hasVarInInline) {
                const origFamily = st.fontFamily;
                if (origFamily && nativeSetFontFamily && hasDisallowedFont(origFamily)) {
                    recordDefense('fonts', 1);
                    return runWithSuppressedStyleMutations(el, () => {
                        nativeSetFontFamily.call(st, sanitizeFontString(origFamily));
                        try {
                            return origFn.call(owner);
                        } finally {
                            nativeSetFontFamily.call(st, origFamily);
                        }
                    });
                }
                const origFont = !origFamily ? st.font : '';
                if (origFont && nativeSetFont && hasDisallowedFont(origFont)) {
                    recordDefense('fonts', 1);
                    return runWithSuppressedStyleMutations(el, () => {
                        nativeSetFont.call(st, sanitizeFontString(origFont));
                        try {
                            return origFn.call(owner);
                        } finally {
                            nativeSetFont.call(st, origFont);
                        }
                    });
                }
                sanitizedCleanStyles.set(el, raw);
            }
            if (nativeGetComputedStyle && nativeGetPropertyValue && nativeSetProperty && st && el && el.nodeType === 1) {
                try {
                    const ownerDoc = el.ownerDocument || (typeof document !== 'undefined' ? document : null);
                    const ownerWin = ownerDoc && ownerDoc.defaultView;
                    const sheetsLen = (ownerDoc && ownerDoc.styleSheets) ? ownerDoc.styleSheets.length : 0;
                    const cls = typeof el.className === 'string' ? el.className : '';
                    const id = el.id || '';
                    const swapWithFont = (targetFamily) => {
                        recordDefense('fonts', 1);
                        const prevVal = nativeGetPropertyValue.call(st, 'font-family');
                        const prevPrio = nativeGetPropertyPriority ? nativeGetPropertyPriority.call(st, 'font-family') : '';
                        return runWithSuppressedStyleMutations(el, () => {
                            nativeSetProperty.call(st, 'font-family', targetFamily, 'important');
                            try {
                                return origFn.call(owner);
                            } finally {
                                if (prevVal) {
                                    nativeSetProperty.call(st, 'font-family', prevVal, prevPrio);
                                } else if (nativeRemoveProperty) {
                                    nativeRemoveProperty.call(st, 'font-family');
                                }
                            }
                        });
                    };
                    const cached = !hasVarInInline ? cleanComputedFontCache.get(el) : null;
                    if (cached && cached.epoch === computedFontEpoch && cached.fontEpoch === fontSetEpoch && cached.sheets === sheetsLen && cached.cls === cls && cached.id === id) {
                        return cached.sanitized ? swapWithFont(cached.sanitized) : origFn.call(owner);
                    }
                    const cs = (ownerWin && typeof ownerWin.getComputedStyle === 'function')
                        ? ownerWin.getComputedStyle(el)
                        : nativeGetComputedStyle(el);
                    const compFamily = cs ? nativeGetPropertyValue.call(cs, 'font-family') : '';
                    let resolvedSanitized = null;
                    if (compFamily) {
                        const loaded = getLoadedFontFamilies();
                        if (hasDisallowedFont(compFamily, loaded)) {
                            const sanitized = sanitizeFontFamilyList(compFamily, loaded);
                            if (compFamilyRequiresSwap(compFamily, sanitized, loaded)) {
                                resolvedSanitized = sanitized;
                            }
                        }
                    }
                    if (!hasVarInInline) {
                        cleanComputedFontCache.set(el, {
                            epoch: computedFontEpoch,
                            fontEpoch: fontSetEpoch,
                            sheets: sheetsLen,
                            cls,
                            id,
                            sanitized: resolvedSanitized,
                        });
                    }
                    if (resolvedSanitized) {
                        return swapWithFont(resolvedSanitized);
                    }
                } catch (_) {}
            }
            return origFn.call(owner);
        };

        const patchStrictMetricsOnWindow = (w) => {
            if (!w) return;
            installFontInvalidationHooks(w);
            try {
                if (w.HTMLElement && w.HTMLElement.prototype) {
                    const owDesc = nativeGetOwnPropertyDescriptor(w.HTMLElement.prototype, 'offsetWidth');
                    if (owDesc && owDesc.get && owDesc.configurable) {
                        const origOW = owDesc.get;
                        nativeDefineProperty(w.HTMLElement.prototype, 'offsetWidth', {
                            get: registerNative(function() { return callWithSanitizedInlineFont(this, this, origOW); }, 'get offsetWidth', origOW),
                            enumerable: owDesc.enumerable,
                            configurable: true,
                        });
                    }
                    const ohDesc = nativeGetOwnPropertyDescriptor(w.HTMLElement.prototype, 'offsetHeight');
                    if (ohDesc && ohDesc.get && ohDesc.configurable) {
                        const origOH = ohDesc.get;
                        nativeDefineProperty(w.HTMLElement.prototype, 'offsetHeight', {
                            get: registerNative(function() { return callWithSanitizedInlineFont(this, this, origOH); }, 'get offsetHeight', origOH),
                            enumerable: ohDesc.enumerable,
                            configurable: true,
                        });
                    }
                }
                if (w.Element && w.Element.prototype) {
                    const cwDesc = nativeGetOwnPropertyDescriptor(w.Element.prototype, 'clientWidth');
                    if (cwDesc && cwDesc.get && cwDesc.configurable) {
                        const origCW = cwDesc.get;
                        nativeDefineProperty(w.Element.prototype, 'clientWidth', {
                            get: registerNative(function() { return callWithSanitizedInlineFont(this, this, origCW); }, 'get clientWidth', origCW),
                            enumerable: cwDesc.enumerable,
                            configurable: true,
                        });
                    }
                    const chDesc = nativeGetOwnPropertyDescriptor(w.Element.prototype, 'clientHeight');
                    if (chDesc && chDesc.get && chDesc.configurable) {
                        const origCH = chDesc.get;
                        nativeDefineProperty(w.Element.prototype, 'clientHeight', {
                            get: registerNative(function() { return callWithSanitizedInlineFont(this, this, origCH); }, 'get clientHeight', origCH),
                            enumerable: chDesc.enumerable,
                            configurable: true,
                        });
                    }
                    const swDesc = nativeGetOwnPropertyDescriptor(w.Element.prototype, 'scrollWidth');
                    if (swDesc && swDesc.get && swDesc.configurable) {
                        const origSW = swDesc.get;
                        nativeDefineProperty(w.Element.prototype, 'scrollWidth', {
                            get: registerNative(function() { return callWithSanitizedInlineFont(this, this, origSW); }, 'get scrollWidth', origSW),
                            enumerable: swDesc.enumerable,
                            configurable: true,
                        });
                    }
                    const shDesc = nativeGetOwnPropertyDescriptor(w.Element.prototype, 'scrollHeight');
                    if (shDesc && shDesc.get && shDesc.configurable) {
                        const origSH = shDesc.get;
                        nativeDefineProperty(w.Element.prototype, 'scrollHeight', {
                            get: registerNative(function() { return callWithSanitizedInlineFont(this, this, origSH); }, 'get scrollHeight', origSH),
                            enumerable: shDesc.enumerable,
                            configurable: true,
                        });
                    }
                }
                if (w.SVGTextContentElement && w.SVGTextContentElement.prototype) {
                    const stProto = w.SVGTextContentElement.prototype;
                    for (const mName of ['getComputedTextLength', 'getSubStringLength', 'getExtentOfChar']) {
                        const origSvgFn = stProto[mName];
                        if (typeof origSvgFn !== 'function') continue;
                        stProto[mName] = registerNative(function() {
                            const args = arguments;
                            return callWithSanitizedInlineFont(this, this, function() {
                                return origSvgFn.apply(this, args);
                            });
                        }, mName, origSvgFn);
                    }
                }
                if (w.SVGGraphicsElement && w.SVGGraphicsElement.prototype && typeof w.SVGGraphicsElement.prototype.getBBox === 'function') {
                    const origGetBBox = w.SVGGraphicsElement.prototype.getBBox;
                    w.SVGGraphicsElement.prototype.getBBox = registerNative(function() {
                        const args = arguments;
                        return callWithSanitizedInlineFont(this, this, function() {
                            return origGetBBox.apply(this, args);
                        });
                    }, 'getBBox', origGetBBox);
                }
                if (w.CanvasRenderingContext2D && w.CanvasRenderingContext2D.prototype) {
                    const c2dProto = w.CanvasRenderingContext2D.prototype;
                    const cFontDesc = nativeGetOwnPropertyDescriptor(c2dProto, 'font');
                    if (cFontDesc && cFontDesc.get && cFontDesc.set && cFontDesc.configurable) {
                        const origCFontGet = cFontDesc.get;
                        const origCFontSet = cFontDesc.set;
                        nativeDefineProperty(c2dProto, 'font', {
                            get: registerNative(function() {
                                return origCFontGet.call(this);
                            }, 'get font', origCFontGet),
                            set: registerNative(function(val) {
                                const nextVal = (typeof val === 'string' && hasDisallowedFont(val))
                                    ? (recordDefense('fonts', 1), sanitizeFontString(val))
                                    : val;
                                return origCFontSet.call(this, nextVal);
                            }, 'set font', origCFontSet),
                            enumerable: cFontDesc.enumerable,
                            configurable: cFontDesc.configurable
                        });
                    }
                    if (c2dProto.measureText) {
                        const activeFontDesc = nativeGetOwnPropertyDescriptor(c2dProto, 'font');
                        const origMT = c2dProto.measureText;
                        c2dProto.measureText = registerNative(function() {
                            try {
                                if (activeFontDesc && activeFontDesc.get && activeFontDesc.set) {
                                    const origFont = activeFontDesc.get.call(this);
                                    if (origFont && hasDisallowedFont(origFont)) {
                                        recordDefense('fonts', 1);
                                        activeFontDesc.set.call(this, sanitizeFontString(origFont));
                                        try {
                                            return origMT.apply(this, arguments);
                                        } finally {
                                            activeFontDesc.set.call(this, origFont);
                                        }
                                    }
                                }
                            } catch (_) {}
                            return origMT.apply(this, arguments);
                        }, 'measureText', origMT);
                    }
                }
                if (w.OffscreenCanvasRenderingContext2D && w.OffscreenCanvasRenderingContext2D.prototype) {
                    const oc2dProto = w.OffscreenCanvasRenderingContext2D.prototype;
                    const ocFontDesc = nativeGetOwnPropertyDescriptor(oc2dProto, 'font');
                    if (ocFontDesc && ocFontDesc.get && ocFontDesc.set && ocFontDesc.configurable) {
                        const origOcFontGet = ocFontDesc.get;
                        const origOcFontSet = ocFontDesc.set;
                        nativeDefineProperty(oc2dProto, 'font', {
                            get: registerNative(function() {
                                return origOcFontGet.call(this);
                            }, 'get font', origOcFontGet),
                            set: registerNative(function(val) {
                                const nextVal = (typeof val === 'string' && hasDisallowedFont(val))
                                    ? (recordDefense('fonts', 1), sanitizeFontString(val))
                                    : val;
                                return origOcFontSet.call(this, nextVal);
                            }, 'set font', origOcFontSet),
                            enumerable: ocFontDesc.enumerable,
                            configurable: true
                        });
                    }
                    if (oc2dProto.measureText) {
                        const origOcMT = oc2dProto.measureText;
                        oc2dProto.measureText = registerNative(function() {
                            try {
                                if (ocFontDesc && ocFontDesc.get && ocFontDesc.set) {
                                    const origFont = ocFontDesc.get.call(this);
                                    if (origFont && hasDisallowedFont(origFont)) {
                                        recordDefense('fonts', 1);
                                        ocFontDesc.set.call(this, sanitizeFontString(origFont));
                                        try {
                                            return origOcMT.apply(this, arguments);
                                        } finally {
                                            ocFontDesc.set.call(this, origFont);
                                        }
                                    }
                                }
                            } catch (_) {}
                            return origOcMT.apply(this, arguments);
                        }, 'measureText', origOcMT);
                    }
                }
                if (typeof w.getComputedStyle === 'function' && w.CSSStyleDeclaration && w.CSSStyleDeclaration.prototype) {
                    const computedStyleElMap = new WeakMap();
                    const patchedCssDimProtos = new WeakSet();
                    let inComputedMetricRead = false;
                    const runWithPseudoFontGuard = (entry, owner, origCall) => {
                        const el = entry.el;
                        const pseudoRaw = entry.pseudo;
                        if (!pseudoRaw) {
                            return callWithSanitizedInlineFont(el, owner, () => {
                                inComputedMetricRead = true;
                                try { return origCall(); }
                                finally { inComputedMetricRead = false; }
                            });
                        }
                        const oDoc = (el && el.ownerDocument) || (typeof document !== 'undefined' ? document : null);
                        if (oDoc) scanAndNeutralizeLocalFontFaceRules(oDoc);
                        const pName = pseudoRaw.toLowerCase().replace(/^:+/, '');
                        const pRe = pName ? new RegExp(':{1,2}' + pName.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '\\b', 'i') : null;
                        const saved = [];
                        if (oDoc && pRe && nativeSetProperty && nativeGetPropertyValue) {
                            const loaded = getLoadedFontFamilies();
                            const collectRules = (rules) => {
                                if (!rules) return;
                                for (let i = 0; i < rules.length; i++) {
                                    const rule = rules[i];
                                    if (!rule) continue;
                                    if (rule.type === 1 && rule.selectorText && pRe.test(rule.selectorText) && rule.style) {
                                        const ff = nativeGetPropertyValue.call(rule.style, 'font-family');
                                        if (ff && hasDisallowedFont(ff, loaded)) {
                                            const pr = nativeGetPropertyPriority ? nativeGetPropertyPriority.call(rule.style, 'font-family') : '';
                                            saved.push([rule.style, 'font-family', ff, pr]);
                                            nativeSetProperty.call(rule.style, 'font-family', sanitizeFontFamilyList(ff, loaded), 'important');
                                            recordDefense('fonts', 1);
                                        }
                                        const f = nativeGetPropertyValue.call(rule.style, 'font');
                                        if (!ff && f && hasDisallowedFont(f, loaded)) {
                                            const pr = nativeGetPropertyPriority ? nativeGetPropertyPriority.call(rule.style, 'font') : '';
                                            saved.push([rule.style, 'font', f, pr]);
                                            nativeSetProperty.call(rule.style, 'font', sanitizeFontString(f), 'important');
                                            recordDefense('fonts', 1);
                                        }
                                    } else if (rule.cssRules) {
                                        collectRules(rule.cssRules);
                                    }
                                }
                            };
                            const sheets = oDoc.styleSheets;
                            for (let i = 0; sheets && i < sheets.length; i++) {
                                try { collectRules(sheets[i].cssRules); } catch (_) {}
                            }
                            const adopted = oDoc.adoptedStyleSheets;
                            for (let i = 0; adopted && i < adopted.length; i++) {
                                try { collectRules(adopted[i].cssRules); } catch (_) {}
                            }
                        }
                        try {
                            return callWithSanitizedInlineFont(el, owner, () => {
                                inComputedMetricRead = true;
                                try { return origCall(); }
                                finally { inComputedMetricRead = false; }
                            });
                        } finally {
                            for (let i = saved.length - 1; i >= 0; i--) {
                                const [st, prop, val, pr] = saved[i];
                                try { nativeSetProperty.call(st, prop, val, pr); } catch (_) {}
                            }
                        }
                    };
                    const patchCssDimProto = (proto) => {
                        if (!proto || patchedCssDimProtos.has(proto)) return;
                        patchedCssDimProtos.add(proto);
                        for (const dimProp of ['width', 'height', 'inlineSize', 'blockSize']) {
                            const dimDesc = nativeGetOwnPropertyDescriptor(proto, dimProp);
                            if (dimDesc && typeof dimDesc.get === 'function' && dimDesc.configurable) {
                                const origDimGet = dimDesc.get;
                                nativeDefineProperty(proto, dimProp, {
                                    get: registerNative(function() {
                                        const entry = computedStyleElMap.get(this);
                                        if (!entry || inComputedMetricRead) return origDimGet.call(this);
                                        return runWithPseudoFontGuard(entry, this, () => origDimGet.call(this));
                                    }, 'get ' + dimProp, origDimGet),
                                    enumerable: dimDesc.enumerable,
                                    configurable: true
                                });
                            }
                        }
                    };
                    if (w.CSSStyleProperties && w.CSSStyleProperties.prototype) {
                        patchCssDimProto(w.CSSStyleProperties.prototype);
                    }
                    patchCssDimProto(w.CSSStyleDeclaration.prototype);
                    const origGetCS = w.getComputedStyle;
                    w.getComputedStyle = registerNative(function(el, pseudo) {
                        const cs = origGetCS.apply(this, arguments);
                        try {
                            if (cs && el && el.nodeType === 1) {
                                computedStyleElMap.set(cs, { el, pseudo: pseudo ? String(pseudo) : '' });
                                const proto = Object.getPrototypeOf(cs);
                                if (proto && !patchedCssDimProtos.has(proto)) {
                                    patchCssDimProto(proto);
                                }
                            }
                        } catch (_) {}
                        return cs;
                    }, 'getComputedStyle', origGetCS);
                    const cssProto = w.CSSStyleDeclaration.prototype;
                    if (typeof cssProto.getPropertyValue === 'function') {
                        const origGPV = cssProto.getPropertyValue;
                        cssProto.getPropertyValue = registerNative(function(prop) {
                            const entry = computedStyleElMap.get(this);
                            const p = typeof prop === 'string' ? prop.toLowerCase() : '';
                            if (!entry || inComputedMetricRead || (p !== 'width' && p !== 'height' && p !== 'inline-size' && p !== 'block-size')) {
                                return origGPV.apply(this, arguments);
                            }
                            const args = arguments;
                            return runWithPseudoFontGuard(entry, this, () => origGPV.apply(this, args));
                        }, 'getPropertyValue', origGPV);
                    }
                }
            } catch (_) {}
        };

        if (typeof window !== 'undefined') {
            patchStrictFontFaceCtor(window);
            patchStrictMetricsOnWindow(window);
        }

        const getRangeEl = (r) => {
            try {
                const c = r && r.commonAncestorContainer;
                return c ? (c.nodeType === 1 ? c : c.parentElement) : null;
            } catch (_) { return null; }
        };
        sanitizeRectTarget = (owner, origFn) => {
            const el = (owner && ((typeof Range !== 'undefined' && owner instanceof Range) || 'commonAncestorContainer' in owner))
                ? getRangeEl(owner)
                : owner;
            return callWithSanitizedInlineFont(el, owner, origFn);
        };

        const makeStrictFontCheck = (origFn) => function(font) {
            try {
                const loaded = getLoadedFontFamilies(this);
                const families = extractCheckedFontFamilies(font);
                const explicit = families.filter(f => !GENERIC_FONT_FAMILIES.has(f));
                if (explicit.length > 0 && !explicit.some(f => isAllowedStrictFont(f, loaded))) {
                    recordDefense('fonts', 1);
                    return false;
                }
            } catch (_) {}
            return origFn.apply(this, arguments);
        };
        const patchStrictFontFaceSet = (w) => {
            try {
                if (w.FontFaceSet && w.FontFaceSet.prototype && w.FontFaceSet.prototype.check) {
                    const origFontCheck = w.FontFaceSet.prototype.check;
                    w.FontFaceSet.prototype.check = registerNative(makeStrictFontCheck(origFontCheck), 'check', origFontCheck);
                } else if (w.document && w.document.fonts && w.document.fonts.check) {
                    const origDocCheck = w.document.fonts.check;
                    w.document.fonts.check = registerNative(makeStrictFontCheck(origDocCheck), 'check', origDocCheck);
                }
            } catch (_) {}
        };
        if (typeof window !== 'undefined') patchStrictFontFaceSet(window);
        realmPatchers.push(function(w) {
            try {
                if ('queryLocalFonts' in w) {
                    w.queryLocalFonts = registerNative(function() {
                        recordDefense('fonts', 1);
                        return w.Promise ? w.Promise.resolve([]) : Promise.resolve([]);
                    }, 'queryLocalFonts');
                }
            } catch (_) {}
            patchStrictFontFaceCtor(w);
            patchStrictMetricsOnWindow(w);
            patchStrictFontFaceSet(w);
        });
    } else {
        const makeBalancedFontCheck = (origFontCheck) => function(font) {
            try {
                const families = extractCheckedFontFamilies(font);
                const explicit = families.filter(f => !GENERIC_FONT_FAMILIES.has(f));
                if (explicit.length > 0) {
                    const loaded = getLoadedFontFamilies(this);
                    const allowed = explicit.some(f => loaded.has(f) || ALLOWED_LINUX_FONTS.has(f));
                    if (!allowed) {
                        recordDefense('fonts', 1);
                        return false;
                    }
                }
            } catch (_) {}
            return origFontCheck.apply(this, arguments);
        };
        if (typeof FontFaceSet !== 'undefined' && FontFaceSet.prototype && FontFaceSet.prototype.check) {
            const origFontCheck = FontFaceSet.prototype.check;
            FontFaceSet.prototype.check = registerNative(makeBalancedFontCheck(origFontCheck), 'check', origFontCheck);
        }
        realmPatchers.push(function(w) {
            try {
                if (w && 'queryLocalFonts' in w) {
                    w.queryLocalFonts = registerNative(function() {
                        recordDefense('fonts', 1);
                        return w.Promise ? w.Promise.resolve([]) : Promise.resolve([]);
                    }, 'queryLocalFonts');
                }
                if (w && w.FontFaceSet && w.FontFaceSet.prototype && w.FontFaceSet.prototype.check) {
                    const origWCheck = w.FontFaceSet.prototype.check;
                    w.FontFaceSet.prototype.check = registerNative(makeBalancedFontCheck(origWCheck), 'check', origWCheck);
                }
            } catch (_) {}
        });
    }

    // --- 5b. ClientRects Fingerprinting Protection ---
    // Deterministic subpixel perturbation per session+domain across Element and Range rects,
    // preserving exact 0 dimensions, geometric invariants (right = x + width), and DOMRect/DOMRectList APIs.
    try {
        const rectDelta = (baseSeed, saltTag, rawVal) => {
            if (!rawVal || !Number.isFinite(rawVal) || rawVal === nativeFloor(rawVal)) return 0;
            let h = (baseSeed ^ saltTag) >>> 0;
            const q = nativeRound(rawVal * 64);
            h ^= (q | 0);
            h = nativeImul(h ^ (h >>> 16), 0x85ebca6b);
            h = nativeImul(h ^ (h >>> 13), 0xc2b2ae35);
            h = (h ^ (h >>> 16)) >>> 0;
            const sign = (h & 1) ? 1 : -1;
            const steps = 1 + ((h >>> 1) % 3);
            return sign * steps * 0.015625;
        };

        const perturbDomRect = (rect, DomRectCtor) => {
            if (!rect) return rect;
            const rx = rect.x;
            const ry = rect.y;
            const rw = rect.width;
            const rh = rect.height;
            if (rx === 0 && ry === 0 && rw === 0 && rh === 0) return rect;
            const baseSeed = getDomainSeed();
            const nx = rx === 0 ? 0 : rx + rectDelta(baseSeed, 0x52435431, rx);
            const ny = ry === 0 ? 0 : ry + rectDelta(baseSeed, 0x52435432, ry);
            const nw = rw === 0 ? 0 : nativeMax(0.001, rw + rectDelta(baseSeed, 0x52435433, rw));
            const nh = rh === 0 ? 0 : nativeMax(0.001, rh + rectDelta(baseSeed, 0x52435434, rh));
            const Ctor = DomRectCtor || (typeof DOMRect === 'function' ? DOMRect : null);
            if (typeof Ctor === 'function') {
                return new Ctor(nx, ny, nw, nh);
            }
            return {
                x: nx, y: ny, width: nw, height: nh,
                left: nx, top: ny, right: nx + nw, bottom: ny + nh,
                toJSON: function() {
                    return { x: nx, y: ny, width: nw, height: nh, left: nx, top: ny, right: nx + nw, bottom: ny + nh };
                }
            };
        };

        const domRectListItems = typeof WeakMap === 'function' ? new WeakMap() : null;
        const hookDomRectListProto = (rectListProto) => {
            if (!rectListProto || !domRectListItems) return false;
            let ok = false;
            const origListLenDesc = nativeGetOwnPropertyDescriptor(rectListProto, 'length');
            if (origListLenDesc && origListLenDesc.get && origListLenDesc.configurable) {
                const origListLen = origListLenDesc.get;
                nativeDefineProperty(rectListProto, 'length', {
                    get: registerNative(function() {
                        const items = domRectListItems.get(this);
                        if (items) return items.length;
                        return origListLen.call(this);
                    }, 'get length', origListLen),
                    enumerable: origListLenDesc.enumerable,
                    configurable: true
                });
                ok = true;
            }
            if (typeof rectListProto.item === 'function') {
                const origListItem = rectListProto.item;
                rectListProto.item = registerNative(function(idx) {
                    const items = domRectListItems.get(this);
                    if (items) {
                        const n = Number(idx);
                        return (n >= 0 && n < items.length) ? items[n] : null;
                    }
                    return origListItem.call(this, idx);
                }, 'item', origListItem);
            } else {
                ok = false;
            }
            if (typeof Symbol !== 'undefined' && Symbol.iterator && typeof rectListProto[Symbol.iterator] === 'function') {
                const origListIter = rectListProto[Symbol.iterator];
                const iterBaseProto = nativeGetPrototypeOf(nativeGetPrototypeOf([][Symbol.iterator]()));
                rectListProto[Symbol.iterator] = registerNative(function() {
                    const items = domRectListItems.get(this);
                    if (!items) return origListIter.call(this);
                    let i = 0;
                    const iterObj = nativeCreate(iterBaseProto);
                    nativeDefineProperty(iterObj, 'next', {
                        value: registerNative(function() {
                            return i < items.length
                                ? { value: items[i++], done: false }
                                : { value: undefined, done: true };
                        }, 'next'),
                        writable: true,
                        configurable: true,
                        enumerable: false
                    });
                    return iterObj;
                }, 'values', origListIter);
            }
            return ok;
        };

        const perturbDomRectList = (rectList, DomRectCtor, RectListProto, hasProtoHooks) => {
            if (!rectList || typeof rectList.length !== 'number') return rectList;
            const items = [];
            for (let i = 0; i < rectList.length; i++) {
                items.push(perturbDomRect(rectList[i], DomRectCtor));
            }
            const proto = RectListProto || ((typeof DOMRectList !== 'undefined' && DOMRectList.prototype) ? DOMRectList.prototype : Array.prototype);
            const out = nativeCreate(proto);
            for (let i = 0; i < items.length; i++) {
                nativeDefineProperty(out, i, { value: items[i], enumerable: true, configurable: true });
            }
            if (hasProtoHooks && proto === RectListProto && domRectListItems) {
                domRectListItems.set(out, items);
                return out;
            }
            nativeDefineProperties(out, {
                length: { value: items.length, enumerable: false, configurable: true },
                item: {
                    value: registerNative(function(idx) {
                        const n = Number(idx);
                        return (n >= 0 && n < items.length) ? items[n] : null;
                    }, 'item'),
                    enumerable: false,
                    configurable: true
                }
            });
            if (typeof Symbol !== 'undefined' && Symbol.iterator) {
                nativeDefineProperty(out, Symbol.iterator, {
                    value: registerNative(function*() {
                        for (let i = 0; i < items.length; i++) yield items[i];
                    }, 'values'),
                    enumerable: false,
                    configurable: true
                });
            }
            return out;
        };

        const installRectHooksOnWindow = (w) => {
            if (!w) return;
            const wDomRect = typeof w.DOMRect === 'function' ? w.DOMRect : null;
            const wRectListProto = (w.DOMRectList && w.DOMRectList.prototype) ? w.DOMRectList.prototype : null;
            const hasProtoHooks = hookDomRectListProto(wRectListProto);
            for (const ProtoOwner of [w.Element ? w.Element.prototype : null, w.Range ? w.Range.prototype : null]) {
                if (!ProtoOwner) continue;
                if (ProtoOwner.getBoundingClientRect) {
                    const origGetRect = ProtoOwner.getBoundingClientRect;
                    ProtoOwner.getBoundingClientRect = registerNative(
                        STRICT_FP_MODE
                            ? function() {
                                return perturbDomRect(sanitizeRectTarget(this, origGetRect), wDomRect);
                            }
                            : function() {
                                return perturbDomRect(origGetRect.call(this), wDomRect);
                            },
                        'getBoundingClientRect',
                        origGetRect
                    );
                }
                if (ProtoOwner.getClientRects) {
                    const origGetRects = ProtoOwner.getClientRects;
                    ProtoOwner.getClientRects = registerNative(
                        STRICT_FP_MODE
                            ? function() {
                                return perturbDomRectList(sanitizeRectTarget(this, origGetRects), wDomRect, wRectListProto, hasProtoHooks);
                            }
                            : function() {
                                return perturbDomRectList(origGetRects.call(this), wDomRect, wRectListProto, hasProtoHooks);
                            },
                        'getClientRects',
                        origGetRects
                    );
                }
            }
        };

        if (typeof window !== 'undefined') installRectHooksOnWindow(window);
        realmPatchers.push(installRectHooksOnWindow);
    } catch (_) {}

