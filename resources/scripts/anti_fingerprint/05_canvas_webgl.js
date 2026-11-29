    // --- 6. Canvas Fingerprinting Protection (Non-Destructive) ---
    // Perturbs 2D getImageData and exported snapshots using domain-bound deterministic noise
    // on an offscreen clone, never altering live <canvas> contents or transparent alpha=0 pixels.
    let origGetImageData = null;
    let origPutImageData = null;
    let origOffscreenGetImageData = null;
    let origOffscreenPutImageData = null;

    function applyRgbaPixelNoise(data, seed) {
        const len = data.length;
        const totalPixels = nativeFloor(len / 4);
        if (totalPixels <= 0) return false;
        const prng = createPrng(seed);
        const targetCount = nativeMin(32, nativeMax(4, nativeFloor(len / 128)));
        const maxAttempts = nativeMin(totalPixels, targetCount * 16);
        let modified = false;
        let perturbed = 0;
        function perturbOpaquePixel(pixelIdx) {
            if (data[pixelIdx + 3] === 0) return false;
            const channel = pixelIdx + nativeFloor(prng() * 3);
            const delta = prng() < 0.5 ? 1 : -1;
            data[channel] = nativeMax(0, nativeMin(255, data[channel] + delta));
            perturbed++;
            modified = true;
            return true;
        }
        for (let k = 0; k < maxAttempts && perturbed < targetCount; k++) {
            const pixelIdx = nativeFloor(prng() * totalPixels) * 4;
            perturbOpaquePixel(pixelIdx);
        }
        if (!modified) {
            const start = nativeFloor(prng() * totalPixels);
            const limit = nativeMin(4, targetCount);
            for (let offset = 0; offset < totalPixels && perturbed < limit; offset++) {
                const pixelIdx = ((start + offset) % totalPixels) * 4;
                perturbOpaquePixel(pixelIdx);
            }
        }
        return modified;
    }

    function wrapGetImageData(origFn) {
        let singlePixelReads = 0;
        return function(sx, sy, sw, sh, settings) {
            const imgData = origFn.apply(this, arguments);
            try {
                const data = imgData && imgData.data;
                const canvasEl = this.canvas;
                const isTinyCanary = Boolean(canvasEl && (canvasEl.width <= 0 || canvasEl.height <= 0));
                if (data && !isTinyCanary) {
                    const isSingleProbe = (data.length <= 4 && sw === 1 && sh === 1);
                    if (isSingleProbe) {
                        singlePixelReads++;
                        // Allow at most 1 isolated 1x1 eyedropper sample per page load (no timer reset)
                        if (singlePixelReads <= 1) {
                            return imgData;
                        }
                    }
                    const seed = (getDomainSeed() ^ (sx * 17) ^ (sy * 37) ^ (sw * 131) ^ (sh * 7919)) >>> 0;
                    if (applyRgbaPixelNoise(data, seed)) {
                        recordDefense('canvas', 1);
                    }
                }
            } catch (_) {}
            return imgData;
        };
    }

    if (typeof CanvasRenderingContext2D !== 'undefined') {
        origGetImageData = CanvasRenderingContext2D.prototype.getImageData;
        origPutImageData = CanvasRenderingContext2D.prototype.putImageData;
        const hookedGetImageData = wrapGetImageData(origGetImageData);
        CanvasRenderingContext2D.prototype.getImageData = registerNative(hookedGetImageData, 'getImageData', origGetImageData);

        function computeSubpixelJitter(x, y, salt) {
            if (typeof x !== 'number' || typeof y !== 'number' || !Number.isFinite(x) || !Number.isFinite(y)) {
                return null;
            }
            const hasSubpixel = (nativeAbs(x - nativeRound(x)) > 0.0001) || (nativeAbs(y - nativeRound(y)) > 0.0001);
            if (!hasSubpixel) return null;
            const prng = createPrng((getDomainSeed() ^ salt) >>> 0);
            return [(prng() - 0.5) * 0.0005, (prng() - 0.5) * 0.0005];
        }

        const hasPath2D = typeof Path2D !== 'undefined';

        if (CanvasRenderingContext2D.prototype.isPointInPath) {
            const origPointInPath = CanvasRenderingContext2D.prototype.isPointInPath;
            const hookedPointInPath = function(firstArg, yArg, thirdArg, fourthArg) {
                if (hasPath2D && firstArg instanceof Path2D && arguments.length >= 3) {
                    const jitter = computeSubpixelJitter(yArg, thirdArg, 0x50415448);
                    if (jitter) {
                        return arguments.length >= 4
                            ? origPointInPath.call(this, firstArg, yArg + jitter[0], thirdArg + jitter[1], fourthArg)
                            : origPointInPath.call(this, firstArg, yArg + jitter[0], thirdArg + jitter[1]);
                    }
                } else if (arguments.length >= 2) {
                    const jitter = computeSubpixelJitter(firstArg, yArg, 0x50415448);
                    if (jitter) {
                        return arguments.length >= 3
                            ? origPointInPath.call(this, firstArg + jitter[0], yArg + jitter[1], thirdArg)
                            : origPointInPath.call(this, firstArg + jitter[0], yArg + jitter[1]);
                    }
                }
                return origPointInPath.apply(this, arguments);
            };
            CanvasRenderingContext2D.prototype.isPointInPath = registerNative(hookedPointInPath, 'isPointInPath', origPointInPath);
        }

        if (CanvasRenderingContext2D.prototype.isPointInStroke) {
            const origPointInStroke = CanvasRenderingContext2D.prototype.isPointInStroke;
            const hookedPointInStroke = function(firstArg, yArg, thirdArg) {
                if (hasPath2D && firstArg instanceof Path2D && arguments.length >= 3) {
                    const jitter = computeSubpixelJitter(yArg, thirdArg, 0x5354524B);
                    if (jitter) {
                        return origPointInStroke.call(this, firstArg, yArg + jitter[0], thirdArg + jitter[1]);
                    }
                } else if (arguments.length >= 2) {
                    const jitter = computeSubpixelJitter(firstArg, yArg, 0x5354524B);
                    if (jitter) {
                        return origPointInStroke.call(this, firstArg + jitter[0], yArg + jitter[1]);
                    }
                }
                return origPointInStroke.apply(this, arguments);
            };
            CanvasRenderingContext2D.prototype.isPointInStroke = registerNative(hookedPointInStroke, 'isPointInStroke', origPointInStroke);
        }
    }

    if (typeof OffscreenCanvasRenderingContext2D !== 'undefined') {
        origOffscreenGetImageData = OffscreenCanvasRenderingContext2D.prototype.getImageData;
        origOffscreenPutImageData = OffscreenCanvasRenderingContext2D.prototype.putImageData;
        const hookedOffscreenGetImageData = wrapGetImageData(origOffscreenGetImageData);
        OffscreenCanvasRenderingContext2D.prototype.getImageData = registerNative(hookedOffscreenGetImageData, 'getImageData', origOffscreenGetImageData);
    }

    function createPerturbedCanvasClone(sourceCanvas) {
        if (!sourceCanvas || sourceCanvas.width <= 0 || sourceCanvas.height <= 0) return null;
        if (!origGetImageData) return null;
        try {
            const isOffscreen = Boolean(NativeOffscreenCanvas && sourceCanvas instanceof NativeOffscreenCanvas);
            let clone = null;
            if (isOffscreen) {
                clone = new NativeOffscreenCanvas(sourceCanvas.width, sourceCanvas.height);
            } else if (typeof document !== 'undefined' && nativeCreateElement) {
                clone = nativeCreateElement.call(document, 'canvas');
                clone.width = sourceCanvas.width;
                clone.height = sourceCanvas.height;
            }
            if (!clone) return null;
            const cloneCtx = isOffscreen
                ? (nativeOffscreenGetContext ? nativeOffscreenGetContext.call(clone, '2d') : clone.getContext('2d'))
                : (nativeCanvasGetContext ? nativeCanvasGetContext.call(clone, '2d') : clone.getContext('2d'));
            if (!cloneCtx) return null;

            if (isOffscreen || !nativeDrawImage) {
                cloneCtx.drawImage(sourceCanvas, 0, 0);
            } else {
                nativeDrawImage.call(cloneCtx, sourceCanvas, 0, 0);
            }

            const readFn = isOffscreen ? (origOffscreenGetImageData || cloneCtx.getImageData) : origGetImageData;
            const writeFn = isOffscreen ? (origOffscreenPutImageData || cloneCtx.putImageData) : (origPutImageData || cloneCtx.putImageData);
            const baseSeed = (getDomainSeed() ^ nativeImul(sourceCanvas.width | 0, 31) ^ nativeImul(sourceCanvas.height | 0, 7919)) >>> 0;
            const w = clone.width;
            const h = clone.height;

            const regions = (w * h <= 524288)
                ? [[0, 0, w, h]]
                : (() => {
                    const rw = nativeMin(w, 512);
                    const rh = nativeMin(h, 256);
                    return [
                        [0, 0, rw, rh],
                        [nativeFloor((w - rw) / 2), nativeFloor((h - rh) / 2), rw, rh],
                        [nativeMax(0, w - rw), 0, rw, rh],
                        [0, nativeMax(0, h - rh), rw, rh],
                        [nativeMax(0, w - rw), nativeMax(0, h - rh), rw, rh]
                    ];
                })();

            for (let i = 0; i < regions.length; i++) {
                const [rx, ry, rw, rh] = regions[i];
                const img = readFn.call(cloneCtx, rx, ry, rw, rh);
                if (img && img.data && img.data.length >= 4 && applyRgbaPixelNoise(img.data, (baseSeed ^ nativeImul(i, 2654435761)) >>> 0)) {
                    writeFn.call(cloneCtx, img, rx, ry);
                    recordDefense('canvas', 1);
                    break;
                }
            }
            return clone;
        } catch (_) {
            return null;
        }
    }

    if (typeof HTMLCanvasElement !== 'undefined') {
        const origToDataURL = HTMLCanvasElement.prototype.toDataURL;
        const hookedToDataURL = function(type) {
            const isWebpProbe = type && typeof type === 'string' && nativeStrToLower.call(type) === 'image/webp' && this.width <= 2 && this.height <= 2;
            const target = (!isWebpProbe && this.width > 0 && this.height > 0 && createPerturbedCanvasClone(this)) || this;
            if (isWebpProbe) {
                const res = origToDataURL.apply(target, arguments);
                if (res && res.startsWith('data:image/webp')) {
                    return res;
                }
                return 'data:image/webp;base64,UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==';
            }
            return origToDataURL.apply(target, arguments);
        };
        HTMLCanvasElement.prototype.toDataURL = registerNative(hookedToDataURL, 'toDataURL', origToDataURL);

        const origToBlob = HTMLCanvasElement.prototype.toBlob;
        const hookedToBlob = function(callback, type) {
            const isWebpProbe = typeof callback === 'function' && type && typeof type === 'string' && nativeStrToLower.call(type) === 'image/webp' && this.width <= 2 && this.height <= 2;
            const target = (!isWebpProbe && this.width > 0 && this.height > 0 && createPerturbedCanvasClone(this)) || this;
            if (isWebpProbe) {
                const args = Array.prototype.slice.call(arguments);
                args[0] = function(blob) {
                    if (blob && blob.type === 'image/webp') {
                        callback(blob);
                        return;
                    }
                    try {
                        const raw = atob('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==');
                        const bytes = new NativeUint8Array(raw.length);
                        for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
                        callback(new NativeBlob([bytes], { type: 'image/webp' }));
                        return;
                    } catch (_) {}
                    callback(blob);
                };
                return origToBlob.apply(target, args);
            }
            return origToBlob.apply(target, arguments);
        };
        HTMLCanvasElement.prototype.toBlob = registerNative(hookedToBlob, 'toBlob', origToBlob);
    }

    if (typeof OffscreenCanvas !== 'undefined' && OffscreenCanvas.prototype.convertToBlob) {
        const origConvertToBlob = OffscreenCanvas.prototype.convertToBlob;
        const hookedConvertToBlob = function() {
            const target = (this.width > 0 && this.height > 0 && createPerturbedCanvasClone(this)) || this;
            return origConvertToBlob.apply(target, arguments);
        };
        OffscreenCanvas.prototype.convertToBlob = registerNative(hookedConvertToBlob, 'convertToBlob', origConvertToBlob);
    }

    if (typeof window !== 'undefined' && typeof window.createImageBitmap === 'function') {
        const origCreateImageBitmap = window.createImageBitmap;
        const hookedCreateImageBitmap = function(image) {
            const isCanvas = (typeof HTMLCanvasElement !== 'undefined' && image instanceof HTMLCanvasElement) ||
                (typeof OffscreenCanvas !== 'undefined' && image instanceof OffscreenCanvas);
            if (isCanvas && image.width > 0 && image.height > 0) {
                const clone = createPerturbedCanvasClone(image);
                if (clone) {
                    const args = Array.prototype.slice.call(arguments);
                    args[0] = clone;
                    return origCreateImageBitmap.apply(this, args);
                }
            }
            return origCreateImageBitmap.apply(this, arguments);
        };
        window.createImageBitmap = registerNative(hookedCreateImageBitmap, 'createImageBitmap', origCreateImageBitmap);
    }

    // --- 7. WebGL Spoofing & Readback Farbling ---
    // Coherent Safari/WebKit Apple GPU persona: normalizes WebGL1 + WebGL2 hardware limits,
    // allowlists Safari/Apple GPU extensions (eliminating Linux Mesa spoofing mismatches),
    // and perturbs readPixels buffers deterministically per origin.
    const TARGET_WEBGL_VENDOR = 'Apple Inc.';
    const TARGET_WEBGL_RENDERER = 'Apple GPU';

    function spoofWebGLParameter(pname, vendor, renderer, isWebGL2, enabledExts) {
        const allowGl2 = isWebGL2 !== false;
        const Int32Ctor = typeof NativeInt32Array !== 'undefined' ? NativeInt32Array : Int32Array;
        const Float32Ctor = typeof NativeFloat32Array !== 'undefined' ? NativeFloat32Array : Float32Array;
        switch (pname) {
            case 0x9245:
                return (!enabledExts || enabledExts.has('webgl_debug_renderer_info')) ? vendor : null;
            case 0x9246:
                return (!enabledExts || enabledExts.has('webgl_debug_renderer_info')) ? renderer : null;
            case 0x1F00: return 'WebKit';
            case 0x1F01: return 'WebKit WebGL';
            case 0x0D33: return 16384;
            case 0x851C: return 16384;
            case 0x84E8: return 16384;
            case 0x0D3A: return new Int32Ctor([16384, 16384]);
            case 0x8073: return allowGl2 ? 2048 : null;
            case 0x88FF: return allowGl2 ? 2048 : null;
            case 0x846E: return new Float32Ctor([1, 1]);
            case 0x846D: return new Float32Ctor([1, 511]);
            case 0x8872: return 16;
            case 0x8B4C: return 16;
            case 0x8B4D: return 32;
            case 0x8DFC: return 31;
            case 0x8DFB: return 1024;
            case 0x8DFD: return 1024;
            case 0x8869: return 16;
            case 0x8D57: return allowGl2 ? 4 : null;
            case 0x8A2F: return allowGl2 ? 24 : null;
            case 0x8A2B: return allowGl2 ? 12 : null;
            case 0x8A2D: return allowGl2 ? 12 : null;
            case 0x8A2E: return allowGl2 ? 24 : null;
            case 0x8A30: return allowGl2 ? 65536 : null;
            case 0x8B4A: return allowGl2 ? 4096 : null;
            case 0x8B49: return allowGl2 ? 4096 : null;
            case 0x8A31: return allowGl2 ? 200704 : null;
            case 0x8A33: return allowGl2 ? 200704 : null;
            case 0x8B4B: return allowGl2 ? 124 : null;
            case 0x9122: return allowGl2 ? 124 : null;
            case 0x9125: return allowGl2 ? 124 : null;
            case 0x8824: return allowGl2 ? 8 : null;
            case 0x8CDF: return allowGl2 ? 8 : null;
            case 0x8C8B: return allowGl2 ? 4 : null;
            case 0x8C8A: return allowGl2 ? 64 : null;
            case 0x8C80: return allowGl2 ? 4 : null;
            case 0x84FF:
                return (!enabledExts || enabledExts.has('ext_texture_filter_anisotropic')) ? 16 : null;
            case 0x8D6B: return allowGl2 ? 4294967294 : null;
            case 0x9247: return allowGl2 ? 0 : null;
            default: return undefined;
        }
    }

    function isBlockedWebGLExtension(name) {
        if (typeof name !== 'string') return false;
        const lower = name.toLowerCase();
        if (lower === 'webgl_debug_shaders' || /^(nv_|amd_|ati_)/.test(lower) || /_(nv|amd|ati)$/.test(lower)) {
            return true;
        }
        const allowed = {
            'angle_instanced_arrays': 1,
            'ext_blend_minmax': 1,
            'ext_clip_control': 1,
            'ext_color_buffer_float': 1,
            'ext_color_buffer_half_float': 1,
            'ext_depth_clamp': 1,
            'ext_float_blend': 1,
            'ext_frag_depth': 1,
            'ext_polygon_offset_clamp': 1,
            'ext_shader_texture_lod': 1,
            'ext_srgb': 1,
            'ext_texture_filter_anisotropic': 1,
            'ext_texture_norm16': 1,
            'khr_parallel_shader_compile': 1,
            'oes_draw_buffers_indexed': 1,
            'oes_element_index_uint': 1,
            'oes_fbo_render_mipmap': 1,
            'oes_standard_derivatives': 1,
            'oes_texture_float': 1,
            'oes_texture_float_linear': 1,
            'oes_texture_half_float': 1,
            'oes_texture_half_float_linear': 1,
            'oes_vertex_array_object': 1,
            'webgl_clip_cull_distance': 1,
            'webgl_color_buffer_float': 1,
            'webgl_compressed_texture_astc': 1,
            'webgl_compressed_texture_etc': 1,
            'webgl_compressed_texture_pvrtc': 1,
            'webgl_compressed_texture_s3tc': 1,
            'webgl_compressed_texture_s3tc_srgb': 1,
            'webgl_debug_renderer_info': 1,
            'webgl_depth_texture': 1,
            'webgl_draw_buffers': 1,
            'webgl_lose_context': 1,
            'webgl_multi_draw': 1
        };
        return !Object.prototype.hasOwnProperty.call(allowed, lower);
    }

    const precisionOverrides = new WeakMap();
    if (typeof WebGLShaderPrecisionFormat !== 'undefined' && WebGLShaderPrecisionFormat.prototype) {
        for (const prop of ['rangeMin', 'rangeMax', 'precision']) {
            const d = nativeGetOwnPropertyDescriptor(WebGLShaderPrecisionFormat.prototype, prop);
            if (d && d.get && d.configurable) {
                const origG = d.get;
                nativeDefineProperty(WebGLShaderPrecisionFormat.prototype, prop, {
                    get: registerNative(function() {
                        const raw = origG.call(this);
                        const ov = precisionOverrides.get(this);
                        return ov ? ov[prop] : raw;
                    }, 'get ' + prop, origG),
                    enumerable: d.enumerable,
                    configurable: d.configurable
                });
            }
        }
    }

    function hookWebGL(proto, isWebGL2) {
        if (!proto) return;
        const ctxEnabledExts = new WeakMap();
        const emptyExtSet = new Set();
        if (proto.getParameter) {
            const origGetParam = proto.getParameter;
            const hookedGetParam = function(pname) {
                if (arguments.length === 0) {
                    return origGetParam.apply(this, arguments);
                }
                origGetParam.call(this, 0x1F00);
                const exts = ctxEnabledExts.get(this) || emptyExtSet;
                const spoofed = spoofWebGLParameter(pname, TARGET_WEBGL_VENDOR, TARGET_WEBGL_RENDERER, isWebGL2, exts);
                if (spoofed !== undefined) {
                    if (pname === 0x9245 || pname === 0x9246) {
                        recordDefense('webgl', 1);
                    }
                    return spoofed;
                }
                return origGetParam.apply(this, arguments);
            };
            proto.getParameter = registerNative(hookedGetParam, 'getParameter', origGetParam);
        }
        if (proto.getShaderPrecisionFormat) {
            const origPrecision = proto.getShaderPrecisionFormat;
            proto.getShaderPrecisionFormat = registerNative(function(shaderType, precisionType) {
                const res = origPrecision.apply(this, arguments);
                if (!res) return res;
                const isFloat = (precisionType === 0x8DF0 || precisionType === 0x8DF1 || precisionType === 0x8DF2);
                const isHigh = (precisionType === 0x8DF2 || precisionType === 0x8DF5);
                const isMed = (precisionType === 0x8DF1 || precisionType === 0x8DF4);
                const rMin = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 31 : 15);
                const rMax = isFloat ? (isHigh ? 127 : 15) : (isHigh ? 30 : 14);
                const prec = isFloat ? (isHigh ? 23 : (isMed ? 10 : 8)) : 0;
                precisionOverrides.set(res, { rangeMin: rMin, rangeMax: rMax, precision: prec });
                return res;
            }, 'getShaderPrecisionFormat', origPrecision);
        }
        if (proto.getSupportedExtensions) {
            const origGetExts = proto.getSupportedExtensions;
            proto.getSupportedExtensions = registerNative(function() {
                const exts = origGetExts.apply(this, arguments);
                return Array.isArray(exts) ? exts.filter(e => !isBlockedWebGLExtension(e)) : exts;
            }, 'getSupportedExtensions', origGetExts);
        }
        if (proto.getExtension) {
            const origGetExt = proto.getExtension;
            proto.getExtension = registerNative(function(name) {
                if (isBlockedWebGLExtension(name)) return null;
                const res = origGetExt.apply(this, arguments);
                if (res && typeof name === 'string') {
                    let set = ctxEnabledExts.get(this);
                    if (!set) {
                        set = new Set();
                        ctxEnabledExts.set(this, set);
                    }
                    set.add(nativeStrToLower.call(name));
                }
                return res;
            }, 'getExtension', origGetExt);
        }
        if (!proto.readPixels) return;
        const RGBA = 0x1908;
        const origReadPixels = proto.readPixels;
        const hookedReadPixels = function(x, y, width, height, format, type, pixels) {
            origReadPixels.apply(this, arguments);
            try {
                const isByteBuffer = (pixels instanceof NativeUint8Array) || (pixels instanceof Uint8ClampedArray);
                const isCanvasTiny = (this.drawingBufferWidth <= 0 || this.drawingBufferHeight <= 0);
                if (isByteBuffer && pixels.length >= 4 && !isCanvasTiny) {
                    const seed = (getDomainSeed() ^ nativeImul(x | 0, 19) ^ nativeImul(y | 0, 43) ^ nativeImul(width | 0, 109) ^ nativeImul(height | 0, 307)) >>> 0;
                    if (format === RGBA) {
                        if (applyRgbaPixelNoise(pixels, seed)) {
                            recordDefense('webgl', 1);
                        }
                    } else {
                        const prng = createPrng(seed);
                        const count = nativeMin(256, nativeMax(1, nativeFloor(pixels.length / 4)));
                        for (let k = 0; k < count; k++) {
                            const idx = nativeFloor(prng() * pixels.length);
                            const delta = prng() < 0.5 ? 1 : -1;
                            pixels[idx] = nativeMax(0, nativeMin(255, pixels[idx] + delta));
                        }
                        recordDefense('webgl', 1);
                    }
                }
            } catch (_) {}
        };
        proto.readPixels = registerNative(hookedReadPixels, 'readPixels', origReadPixels);
    }

    if (typeof WebGLRenderingContext !== 'undefined') {
        hookWebGL(WebGLRenderingContext.prototype, false);
    }
    if (typeof WebGL2RenderingContext !== 'undefined') {
        hookWebGL(WebGL2RenderingContext.prototype, true);
    }

