    // --- 8. AudioContext Fingerprinting Protection (Non-Destructive) ---
    // Track OfflineAudioContext/decodeAudioData read-back buffers so getChannelData returns
    // a cached perturbed Float32Array clone while internal PCM playback buffers remain untouched.
    function markReadOnlyBuffer(buf) {
        try {
            if (buf && typeof buf === 'object') {
                readOnlyAudioBuffers.add(buf);
            }
        } catch (_) {}
    }

    function getDomainAudioScale() {
        const seed = (getDomainSeed() ^ 0xA1D105C1) >>> 0;
        const unit = ((seed & 0xFFFF) / 32767.5) - 1.0;
        const signed = unit >= 0 ? (0.25 + unit * 0.75) : (-0.25 + unit * 0.75);
        return 1 + signed * 1e-4;
    }

    if (typeof OfflineAudioCompletionEvent !== 'undefined' && OfflineAudioCompletionEvent.prototype) {
        const renderedDesc = Object.getOwnPropertyDescriptor(OfflineAudioCompletionEvent.prototype, 'renderedBuffer');
        if (renderedDesc && renderedDesc.get) {
            const origGetRendered = renderedDesc.get;
            Object.defineProperty(OfflineAudioCompletionEvent.prototype, 'renderedBuffer', {
                get: registerNative(function() {
                    const buf = origGetRendered.call(this);
                    if (buf) markReadOnlyBuffer(buf);
                    return buf;
                }, 'get renderedBuffer', origGetRendered),
                enumerable: renderedDesc.enumerable,
                configurable: renderedDesc.configurable
            });
        }
    }

    const offlineProtos = [];
    if (typeof OfflineAudioContext !== 'undefined' && OfflineAudioContext.prototype) {
        offlineProtos.push(OfflineAudioContext.prototype);
    }
    if (typeof webkitOfflineAudioContext !== 'undefined' && webkitOfflineAudioContext.prototype &&
        offlineProtos.indexOf(webkitOfflineAudioContext.prototype) === -1) {
        offlineProtos.push(webkitOfflineAudioContext.prototype);
    }
    for (const offlineProto of offlineProtos) {
        if (!offlineProto.startRendering) continue;
        const origStartRendering = offlineProto.startRendering;
        const hookedStartRendering = function() {
            const ret = origStartRendering.apply(this, arguments);
            if (ret && typeof ret.then === 'function') {
                return ret.then(function(renderedBuffer) {
                    markReadOnlyBuffer(renderedBuffer);
                    return renderedBuffer;
                });
            }
            return ret;
        };
        offlineProto.startRendering = registerNative(hookedStartRendering, 'startRendering', origStartRendering);

        const oncompleteDesc = nativeGetOwnPropertyDescriptor(offlineProto, 'oncomplete');
        if (oncompleteDesc && oncompleteDesc.set) {
            const origGetOnComplete = oncompleteDesc.get;
            const origSetOnComplete = oncompleteDesc.set;
            const onCompleteHandlers = new WeakMap();
            const hookedGetOnComplete = function() {
                if (origGetOnComplete) origGetOnComplete.call(this);
                return onCompleteHandlers.has(this) ? onCompleteHandlers.get(this) : null;
            };
            const hookedSetOnComplete = function(handler) {
                if (typeof handler === 'function') {
                    onCompleteHandlers.set(this, handler);
                    const wrapped = function(ev) {
                        if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                        return handler.apply(this, arguments);
                    };
                    return origSetOnComplete.call(this, wrapped);
                }
                onCompleteHandlers.delete(this);
                return origSetOnComplete.call(this, handler);
            };
            nativeDefineProperty(offlineProto, 'oncomplete', {
                get: registerNative(hookedGetOnComplete, 'get oncomplete', origGetOnComplete),
                set: registerNative(hookedSetOnComplete, 'set oncomplete', origSetOnComplete),
                enumerable: oncompleteDesc.enumerable,
                configurable: oncompleteDesc.configurable
            });
        }

        if (offlineProto.addEventListener) {
            const origOfflineAddListener = offlineProto.addEventListener;
            const origOfflineRemoveListener = offlineProto.removeEventListener;
            const wrappedCompleteListeners = new WeakMap();
            const hookedOfflineAddListener = function(type, listener, options) {
                if (type === 'complete' && listener && (typeof listener === 'function' || typeof listener.handleEvent === 'function')) {
                    let wrapped = wrappedCompleteListeners.get(listener);
                    if (!wrapped) {
                        wrapped = typeof listener === 'function'
                            ? function(ev) {
                                if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                                return listener.apply(this, arguments);
                            }
                            : {
                                handleEvent: function(ev) {
                                    if (ev && ev.renderedBuffer) markReadOnlyBuffer(ev.renderedBuffer);
                                    return listener.handleEvent(ev);
                                }
                            };
                        wrappedCompleteListeners.set(listener, wrapped);
                    }
                    return origOfflineAddListener.call(this, type, wrapped, options);
                }
                return origOfflineAddListener.apply(this, arguments);
            };
            offlineProto.addEventListener = registerNative(hookedOfflineAddListener, 'addEventListener', origOfflineAddListener);
            if (origOfflineRemoveListener) {
                const hookedOfflineRemoveListener = function(type, listener, options) {
                    if (type === 'complete' && listener) {
                        const wrapped = wrappedCompleteListeners.get(listener);
                        if (wrapped) {
                            return origOfflineRemoveListener.call(this, type, wrapped, options);
                        }
                    }
                    return origOfflineRemoveListener.apply(this, arguments);
                };
                offlineProto.removeEventListener = registerNative(hookedOfflineRemoveListener, 'removeEventListener', origOfflineRemoveListener);
            }
        }
    }

    const audioCtxProto = typeof BaseAudioContext !== 'undefined'
        ? BaseAudioContext.prototype
        : (typeof AudioContext !== 'undefined' ? AudioContext.prototype : null);
    if (audioCtxProto && audioCtxProto.decodeAudioData) {
        const origDecodeAudioData = audioCtxProto.decodeAudioData;
        const hookedDecodeAudioData = function(audioData, successCallback, errorCallback) {
            const wrappedSuccess = typeof successCallback === 'function'
                ? function(decoded) {
                    markReadOnlyBuffer(decoded);
                    return successCallback.apply(this, arguments);
                }
                : undefined;
            const args = wrappedSuccess
                ? [audioData, wrappedSuccess, errorCallback]
                : arguments;
            const ret = origDecodeAudioData.apply(this, args);
            if (ret && typeof ret.then === 'function') {
                return ret.then(function(decoded) {
                    markReadOnlyBuffer(decoded);
                    return decoded;
                });
            }
            return ret;
        };
        audioCtxProto.decodeAudioData = registerNative(hookedDecodeAudioData, 'decodeAudioData', origDecodeAudioData);
    }

    if (typeof AudioBuffer !== 'undefined') {
        const origGetChannelData = AudioBuffer.prototype.getChannelData;
        const getPerturbedChannel = function(audioBuf, rawBuffer, chIdx) {
            let perBufferMap = clonedChannelCache.get(audioBuf);
            if (!perBufferMap) {
                perBufferMap = new Map();
                clonedChannelCache.set(audioBuf, perBufferMap);
            }
            if (perBufferMap.has(chIdx)) {
                return perBufferMap.get(chIdx);
            }
            const clone = new NativeFloat32Array(rawBuffer);
            const len = clone.length;
            const seed = (getDomainSeed() ^ 0xA5A5A5A5 ^ nativeImul(chIdx, 997)) >>> 0;
            const prng = createPrng(seed);
            const audioScale = getDomainAudioScale();
            for (let i = 0; i < len; i++) {
                clone[i] = clone[i] * audioScale + (prng() - 0.5) * 1e-5;
            }
            perBufferMap.set(chIdx, clone);
            recordDefense('audio', 1);
            return clone;
        };

        const hookedGetChannelData = function(channel) {
            const buffer = origGetChannelData.apply(this, arguments);
            try {
                if (buffer && readOnlyAudioBuffers.has(this)) {
                    return getPerturbedChannel(this, buffer, channel | 0);
                }
            } catch (_) {}
            return buffer;
        };
        AudioBuffer.prototype.getChannelData = registerNative(hookedGetChannelData, 'getChannelData', origGetChannelData);

        if (AudioBuffer.prototype.copyFromChannel) {
            const origCopyFromChannel = AudioBuffer.prototype.copyFromChannel;
            const hookedCopyFromChannel = function(destination, channelNumber, startInChannel) {
                origCopyFromChannel.apply(this, arguments);
                try {
                    if (destination && readOnlyAudioBuffers.has(this)) {
                        const chIdx = channelNumber | 0;
                        const raw = origGetChannelData.call(this, chIdx);
                        if (!raw) return;
                        const perturbed = getPerturbedChannel(this, raw, chIdx);
                        const start = startInChannel ? (startInChannel | 0) : 0;
                        const count = nativeMin(destination.length, nativeMax(0, perturbed.length - start));
                        for (let i = 0; i < count; i++) {
                            destination[i] = perturbed[start + i];
                        }
                    }
                } catch (_) {}
            };
            AudioBuffer.prototype.copyFromChannel = registerNative(hookedCopyFromChannel, 'copyFromChannel', origCopyFromChannel);
        }
    }

    if (typeof AudioProcessingEvent !== 'undefined' && AudioProcessingEvent.prototype) {
        const origInputBufDesc = Object.getOwnPropertyDescriptor(AudioProcessingEvent.prototype, 'inputBuffer');
        if (origInputBufDesc && origInputBufDesc.get) {
            const origGetInputBuf = origInputBufDesc.get;
            Object.defineProperty(AudioProcessingEvent.prototype, 'inputBuffer', {
                get: registerNative(function() {
                    const buf = origGetInputBuf.call(this);
                    if (buf) markReadOnlyBuffer(buf);
                    return buf;
                }, 'get inputBuffer', origGetInputBuf),
                enumerable: origInputBufDesc.enumerable,
                configurable: origInputBufDesc.configurable
            });
        }
    }

    if (typeof AnalyserNode !== 'undefined') {
        const origGetFloatFreq = AnalyserNode.prototype.getFloatFrequencyData;
        const hookedGetFloatFreq = function(array) {
            origGetFloatFreq.apply(this, arguments);
            try {
                if (array && array.length > 0) {
                    recordDefense('audio', 1);
                    const seed = (getDomainSeed() ^ 0x5A5A5A5A) >>> 0;
                    const prng = createPrng(seed);
                    for (let i = 0; i < array.length; i++) {
                        array[i] += (prng() - 0.5) * 1e-3;
                    }
                }
            } catch (_) {}
        };
        AnalyserNode.prototype.getFloatFrequencyData = registerNative(hookedGetFloatFreq, 'getFloatFrequencyData', origGetFloatFreq);

        const origGetByteFreq = AnalyserNode.prototype.getByteFrequencyData;
        const hookedGetByteFreq = function(array) {
            origGetByteFreq.apply(this, arguments);
            try {
                if (array && array.length > 0) {
                    recordDefense('audio', 1);
                    const seed = (getDomainSeed() ^ 0xC3C3C3C3) >>> 0;
                    const prng = createPrng(seed);
                    for (let i = 0; i < array.length; i++) {
                        array[i] = nativeMax(0, nativeMin(255, array[i] + (prng() < 0.5 ? 1 : -1)));
                    }
                }
            } catch (_) {}
        };
        AnalyserNode.prototype.getByteFrequencyData = registerNative(hookedGetByteFreq, 'getByteFrequencyData', origGetByteFreq);

        if (AnalyserNode.prototype.getFloatTimeDomainData) {
            const origGetFloatTime = AnalyserNode.prototype.getFloatTimeDomainData;
            const hookedGetFloatTime = function(array) {
                origGetFloatTime.apply(this, arguments);
                try {
                    if (array && array.length > 0) {
                        recordDefense('audio', 1);
                        const seed = (getDomainSeed() ^ 0x3C3C3C3C) >>> 0;
                        const prng = createPrng(seed);
                        for (let i = 0; i < array.length; i++) {
                            array[i] += (prng() - 0.5) * 1e-5;
                        }
                    }
                } catch (_) {}
            };
            AnalyserNode.prototype.getFloatTimeDomainData = registerNative(hookedGetFloatTime, 'getFloatTimeDomainData', origGetFloatTime);
        }
    }

    // --- 9. Battery API Protection ---
    if (typeof navigator !== 'undefined' && 'getBattery' in navigator) {
        const fakeBattery = {
            charging: true,
            chargingTime: 0,
            dischargingTime: Infinity,
            level: 1.0,
            addEventListener: function() {},
            removeEventListener: function() {},
            dispatchEvent: function() { return false; }
        };
        const hookedGetBattery = function() {
            return Promise.resolve(fakeBattery);
        };
        navigator.getBattery = registerNative(hookedGetBattery, 'getBattery');
    }

    const TIMER_RESOLUTION_MS = STRICT_FP_MODE ? 20 : 2;

    if (typeof Performance !== 'undefined' && Performance.prototype && Performance.prototype.now) {
        const origPerfNow = Performance.prototype.now;
        const hookedPerfNow = function() {
            const raw = origPerfNow.call(this);
            if (++timerHitsInWindow <= 10) {
                recordDefense('timers', 1);
            }
            return nativeFloor(raw / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS;
        };
        Performance.prototype.now = registerNative(hookedPerfNow, 'now', origPerfNow);
    } else if (typeof performance !== 'undefined' && performance.now) {
        const origPerfNow = performance.now;
        const hookedPerfNow = function() {
            if (++timerHitsInWindow <= 10) {
                recordDefense('timers', 1);
            }
            const raw = origPerfNow.call(performance);
            return nativeFloor(raw / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS;
        };
        performance.now = registerNative(hookedPerfNow, 'now', origPerfNow);
    }

    realmPatchers.push(function(w) {
        try {
            if (w && w.Performance && w.Performance.prototype && w.Performance.prototype.now) {
                const origWPerfNow = w.Performance.prototype.now;
                w.Performance.prototype.now = registerNative(function() {
                    return nativeFloor(origWPerfNow.call(this) / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS;
                }, 'now', origWPerfNow);
            }
        } catch (_) {}
    });

    if (typeof MediaDevices !== 'undefined' && MediaDevices.prototype.enumerateDevices) {
        const origEnumerateDevices = MediaDevices.prototype.enumerateDevices;
        const syntheticMediaDevices = new WeakMap();
        const mdiProto = typeof MediaDeviceInfo !== 'undefined' ? MediaDeviceInfo.prototype : null;
        if (mdiProto) {
            for (const prop of ['deviceId', 'kind', 'label', 'groupId']) {
                const desc = nativeGetOwnPropertyDescriptor(mdiProto, prop);
                if (desc && desc.get && desc.configurable) {
                    const origG = desc.get;
                    nativeDefineProperty(mdiProto, prop, {
                        get: registerNative(function() {
                            const synth = syntheticMediaDevices.get(this);
                            if (synth) return synth[prop];
                            return origG.call(this);
                        }, 'get ' + prop, origG),
                        enumerable: desc.enumerable,
                        configurable: desc.configurable
                    });
                }
            }
        }
        const makeSyntheticMediaDevice = function(kind) {
            const proto = mdiProto || Object.prototype;
            const obj = nativeCreate(proto);
            const data = { deviceId: '', kind: kind, label: '', groupId: '' };
            if (mdiProto) {
                syntheticMediaDevices.set(obj, data);
            } else {
                nativeDefineProperties(obj, {
                    deviceId: { value: '', enumerable: false, configurable: true },
                    kind: { value: kind, enumerable: false, configurable: true },
                    label: { value: '', enumerable: false, configurable: true },
                    groupId: { value: '', enumerable: false, configurable: true },
                    toJSON: {
                        value: registerNative(function() {
                            return { deviceId: this.deviceId, kind: this.kind, label: this.label, groupId: this.groupId };
                        }, 'toJSON'),
                        enumerable: false,
                        configurable: true
                    }
                });
            }
            return obj;
        };
        const hookedEnumerateDevices = function() {
            const fallback = function() {
                return [
                    makeSyntheticMediaDevice("audioinput"),
                    makeSyntheticMediaDevice("videoinput"),
                    makeSyntheticMediaDevice("audiooutput")
                ];
            };
            try {
                const p = origEnumerateDevices.apply(this, arguments);
                if (p && typeof p.then === 'function') {
                    return p.then(function(devices) {
                        if (Array.isArray(devices) && devices.some(function(d) { return d && typeof d.label === 'string' && d.label.length > 0; })) {
                            return devices;
                        }
                        return fallback();
                    }, function() {
                        return fallback();
                    });
                }
            } catch (_) {}
            return Promise.resolve(fallback());
        };
        MediaDevices.prototype.enumerateDevices = registerNative(hookedEnumerateDevices, 'enumerateDevices', origEnumerateDevices);
    }

