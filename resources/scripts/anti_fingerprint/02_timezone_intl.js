    // --- 3. Time Zone & Date Masking ("America/New_York" or "Europe/Moscow" for RU) ---
    const SAFE_DEFAULT_LOCALE = (() => {
        try {
            const rawLang = (typeof window !== 'undefined' && window.__TAKE_LANG__) || '/*__TAKE_NAV_LANG__*/';
            return (rawLang && rawLang.indexOf('/*') === -1) ? rawLang : 'en-US';
        } catch (_) {
            return 'en-US';
        }
    })();

    function resolveSpoofedTimezone(locale) {
        return (typeof locale === 'string' && locale.toLowerCase().startsWith('ru'))
            ? 'Europe/Moscow'
            : 'America/New_York';
    }
    const SPOOFED_TIMEZONE = resolveSpoofedTimezone(SAFE_DEFAULT_LOCALE);

    function nyOffsetMinutes(dateOrMs) {
        const t = typeof dateOrMs === 'number' ? dateOrMs : (dateOrMs && dateOrMs.getTime ? dateOrMs.getTime() : NaN);
        if (Number.isNaN(t)) return 300;
        const y = new Date(t).getUTCFullYear();
        // US DST starts second Sunday of March at 07:00 UTC (02:00 EST)
        const mar1 = Date.UTC(y, 2, 1);
        const dstStartDay = 1 + ((7 - new Date(mar1).getUTCDay()) % 7) + 7;
        const dstStart = Date.UTC(y, 2, dstStartDay, 7, 0, 0);
        // US DST ends first Sunday of November at 06:00 UTC (02:00 EDT)
        const nov1 = Date.UTC(y, 10, 1);
        const dstEndDay = 1 + ((7 - new Date(nov1).getUTCDay()) % 7);
        const dstEnd = Date.UTC(y, 10, dstEndDay, 6, 0, 0);
        return (t >= dstStart && t < dstEnd) ? 240 : 300;
    }

    function tzOffsetMinutes(tzName, dateOrMs) {
        if (tzName === 'Europe/Moscow') {
            return -180;
        }
        return nyOffsetMinutes(dateOrMs);
    }

    function nyWall(dateObj, tzName) {
        const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
        const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
        const pad2 = (n) => (n < 10 ? '0' + n : String(n));
        const activeTz = tzName || 'America/New_York';
        const off = tzOffsetMinutes(activeTz, dateObj);
        const wall = new Date(dateObj.getTime() - off * 60000);
        const yr = String(wall.getUTCFullYear()).padStart(4, '0');
        const datePart = WEEKDAYS[wall.getUTCDay()] + ' ' + MONTHS[wall.getUTCMonth()] + ' ' + pad2(wall.getUTCDate()) + ' ' + yr;
        const timeHms = pad2(wall.getUTCHours()) + ':' + pad2(wall.getUTCMinutes()) + ':' + pad2(wall.getUTCSeconds());
        const tzLabel = activeTz === 'Europe/Moscow'
            ? 'GMT+0300 (Moscow Standard Time)'
            : (off === 240 ? 'GMT-0400 (Eastern Daylight Time)' : 'GMT-0500 (Eastern Standard Time)');
        return { datePart, timePart: timeHms + ' ' + tzLabel };
    }

    function installDateAndIntlSpoof(scope, tzName, defaultLocale, wrapFn, wrapCtorFn) {
        const nativeWrap = typeof wrapFn === 'function' ? wrapFn : (fn) => fn;
        const nativeCtorWrap = typeof wrapCtorFn === 'function' ? wrapCtorFn : (fn) => fn;
        const injectTzLocale = (locales, options) => {
            const nextLocales = (locales === undefined && defaultLocale) ? defaultLocale : locales;
            if (options && typeof options === 'object' && options.timeZone !== undefined) {
                return [nextLocales, options];
            }
            const nextOptions = options ? Object.assign({}, options) : {};
            nextOptions.timeZone = tzName;
            return [nextLocales, nextOptions];
        };

        if (typeof scope.Intl !== 'undefined' && scope.Intl.DateTimeFormat) {
            const OrigDTF = scope.Intl.DateTimeFormat;
            const origResolvedOptions = OrigDTF.prototype.resolvedOptions;
            try {
                OrigDTF.prototype.resolvedOptions = nativeWrap(function() {
                    const opts = origResolvedOptions.apply(this, arguments);
                    if (!opts.timeZone || opts.timeZone === tzName) {
                        opts.timeZone = tzName;
                    }
                    return opts;
                }, 'resolvedOptions', origResolvedOptions);
                const dtfProxy = nativeCtorWrap(new Proxy(OrigDTF, {
                    construct(target, args, newTarget) {
                        const pair = injectTzLocale(args[0], args[1]);
                        return Reflect.construct(target, pair, newTarget === dtfProxy ? target : newTarget);
                    },
                    apply(target, thisArg, args) {
                        const pair = injectTzLocale(args[0], args[1]);
                        return Reflect.apply(target, thisArg, pair);
                    }
                }), 'DateTimeFormat');
                Object.defineProperty(OrigDTF.prototype, 'constructor', {
                    value: dtfProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
                Object.defineProperty(scope.Intl, 'DateTimeFormat', {
                    value: dtfProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
            } catch (_) {}
        }

        const wrapLocaleOnlyIntl = (ctorName) => {
            if (typeof scope.Intl === 'undefined' || !scope.Intl[ctorName]) return;
            const OrigCtor = scope.Intl[ctorName];
            try {
                const ctorProxy = nativeCtorWrap(new Proxy(OrigCtor, {
                    construct(target, args, newTarget) {
                        const nextArgs = Array.prototype.slice.call(args);
                        if (nextArgs.length === 0) {
                            if (defaultLocale) nextArgs.push(defaultLocale);
                        } else if (nextArgs[0] === undefined && defaultLocale) {
                            nextArgs[0] = defaultLocale;
                        }
                        return Reflect.construct(target, nextArgs, newTarget === ctorProxy ? target : newTarget);
                    },
                    apply(target, thisArg, args) {
                        const nextArgs = Array.prototype.slice.call(args);
                        if (nextArgs.length === 0) {
                            if (defaultLocale) nextArgs.push(defaultLocale);
                        } else if (nextArgs[0] === undefined && defaultLocale) {
                            nextArgs[0] = defaultLocale;
                        }
                        return Reflect.apply(target, thisArg, nextArgs);
                    }
                }), ctorName);
                if (OrigCtor.prototype) {
                    Object.defineProperty(OrigCtor.prototype, 'constructor', {
                        value: ctorProxy,
                        writable: true,
                        configurable: true,
                        enumerable: false
                    });
                }
                Object.defineProperty(scope.Intl, ctorName, {
                    value: ctorProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
            } catch (_) {}
        };
        for (const intlName of ['NumberFormat', 'Collator', 'RelativeTimeFormat', 'PluralRules', 'ListFormat', 'Segmenter', 'DisplayNames']) {
            wrapLocaleOnlyIntl(intlName);
        }

        if (typeof scope.Date !== 'undefined' && scope.Date.prototype) {
            const OrigDate = scope.Date;
            const dProto = OrigDate.prototype;
            const origGetTime = dProto.getTime;
            const origSetTime = dProto.setTime;
            const origToString = dProto.toString;
            const origToDateString = dProto.toDateString;
            const origToTimeString = dProto.toTimeString;
            const origGetUTCFullYear = dProto.getUTCFullYear;
            const origGetUTCMonth = dProto.getUTCMonth;
            const origGetUTCDate = dProto.getUTCDate;
            const origGetUTCDay = dProto.getUTCDay;
            const origGetUTCHours = dProto.getUTCHours;
            const origGetUTCMinutes = dProto.getUTCMinutes;
            const origGetUTCSeconds = dProto.getUTCSeconds;
            const origGetUTCMilliseconds = dProto.getUTCMilliseconds;

            const toWallMs = (utcMs) => utcMs - tzOffsetMinutes(tzName, utcMs) * 60000;
            const wallToUtcMs = (y, m, d, hh, mm, ss, ms) => {
                const approxUtc = OrigDate.UTC(y, m, d, hh, mm, ss, ms);
                if (Number.isNaN(approxUtc)) return NaN;
                const off1 = tzOffsetMinutes(tzName, approxUtc + tzOffsetMinutes(tzName, approxUtc) * 60000);
                return approxUtc + off1 * 60000;
            };
            const currentWallObj = (dateInst) => {
                const ms = origGetTime.call(dateInst);
                if (Number.isNaN(ms)) return null;
                return new OrigDate(toWallMs(ms));
            };

            dProto.getTimezoneOffset = nativeWrap(function() {
                const ms = origGetTime.call(this);
                return Number.isNaN(ms) ? NaN : tzOffsetMinutes(tzName, ms);
            }, 'getTimezoneOffset', dProto.getTimezoneOffset);

            dProto.toDateString = nativeWrap(function() {
                if (Number.isNaN(origGetTime.call(this))) return origToDateString.call(this);
                return nyWall(this, tzName).datePart;
            }, 'toDateString', origToDateString);

            dProto.toTimeString = nativeWrap(function() {
                if (Number.isNaN(origGetTime.call(this))) return origToTimeString.call(this);
                return nyWall(this, tzName).timePart;
            }, 'toTimeString', origToTimeString);

            dProto.toString = nativeWrap(function() {
                if (Number.isNaN(origGetTime.call(this))) return origToString.call(this);
                const w = nyWall(this, tzName);
                return w.datePart + ' ' + w.timePart;
            }, 'toString', origToString);

            for (const mName of ['toLocaleString', 'toLocaleDateString', 'toLocaleTimeString']) {
                const origLocaleFn = dProto[mName];
                if (typeof origLocaleFn === 'function') {
                    dProto[mName] = nativeWrap(function(locales, options) {
                        if (Number.isNaN(origGetTime.call(this))) {
                            return origLocaleFn.apply(this, arguments);
                        }
                        const pair = injectTzLocale(locales, options);
                        return origLocaleFn.call(this, pair[0], pair[1]);
                    }, mName, origLocaleFn);
                }
            }

            const localGetters = [
                ['getFullYear', origGetUTCFullYear],
                ['getMonth', origGetUTCMonth],
                ['getDate', origGetUTCDate],
                ['getDay', origGetUTCDay],
                ['getHours', origGetUTCHours],
                ['getMinutes', origGetUTCMinutes],
                ['getSeconds', origGetUTCSeconds],
                ['getMilliseconds', origGetUTCMilliseconds]
            ];
            for (const [name, utcFn] of localGetters) {
                dProto[name] = nativeWrap(function() {
                    const w = currentWallObj(this);
                    return w ? utcFn.call(w) : NaN;
                }, name, dProto[name]);
            }
            if (typeof dProto.getYear === 'function') {
                dProto.getYear = nativeWrap(function() {
                    const w = currentWallObj(this);
                    return w ? (origGetUTCFullYear.call(w) - 1900) : NaN;
                }, 'getYear', dProto.getYear);
            }

            const installWallSetter = (name, applyArgs) => {
                if (typeof dProto[name] !== 'function') return;
                dProto[name] = nativeWrap(function() {
                    const w = currentWallObj(this);
                    if (!w) return origSetTime.call(this, NaN);
                    const p = [
                        origGetUTCFullYear.call(w),
                        origGetUTCMonth.call(w),
                        origGetUTCDate.call(w),
                        origGetUTCHours.call(w),
                        origGetUTCMinutes.call(w),
                        origGetUTCSeconds.call(w),
                        origGetUTCMilliseconds.call(w)
                    ];
                    applyArgs(p, arguments);
                    return origSetTime.call(this, wallToUtcMs(p[0], p[1], p[2], p[3], p[4], p[5], p[6]));
                }, name, dProto[name]);
            };
            installWallSetter('setMilliseconds', (p, a) => { p[6] = Number(a[0]); });
            installWallSetter('setSeconds', (p, a) => { p[5] = Number(a[0]); if (a.length > 1) p[6] = Number(a[1]); });
            installWallSetter('setMinutes', (p, a) => { p[4] = Number(a[0]); if (a.length > 1) p[5] = Number(a[1]); if (a.length > 2) p[6] = Number(a[2]); });
            installWallSetter('setHours', (p, a) => { p[3] = Number(a[0]); if (a.length > 1) p[4] = Number(a[1]); if (a.length > 2) p[5] = Number(a[2]); if (a.length > 3) p[6] = Number(a[3]); });
            installWallSetter('setDate', (p, a) => { p[2] = Number(a[0]); });
            installWallSetter('setMonth', (p, a) => { p[1] = Number(a[0]); if (a.length > 1) p[2] = Number(a[1]); });
            installWallSetter('setFullYear', (p, a) => { p[0] = Number(a[0]); if (a.length > 1) p[1] = Number(a[1]); if (a.length > 2) p[2] = Number(a[2]); });
            installWallSetter('setYear', (p, a) => { const y = Number(a[0]); p[0] = (y >= 0 && y <= 99) ? (1900 + y) : y; });

            const LOCAL_ISO_RE = /^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,3}))?)?$/;
            try {
                const dateProxy = nativeCtorWrap(new Proxy(OrigDate, {
                    construct(target, a, newTarget) {
                        const isDirect = newTarget === dateProxy;
                        if (!a || a.length === 0) {
                            return isDirect ? new target() : Reflect.construct(target, [], newTarget);
                        }
                        if (a.length === 1) {
                            const a0 = a[0];
                            if (typeof a0 === 'string') {
                                const m = LOCAL_ISO_RE.exec(a0.trim());
                                if (m) {
                                    const msVal = wallToUtcMs(
                                        Number(m[1]), Number(m[2]) - 1, Number(m[3]),
                                        Number(m[4]), Number(m[5]), m[6] ? Number(m[6]) : 0, m[7] ? Number(m[7].padEnd(3, '0')) : 0
                                    );
                                    return isDirect ? new target(msVal) : Reflect.construct(target, [msVal], newTarget);
                                }
                            }
                            return isDirect ? new target(a0) : Reflect.construct(target, [a0], newTarget);
                        }
                        const yRaw = Number(a[0]);
                        const year = (yRaw >= 0 && yRaw <= 99) ? 1900 + Math.trunc(yRaw) : yRaw;
                        const month = Number(a[1]);
                        const day = a.length > 2 ? Number(a[2]) : 1;
                        const hr = a.length > 3 ? Number(a[3]) : 0;
                        const min = a.length > 4 ? Number(a[4]) : 0;
                        const sec = a.length > 5 ? Number(a[5]) : 0;
                        const ms = a.length > 6 ? Number(a[6]) : 0;
                        const utcMs = wallToUtcMs(year, month, day, hr, min, sec, ms);
                        return isDirect ? new target(utcMs) : Reflect.construct(target, [utcMs], newTarget);
                    },
                    apply() {
                        return new OrigDate().toString();
                    }
                }), 'Date');
                Object.defineProperty(OrigDate.prototype, 'constructor', {
                    value: dateProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });
                Object.defineProperty(scope, 'Date', {
                    value: dateProxy,
                    writable: true,
                    configurable: true,
                    enumerable: false
                });

                if (OrigDate.parse) {
                    const origDateParse = OrigDate.parse;
                    const hookedDateParse = function(dateStr) {
                        if (typeof dateStr === 'string') {
                            const m = LOCAL_ISO_RE.exec(dateStr.trim());
                            if (m) {
                                return wallToUtcMs(
                                    Number(m[1]), Number(m[2]) - 1, Number(m[3]),
                                    Number(m[4]), Number(m[5]), m[6] ? Number(m[6]) : 0, m[7] ? Number(m[7].padEnd(3, '0')) : 0
                                );
                            }
                        }
                        return origDateParse.apply(this, arguments);
                    };
                    OrigDate.parse = nativeWrap(hookedDateParse, 'parse', origDateParse);
                }
            } catch (_) {}
        }
    }

    installDateAndIntlSpoof(typeof globalThis !== 'undefined' ? globalThis : window, SPOOFED_TIMEZONE, SAFE_DEFAULT_LOCALE, registerNative, registerNativeCtor);

