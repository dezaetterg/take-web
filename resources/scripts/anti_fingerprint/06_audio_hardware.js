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

    const TIMER_RESOLUTION_MS = STRICT_FP_MODE ? 20 : 2;
    const syntheticMediaDevices = new WeakMap();
    const iceOrAudioPatched = new WeakSet();

    function applyAudioAndHardwarePatch(w) {
        if (!w) return;
        try {
            if (w.OfflineAudioCompletionEvent && w.OfflineAudioCompletionEvent.prototype) {
                const renderedDesc = nativeGetOwnPropertyDescriptor(w.OfflineAudioCompletionEvent.prototype, 'renderedBuffer');
                if (renderedDesc && renderedDesc.get) {
                    const origGetRendered = renderedDesc.get;
                    nativeDefineProperty(w.OfflineAudioCompletionEvent.prototype, 'renderedBuffer', {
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
            if (w.OfflineAudioContext && w.OfflineAudioContext.prototype) {
                offlineProtos.push(w.OfflineAudioContext.prototype);
            }
            if (w.webkitOfflineAudioContext && w.webkitOfflineAudioContext.prototype &&
                offlineProtos.indexOf(w.webkitOfflineAudioContext.prototype) === -1) {
                offlineProtos.push(w.webkitOfflineAudioContext.prototype);
            }
            for (const offlineProto of offlineProtos) {
                if (!offlineProto.startRendering) continue;
                const origStartRendering = offlineProto.startRendering;
                offlineProto.startRendering = registerNative(function() {
                    const ret = origStartRendering.apply(this, arguments);
                    if (ret && typeof ret.then === 'function') {
                        return ret.then(function(renderedBuffer) {
                            markReadOnlyBuffer(renderedBuffer);
                            return renderedBuffer;
                        });
                    }
                    return ret;
                }, 'startRendering', origStartRendering);

                const oncompleteDesc = nativeGetOwnPropertyDescriptor(offlineProto, 'oncomplete');
                if (oncompleteDesc && oncompleteDesc.set) {
                    const origGetOnComplete = oncompleteDesc.get;
                    const origSetOnComplete = oncompleteDesc.set;
                    const onCompleteHandlers = new WeakMap();
                    nativeDefineProperty(offlineProto, 'oncomplete', {
                        get: registerNative(function() {
                            if (origGetOnComplete) origGetOnComplete.call(this);
                            return onCompleteHandlers.has(this) ? onCompleteHandlers.get(this) : null;
                        }, 'get oncomplete', origGetOnComplete),
                        set: registerNative(function(handler) {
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
                        }, 'set oncomplete', origSetOnComplete),
                        enumerable: oncompleteDesc.enumerable,
                        configurable: oncompleteDesc.configurable
                    });
                }

                if (offlineProto.addEventListener) {
                    const origOfflineAddListener = offlineProto.addEventListener;
                    const origOfflineRemoveListener = offlineProto.removeEventListener;
                    const wrappedCompleteListeners = new WeakMap();
                    offlineProto.addEventListener = registerNative(function(type, listener, options) {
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
                    }, 'addEventListener', origOfflineAddListener);
                    if (origOfflineRemoveListener) {
                        offlineProto.removeEventListener = registerNative(function(type, listener, options) {
                            if (type === 'complete' && listener) {
                                const wrapped = wrappedCompleteListeners.get(listener);
                                if (wrapped) {
                                    return origOfflineRemoveListener.call(this, type, wrapped, options);
                                }
                            }
                            return origOfflineRemoveListener.apply(this, arguments);
                        }, 'removeEventListener', origOfflineRemoveListener);
                    }
                }
            }

            const audioCtxProto = (w.BaseAudioContext && w.BaseAudioContext.prototype)
                ? w.BaseAudioContext.prototype
                : (w.AudioContext ? w.AudioContext.prototype : null);
            if (audioCtxProto && audioCtxProto.decodeAudioData) {
                const origDecodeAudioData = audioCtxProto.decodeAudioData;
                audioCtxProto.decodeAudioData = registerNative(function(audioData, successCallback, errorCallback) {
                    const wrappedSuccess = typeof successCallback === 'function'
                        ? function(decoded) {
                            markReadOnlyBuffer(decoded);
                            return successCallback.apply(this, arguments);
                        }
                        : undefined;
                    const args = wrappedSuccess ? [audioData, wrappedSuccess, errorCallback] : arguments;
                    const ret = origDecodeAudioData.apply(this, args);
                    if (ret && typeof ret.then === 'function') {
                        return ret.then(function(decoded) {
                            markReadOnlyBuffer(decoded);
                            return decoded;
                        });
                    }
                    return ret;
                }, 'decodeAudioData', origDecodeAudioData);
            }

            if (w.AudioBuffer && w.AudioBuffer.prototype) {
                const abProto = w.AudioBuffer.prototype;
                const origGetChannelData = abProto.getChannelData;
                const getPerturbedChannel = function(audioBuf, rawBuffer, chIdx) {
                    let perBufferMap = clonedChannelCache.get(audioBuf);
                    if (!perBufferMap) {
                        perBufferMap = new Map();
                        clonedChannelCache.set(audioBuf, perBufferMap);
                    }
                    if (perBufferMap.has(chIdx)) {
                        return perBufferMap.get(chIdx);
                    }
                    const F32Ctor = w.Float32Array || NativeFloat32Array;
                    const clone = new F32Ctor(rawBuffer);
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

                abProto.getChannelData = registerNative(function(channel) {
                    const buffer = origGetChannelData.apply(this, arguments);
                    try {
                        if (buffer && readOnlyAudioBuffers.has(this)) {
                            return getPerturbedChannel(this, buffer, channel | 0);
                        }
                    } catch (_) {}
                    return buffer;
                }, 'getChannelData', origGetChannelData);

                if (abProto.copyFromChannel) {
                    const origCopyFromChannel = abProto.copyFromChannel;
                    abProto.copyFromChannel = registerNative(function(destination, channelNumber, startInChannel) {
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
                    }, 'copyFromChannel', origCopyFromChannel);
                }
            }

            if (w.AudioProcessingEvent && w.AudioProcessingEvent.prototype) {
                const origInputBufDesc = nativeGetOwnPropertyDescriptor(w.AudioProcessingEvent.prototype, 'inputBuffer');
                if (origInputBufDesc && origInputBufDesc.get) {
                    const origGetInputBuf = origInputBufDesc.get;
                    nativeDefineProperty(w.AudioProcessingEvent.prototype, 'inputBuffer', {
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

            if (w.AnalyserNode && w.AnalyserNode.prototype) {
                const anProto = w.AnalyserNode.prototype;
                if (anProto.getFloatFrequencyData) {
                    const origGetFloatFreq = anProto.getFloatFrequencyData;
                    anProto.getFloatFrequencyData = registerNative(function(array) {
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
                    }, 'getFloatFrequencyData', origGetFloatFreq);
                }
                if (anProto.getByteFrequencyData) {
                    const origGetByteFreq = anProto.getByteFrequencyData;
                    anProto.getByteFrequencyData = registerNative(function(array) {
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
                    }, 'getByteFrequencyData', origGetByteFreq);
                }
                if (anProto.getFloatTimeDomainData) {
                    const origGetFloatTime = anProto.getFloatTimeDomainData;
                    anProto.getFloatTimeDomainData = registerNative(function(array) {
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
                    }, 'getFloatTimeDomainData', origGetFloatTime);
                }
                if (anProto.getByteTimeDomainData) {
                    const origGetByteTime = anProto.getByteTimeDomainData;
                    anProto.getByteTimeDomainData = registerNative(function(array) {
                        origGetByteTime.apply(this, arguments);
                        try {
                            if (array && array.length > 0) {
                                recordDefense('audio', 1);
                                const seed = (getDomainSeed() ^ 0x69696969) >>> 0;
                                const prng = createPrng(seed);
                                for (let i = 0; i < array.length; i++) {
                                    array[i] = nativeMax(0, nativeMin(255, array[i] + (prng() < 0.5 ? 1 : -1)));
                                }
                            }
                        } catch (_) {}
                    }, 'getByteTimeDomainData', origGetByteTime);
                }
            }

            if (w.navigator && 'getBattery' in w.navigator) {
                const fakeBattery = {
                    charging: true,
                    chargingTime: 0,
                    dischargingTime: Infinity,
                    level: 1.0,
                    addEventListener: function() {},
                    removeEventListener: function() {},
                    dispatchEvent: function() { return false; }
                };
                w.navigator.getBattery = registerNative(function() {
                    return w.Promise ? w.Promise.resolve(fakeBattery) : Promise.resolve(fakeBattery);
                }, 'getBattery');
            }

            if (w.Performance && w.Performance.prototype && w.Performance.prototype.now) {
                const origPerfNow = w.Performance.prototype.now;
                w.Performance.prototype.now = registerNative(function() {
                    const raw = origPerfNow.call(this);
                    if (++timerHitsInWindow <= 10) {
                        recordDefense('timers', 1);
                    }
                    return nativeFloor(raw / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS;
                }, 'now', origPerfNow);
            } else if (w.performance && w.performance.now) {
                const origPerfNow = w.performance.now;
                w.performance.now = registerNative(function() {
                    if (++timerHitsInWindow <= 10) {
                        recordDefense('timers', 1);
                    }
                    const raw = origPerfNow.call(w.performance);
                    return nativeFloor(raw / TIMER_RESOLUTION_MS) * TIMER_RESOLUTION_MS;
                }, 'now', origPerfNow);
            }

            if (w.MediaDevices && w.MediaDevices.prototype && w.MediaDevices.prototype.enumerateDevices) {
                const origEnumerateDevices = w.MediaDevices.prototype.enumerateDevices;
                const mdiProto = w.MediaDeviceInfo ? w.MediaDeviceInfo.prototype : null;
                if (mdiProto && !iceOrAudioPatched.has(mdiProto)) {
                    iceOrAudioPatched.add(mdiProto);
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
                    if (typeof mdiProto.toJSON === 'function') {
                        const origToJson = mdiProto.toJSON;
                        mdiProto.toJSON = registerNative(function() {
                            const synth = syntheticMediaDevices.get(this);
                            if (synth) {
                                return {
                                    deviceId: synth.deviceId,
                                    kind: synth.kind,
                                    label: synth.label,
                                    groupId: synth.groupId
                                };
                            }
                            return origToJson.call(this);
                        }, 'toJSON', origToJson);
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
                w.MediaDevices.prototype.enumerateDevices = registerNative(function() {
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
                    return w.Promise ? w.Promise.resolve(fallback()) : Promise.resolve(fallback());
                }, 'enumerateDevices', origEnumerateDevices);
            }
        } catch (_) {}
    }

    if (typeof window !== 'undefined') applyAudioAndHardwarePatch(window);
    realmPatchers.push(applyAudioAndHardwarePatch);

