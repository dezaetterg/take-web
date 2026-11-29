    // --- 6. Canvas Fingerprinting Protection (Non-Destructive) ---
    // Perturbs 2D getImageData and exported snapshots using domain-bound deterministic noise
    // on an offscreen clone, never altering live <canvas> contents or transparent alpha=0 pixels.
    let origGetImageData = null;
    let origPutImageData = null;
    let origOffscreenGetImageData = null;
    let origOffscreenPutImageData = null;

    function applyRgbaPixelNoise(data, seed) {
        const len = data.length;
        const totalPixels = Math.floor(len / 4);
        if (totalPixels <= 0) return false;
        const prng = createPrng(seed);
        const targetCount = Math.min(32, Math.max(4, Math.floor(len / 128)));
        const maxAttempts = Math.min(totalPixels, targetCount * 16);
        let modified = false;
        let perturbed = 0;
        function perturbOpaquePixel(pixelIdx) {
            if (data[pixelIdx + 3] === 0) return false;
            const channel = pixelIdx + Math.floor(prng() * 3);
            const delta = prng() < 0.5 ? 1 : -1;
            data[channel] = Math.max(0, Math.min(255, data[channel] + delta));
            perturbed++;
            modified = true;
            return true;
        }
        for (let k = 0; k < maxAttempts && perturbed < targetCount; k++) {
            const pixelIdx = Math.floor(prng() * totalPixels) * 4;
            perturbOpaquePixel(pixelIdx);
        }
        // Fallback for sparse canvases (e.g. wide banners drawn only in one corner)
        if (!modified) {
            const start = Math.floor(prng() * totalPixels);
            const limit = Math.min(4, targetCount);
            for (let offset = 0; offset < totalPixels && perturbed < limit; offset++) {
                const pixelIdx = ((start + offset) % totalPixels) * 4;
                perturbOpaquePixel(pixelIdx);
            }
        }
        return modified;
    }

    function wrapGetImageData(origFn) {
        let singlePixelReads = 0;
        let lastSinglePixelTime = 0;
        return function(sx, sy, sw, sh, settings) {
            const imgData = origFn.apply(this, arguments);
            try {
                const data = imgData && imgData.data;
                const canvasEl = this.canvas;
                const isTinyCanary = canvasEl && canvasEl.width <= 4 && canvasEl.height <= 4;
                if (data && !isTinyCanary) {
                    const isSingleProbe = (data.length <= 4 && (sw <= 1 && sh <= 1));
                    if (isSingleProbe) {
                        const now = Date.now();
                        if (now - lastSinglePixelTime > 300) {
                            singlePixelReads = 0;
                        }
                        lastSinglePixelTime = now;
                        singlePixelReads++;
                        // Allow isolated 1x1 eyedropper clicks through untouched
                        if (singlePixelReads <= 4) {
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

        if (CanvasRenderingContext2D.prototype.isPointInPath) {
            const origPointInPath = CanvasRenderingContext2D.prototype.isPointInPath;
            const hookedPointInPath = function(x, y, fillRule) {
                if (arguments.length >= 2 && typeof x === 'number' && typeof y === 'number' && Number.isFinite(x) && Number.isFinite(y)) {
                    const hasSubpixel = (Math.abs(x - Math.round(x)) > 0.0001) || (Math.abs(y - Math.round(y)) > 0.0001);
                    if (hasSubpixel) {
                        const seed = (getDomainSeed() ^ 0x50415448) >>> 0;
                        const prng = createPrng(seed);
                        const dx = (prng() - 0.5) * 0.0005;
                        const dy = (prng() - 0.5) * 0.0005;
                        return origPointInPath.call(this, x + dx, y + dy, fillRule);
                    }
                }
                return origPointInPath.apply(this, arguments);
            };
            CanvasRenderingContext2D.prototype.isPointInPath = registerNative(hookedPointInPath, 'isPointInPath', origPointInPath);
        }

        if (CanvasRenderingContext2D.prototype.isPointInStroke) {
            const origPointInStroke = CanvasRenderingContext2D.prototype.isPointInStroke;
            const hookedPointInStroke = function(x, y) {
                if (arguments.length >= 2 && typeof x === 'number' && typeof y === 'number' && Number.isFinite(x) && Number.isFinite(y)) {
                    const hasSubpixel = (Math.abs(x - Math.round(x)) > 0.0001) || (Math.abs(y - Math.round(y)) > 0.0001);
                    if (hasSubpixel) {
                        const seed = (getDomainSeed() ^ 0x5354524B) >>> 0;
                        const prng = createPrng(seed);
                        const dx = (prng() - 0.5) * 0.0005;
                        const dy = (prng() - 0.5) * 0.0005;
                        return origPointInStroke.call(this, x + dx, y + dy);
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
        if (!sourceCanvas || sourceCanvas.width <= 4 || sourceCanvas.height <= 4) return null;
        if (!origGetImageData) return null;
        try {
            const isOffscreen = (typeof OffscreenCanvas !== 'undefined' && sourceCanvas instanceof OffscreenCanvas);
            let clone = null;
            if (isOffscreen) {
                clone = new OffscreenCanvas(sourceCanvas.width, sourceCanvas.height);
            } else if (typeof document !== 'undefined' && document.createElement) {
                clone = document.createElement('canvas');
                clone.width = sourceCanvas.width;
                clone.height = sourceCanvas.height;
            }
            if (!clone) return null;
            const cloneCtx = clone.getContext('2d');
            if (!cloneCtx) return null;

            cloneCtx.drawImage(sourceCanvas, 0, 0);

            const readFn = isOffscreen ? (origOffscreenGetImageData || cloneCtx.getImageData) : origGetImageData;
            const writeFn = isOffscreen ? (origOffscreenPutImageData || cloneCtx.putImageData) : (origPutImageData || cloneCtx.putImageData);
            const baseSeed = (getDomainSeed() ^ (sourceCanvas.width * 31) ^ (sourceCanvas.height * 7919)) >>> 0;
            const w = clone.width;
            const h = clone.height;

            // Scan full canvas when <= 512K pixels (covers wide EFF-style 2000x200 banners),
            // otherwise probe origin, center, and corner tiles until non-transparent pixels are perturbed.
            const regions = (w * h <= 524288)
                ? [[0, 0, w, h]]
                : (() => {
                    const rw = Math.min(w, 512);
                    const rh = Math.min(h, 256);
                    return [
                        [0, 0, rw, rh],
                        [Math.floor((w - rw) / 2), Math.floor((h - rh) / 2), rw, rh],
                        [Math.max(0, w - rw), 0, rw, rh],
                        [0, Math.max(0, h - rh), rw, rh],
                        [Math.max(0, w - rw), Math.max(0, h - rh), rw, rh]
                    ];
                })();

            for (let i = 0; i < regions.length; i++) {
                const [rx, ry, rw, rh] = regions[i];
                const img = readFn.call(cloneCtx, rx, ry, rw, rh);
                if (img && img.data && img.data.length >= 4 && applyRgbaPixelNoise(img.data, (baseSeed ^ (i * 2654435761)) >>> 0)) {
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
            const target = (this.width > 4 && this.height > 4 && createPerturbedCanvasClone(this)) || this;
            if (type && typeof type === 'string' && type.toLowerCase() === 'image/webp') {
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
            const target = (this.width > 4 && this.height > 4 && createPerturbedCanvasClone(this)) || this;
            if (typeof callback === 'function' && type && typeof type === 'string' && type.toLowerCase() === 'image/webp' && this.width <= 2 && this.height <= 2) {
                const args = Array.prototype.slice.call(arguments);
                args[0] = function(blob) {
                    if (blob && blob.type === 'image/webp') {
                        callback(blob);
                        return;
                    }
                    try {
                        const raw = atob('UklGRhoAAABXRUJQVlA4TA0AAAAvAAAAEAcQERGIiP4HAA==');
                        const bytes = new Uint8Array(raw.length);
                        for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
                        callback(new Blob([bytes], { type: 'image/webp' }));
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
            const target = (this.width > 4 && this.height > 4 && createPerturbedCanvasClone(this)) || this;
            return origConvertToBlob.apply(target, arguments);
        };
        OffscreenCanvas.prototype.convertToBlob = registerNative(hookedConvertToBlob, 'convertToBlob', origConvertToBlob);
    }

    if (typeof window !== 'undefined' && typeof window.createImageBitmap === 'function') {
        const origCreateImageBitmap = window.createImageBitmap;
        const hookedCreateImageBitmap = function(image) {
            const isCanvas = (typeof HTMLCanvasElement !== 'undefined' && image instanceof HTMLCanvasElement) ||
                (typeof OffscreenCanvas !== 'undefined' && image instanceof OffscreenCanvas);
            if (isCanvas && image.width > 4 && image.height > 4) {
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

    function spoofWebGLParameter(pname, vendor, renderer) {
        switch (pname) {
            case 0x9245: return vendor;                                // UNMASKED_VENDOR_WEBGL
            case 0x9246: return renderer;                              // UNMASKED_RENDERER_WEBGL
            case 0x1F00: return 'WebKit';                              // VENDOR
            case 0x1F01: return 'WebKit WebGL';                        // RENDERER
            case 0x0D33: return 16384;                                 // MAX_TEXTURE_SIZE
            case 0x851C: return 16384;                                 // MAX_CUBE_MAP_TEXTURE_SIZE
            case 0x84E8: return 16384;                                 // MAX_RENDERBUFFER_SIZE
            case 0x0D3A: return new Int32Array([16384, 16384]);        // MAX_VIEWPORT_DIMS
            case 0x8073: return 2048;                                  // MAX_3D_TEXTURE_SIZE
            case 0x88FF: return 2048;                                  // MAX_ARRAY_TEXTURE_LAYERS
            case 0x846E: return new Float32Array([1, 1]);              // ALIASED_LINE_WIDTH_RANGE
            case 0x846D: return new Float32Array([1, 511]);            // ALIASED_POINT_SIZE_RANGE
            case 0x8872: return 16;                                    // MAX_TEXTURE_IMAGE_UNITS
            case 0x8B4C: return 16;                                    // MAX_VERTEX_TEXTURE_IMAGE_UNITS
            case 0x8B4D: return 32;                                    // MAX_COMBINED_TEXTURE_IMAGE_UNITS
            case 0x8DFC: return 31;                                    // MAX_VARYING_VECTORS
            case 0x8DFB: return 1024;                                  // MAX_VERTEX_UNIFORM_VECTORS
            case 0x8DFD: return 1024;                                  // MAX_FRAGMENT_UNIFORM_VECTORS
            case 0x8869: return 16;                                    // MAX_VERTEX_ATTRIBS
            case 0x8D57: return 4;                                     // MAX_SAMPLES
            // WebGL2 standardized Apple GPU limits (neutralize Linux Mesa caps)
            case 0x8A2F: return 24;                                    // MAX_UNIFORM_BUFFER_BINDINGS
            case 0x8A2B: return 12;                                    // MAX_VERTEX_UNIFORM_BLOCKS
            case 0x8A2D: return 12;                                    // MAX_FRAGMENT_UNIFORM_BLOCKS
            case 0x8A2E: return 24;                                    // MAX_COMBINED_UNIFORM_BLOCKS
            case 0x8A30: return 65536;                                 // MAX_UNIFORM_BLOCK_SIZE
            case 0x8B4A: return 4096;                                  // MAX_VERTEX_UNIFORM_COMPONENTS
            case 0x8B49: return 4096;                                  // MAX_FRAGMENT_UNIFORM_COMPONENTS
            case 0x8A31: return 200704;                                // MAX_COMBINED_VERTEX_UNIFORM_COMPONENTS
            case 0x8A33: return 200704;                                // MAX_COMBINED_FRAGMENT_UNIFORM_COMPONENTS
            case 0x8B4B: return 124;                                   // MAX_VARYING_COMPONENTS
            case 0x9122: return 124;                                   // MAX_VERTEX_OUTPUT_COMPONENTS
            case 0x9125: return 124;                                   // MAX_FRAGMENT_INPUT_COMPONENTS
            case 0x8824: return 8;                                     // MAX_DRAW_BUFFERS
            case 0x8CDF: return 8;                                     // MAX_COLOR_ATTACHMENTS
            case 0x8C8B: return 4;                                     // MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS
            case 0x8C8A: return 64;                                    // MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS
            case 0x8C80: return 4;                                     // MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS
            case 0x84FF: return 16;                                    // MAX_TEXTURE_MAX_ANISOTROPY_EXT
            case 0x8D6B: return 4294967294;                            // MAX_ELEMENT_INDEX
            case 0x9247: return 0;                                     // MAX_CLIENT_WAIT_TIMEOUT_WEBGL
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

    function hookWebGL(proto) {
        if (!proto) return;
        if (proto.getParameter) {
            const origGetParam = proto.getParameter;
            const hookedGetParam = function(pname) {
                const spoofed = spoofWebGLParameter(pname, TARGET_WEBGL_VENDOR, TARGET_WEBGL_RENDERER);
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
                const protoObj = Object.getPrototypeOf(res);
                const wrapped = protoObj ? Object.create(protoObj) : {};
                Object.defineProperties(wrapped, {
                    rangeMin: { value: rMin, enumerable: true, configurable: true },
                    rangeMax: { value: rMax, enumerable: true, configurable: true },
                    precision: { value: prec, enumerable: true, configurable: true }
                });
                return wrapped;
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
                return origGetExt.apply(this, arguments);
            }, 'getExtension', origGetExt);
        }
        if (!proto.readPixels) return;
        const RGBA = 0x1908;
        const origReadPixels = proto.readPixels;
        const hookedReadPixels = function(x, y, width, height, format, type, pixels) {
            origReadPixels.apply(this, arguments);
            try {
                const isByteBuffer = (pixels instanceof Uint8Array) || (pixels instanceof Uint8ClampedArray);
                const isCanvasTiny = (this.drawingBufferWidth <= 4 && this.drawingBufferHeight <= 4);
                if (isByteBuffer && pixels.length >= 4 && !isCanvasTiny) {
                    const seed = (getDomainSeed() ^ (x * 19) ^ (y * 43) ^ (width * 109) ^ (height * 307)) >>> 0;
                    if (format === RGBA) {
                        if (applyRgbaPixelNoise(pixels, seed)) {
                            recordDefense('webgl', 1);
                        }
                    } else {
                        const prng = createPrng(seed);
                        const count = Math.min(256, Math.max(1, Math.floor(pixels.length / 4)));
                        for (let k = 0; k < count; k++) {
                            const idx = Math.floor(prng() * pixels.length);
                            const delta = prng() < 0.5 ? 1 : -1;
                            pixels[idx] = Math.max(0, Math.min(255, pixels[idx] + delta));
                        }
                        recordDefense('webgl', 1);
                    }
                }
            } catch (_) {}
        };
        proto.readPixels = registerNative(hookedReadPixels, 'readPixels', origReadPixels);
    }

    if (typeof WebGLRenderingContext !== 'undefined') {
        hookWebGL(WebGLRenderingContext.prototype);
    }
    if (typeof WebGL2RenderingContext !== 'undefined') {
        hookWebGL(WebGL2RenderingContext.prototype);
    }

