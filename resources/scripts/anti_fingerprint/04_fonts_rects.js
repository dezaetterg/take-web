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
                const markDirty = () => { cached.dirty = true; };
                try {
                    target.addEventListener('loadingdone', markDirty);
                    target.addEventListener('loadingerror', markDirty);
                } catch (_) {}
            }
        } else {
            cached.size = curSize;
            cached.dirty = false;
            cached.loaded = loaded;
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
        'sans-serif', 'serif', 'monospace', 'cursive', 'fantasy', 'system-ui',
        'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded', 'emoji', 'math', 'fangsong'
    ]);

    let sanitizeRectTarget = (_owner, readFn) => readFn();

    if (STRICT_FP_MODE) {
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
            if (FORBIDDEN_FONTS.has(fam)) return false;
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

        const sanitizeCssText = (cssText) => {
            if (typeof cssText !== 'string') return cssText;
            let changed = false;
            const replaced = cssText.replace(/(^|[;\s{])(font-family|font)\s*:\s*([^;!}]+)(!important)?/gi, (full, prefix, prop, val, imp) => {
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
        let nativeSetFontFamily = null;
        let nativeSetFont = null;
        if (typeof CSSStyleDeclaration !== 'undefined' && CSSStyleDeclaration.prototype) {
            const styleProto = CSSStyleDeclaration.prototype;
            nativeSetProperty = styleProto.setProperty || null;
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

            const hookStyleFontProp = (propName, desc) => {
                if (!desc || !desc.set || !desc.configurable) return;
                const origSet = desc.set;
                const hookedSet = function(val) {
                    try {
                        if (typeof val === 'string' && hasDisallowedFont(val)) {
                            recordDefense('fonts', 1);
                            return origSet.call(this, sanitizeFontString(val));
                        }
                    } catch (_) {}
                    return origSet.call(this, val);
                };
                try {
                    Object.defineProperty(styleProto, propName, {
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
                    Object.defineProperty(styleProto, 'cssText', {
                        get: cssTextDesc.get,
                        set: registerNative(hookedCssTextSet, 'set cssText', origCssTextSet),
                        enumerable: cssTextDesc.enumerable,
                        configurable: true,
                    });
                } catch (_) {}
            }
        }

        if (typeof Element !== 'undefined' && Element.prototype && Element.prototype.setAttribute) {
            const origSetAttr = Element.prototype.setAttribute;
            const hookedSetAttr = function(name, value) {
                try {
                    if (
                        typeof name === 'string' &&
                        name.length === 5 &&
                        (name === 'style' || name.toLowerCase() === 'style') &&
                        typeof value === 'string' &&
                        /font/i.test(value)
                    ) {
                        const res = sanitizeCssText(value);
                        if (res.changed) {
                            recordDefense('fonts', 1);
                            return origSetAttr.call(this, name, res.cssText);
                        }
                    }
                } catch (_) {}
                return arguments.length === 2
                    ? origSetAttr.call(this, name, value)
                    : origSetAttr.apply(this, arguments);
            };
            Element.prototype.setAttribute = registerNative(hookedSetAttr, 'setAttribute', origSetAttr);
        }

        const sanitizedCleanStyles = new WeakMap();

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

        const callWithSanitizedInlineFont = (el, owner, origFn) => {
            const raw = getPendingInlineFontStyle(el);
            if (raw === null) return origFn.call(owner);
            const st = el.style;
            if (!st) return origFn.call(owner);
            const origFamily = st.fontFamily;
            if (origFamily && nativeSetFontFamily && hasDisallowedFont(origFamily)) {
                recordDefense('fonts', 1);
                nativeSetFontFamily.call(st, sanitizeFontString(origFamily));
                try {
                    return origFn.call(owner);
                } finally {
                    nativeSetFontFamily.call(st, origFamily);
                }
            }
            const origFont = !origFamily ? st.font : '';
            if (origFont && nativeSetFont && hasDisallowedFont(origFont)) {
                recordDefense('fonts', 1);
                nativeSetFont.call(st, sanitizeFontString(origFont));
                try {
                    return origFn.call(owner);
                } finally {
                    nativeSetFont.call(st, origFont);
                }
            }
            sanitizedCleanStyles.set(el, raw);
            return origFn.call(owner);
        };

        if (typeof HTMLElement !== 'undefined' && HTMLElement.prototype) {
            const owDesc = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetWidth');
            if (owDesc && owDesc.get && owDesc.configurable) {
                const origOW = owDesc.get;
                const hookedOW = function() {
                    return callWithSanitizedInlineFont(this, this, origOW);
                };
                try {
                    Object.defineProperty(HTMLElement.prototype, 'offsetWidth', {
                        get: registerNative(hookedOW, 'get offsetWidth', origOW),
                        enumerable: owDesc.enumerable,
                        configurable: true,
                    });
                } catch (_) {}
            }
            const ohDesc = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
            if (ohDesc && ohDesc.get && ohDesc.configurable) {
                const origOH = ohDesc.get;
                const hookedOH = function() {
                    return callWithSanitizedInlineFont(this, this, origOH);
                };
                try {
                    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
                        get: registerNative(hookedOH, 'get offsetHeight', origOH),
                        enumerable: ohDesc.enumerable,
                        configurable: true,
                    });
                } catch (_) {}
            }
        }

        const getRangeEl = (r) => {
            try {
                const c = r && r.commonAncestorContainer;
                return c ? (c.nodeType === 1 ? c : c.parentElement) : null;
            } catch (_) { return null; }
        };
        sanitizeRectTarget = (owner, origFn) => {
            const el = (typeof Range !== 'undefined' && owner instanceof Range)
                ? getRangeEl(owner)
                : owner;
            return callWithSanitizedInlineFont(el, owner, origFn);
        };

        if (typeof CanvasRenderingContext2D !== 'undefined' && CanvasRenderingContext2D.prototype && CanvasRenderingContext2D.prototype.measureText) {
            const origMeasureText = CanvasRenderingContext2D.prototype.measureText;
            const ctxFontDesc = Object.getOwnPropertyDescriptor(CanvasRenderingContext2D.prototype, 'font');
            const hookedMeasureText = function() {
                try {
                    if (ctxFontDesc && ctxFontDesc.get && ctxFontDesc.set) {
                        const origFont = ctxFontDesc.get.call(this);
                        if (origFont && hasDisallowedFont(origFont)) {
                            recordDefense('fonts', 1);
                            ctxFontDesc.set.call(this, sanitizeFontString(origFont));
                            try {
                                return origMeasureText.apply(this, arguments);
                            } finally {
                                ctxFontDesc.set.call(this, origFont);
                            }
                        }
                    }
                } catch (_) {}
                return origMeasureText.apply(this, arguments);
            };
            CanvasRenderingContext2D.prototype.measureText = registerNative(hookedMeasureText, 'measureText', origMeasureText);
        }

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
        if (typeof FontFaceSet !== 'undefined' && FontFaceSet.prototype && FontFaceSet.prototype.check) {
            const origFontCheck = FontFaceSet.prototype.check;
            FontFaceSet.prototype.check = registerNative(makeStrictFontCheck(origFontCheck), 'check', origFontCheck);
        } else if (typeof document !== 'undefined' && document.fonts && document.fonts.check) {
            const origDocCheck = document.fonts.check;
            document.fonts.check = registerNative(makeStrictFontCheck(origDocCheck), 'check', origDocCheck);
        }
    } else {
        if (typeof FontFaceSet !== 'undefined' && FontFaceSet.prototype && FontFaceSet.prototype.check) {
            const origFontCheck = FontFaceSet.prototype.check;
            const hookedFontCheck = function(font) {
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
            FontFaceSet.prototype.check = registerNative(hookedFontCheck, 'check', origFontCheck);
        }
    }

    // --- 5b. ClientRects Fingerprinting Protection ---
    // Deterministic subpixel perturbation per session+domain across Element and Range rects,
    // preserving exact 0 dimensions, geometric invariants (right = x + width), and DOMRect/DOMRectList APIs.
    try {
        const rectDelta = (baseSeed, saltTag, rawVal) => {
            if (!rawVal || !Number.isFinite(rawVal)) return 0;
            let h = (baseSeed ^ saltTag) >>> 0;
            const q = Math.round(rawVal * 64);
            h ^= (q | 0);
            h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
            h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
            h = (h ^ (h >>> 16)) >>> 0;
            const sign = (h & 1) ? 1 : -1;
            const mag = 0.004 + ((h >>> 1) % 97) * 0.00065;
            return sign * mag;
        };

        const perturbDomRect = (rect) => {
            if (!rect) return rect;
            const rx = rect.x;
            const ry = rect.y;
            const rw = rect.width;
            const rh = rect.height;
            if (rx === 0 && ry === 0 && rw === 0 && rh === 0) return rect;
            const baseSeed = getDomainSeed();
            const nx = rx === 0 ? 0 : rx + rectDelta(baseSeed, 0x52435431, rx);
            const ny = ry === 0 ? 0 : ry + rectDelta(baseSeed, 0x52435432, ry);
            const nw = rw === 0 ? 0 : Math.max(0.001, rw + rectDelta(baseSeed, 0x52435433, rw));
            const nh = rh === 0 ? 0 : Math.max(0.001, rh + rectDelta(baseSeed, 0x52435434, rh));
            if (typeof DOMRect === 'function') {
                return new DOMRect(nx, ny, nw, nh);
            }
            return {
                x: nx, y: ny, width: nw, height: nh,
                left: nx, top: ny, right: nx + nw, bottom: ny + nh,
                toJSON: function() {
                    return { x: nx, y: ny, width: nw, height: nh, left: nx, top: ny, right: nx + nw, bottom: ny + nh };
                }
            };
        };

        const perturbDomRectList = (rectList) => {
            if (!rectList || typeof rectList.length !== 'number') return rectList;
            const items = [];
            for (let i = 0; i < rectList.length; i++) {
                items.push(perturbDomRect(rectList[i]));
            }
            const proto = (typeof DOMRectList !== 'undefined' && DOMRectList.prototype) ? DOMRectList.prototype : Array.prototype;
            const out = Object.create(proto);
            for (let i = 0; i < items.length; i++) {
                Object.defineProperty(out, i, { value: items[i], enumerable: true, configurable: true });
            }
            Object.defineProperties(out, {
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
                Object.defineProperty(out, Symbol.iterator, {
                    value: function*() {
                        for (let i = 0; i < items.length; i++) yield items[i];
                    },
                    enumerable: false,
                    configurable: true
                });
            }
            return out;
        };

        for (const ProtoOwner of [typeof Element !== 'undefined' ? Element.prototype : null, typeof Range !== 'undefined' ? Range.prototype : null]) {
            if (!ProtoOwner) continue;
            if (ProtoOwner.getBoundingClientRect) {
                const origGetRect = ProtoOwner.getBoundingClientRect;
                ProtoOwner.getBoundingClientRect = registerNative(
                    STRICT_FP_MODE
                        ? function() {
                            return perturbDomRect(sanitizeRectTarget(this, origGetRect));
                        }
                        : function() {
                            return perturbDomRect(origGetRect.call(this));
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
                            return perturbDomRectList(sanitizeRectTarget(this, origGetRects));
                        }
                        : function() {
                            return perturbDomRectList(origGetRects.call(this));
                        },
                    'getClientRects',
                    origGetRects
                );
            }
        }
    } catch (_) {}

