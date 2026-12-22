# Архитектура приватности и безопасности TakeWeb (`0.2.1-beta`)

[English version](PRIVACY.md)

Документ описывает механизмы приватности и изоляции в `TakeWeb 0.2.1-beta`, а также их реальные ограничения и компромиссы совместимости.

## Модель угроз и статус бета-версии

> **Важно: бета-статус и границы защиты**
>
> TakeWeb - не замена Tor Browser и не инструмент формальной анонимности. Сайты и провайдер по-прежнему видят реальный публичный IP, если не используется VPN или прокси. Часть защиты работает через UserScript в WebKitGTK, поэтому сложные anti-bot и anti-fraud системы могут распознавать особенности WebKitGTK или конфликтовать с отдельными функциями.

```text
+-----------------------------------------------------------------------+
|                            Веб-приложения                             |
+-----------------------------------+-----------------------------------+
                                    |
                    +---------------+---------------+
                    |                               |
          [Блокируется / чистится]          [Маскируется / шум]
          * Утечки IP в WebRTC              * HTML5 Canvas readback
          * Сторонние cookie                * WebGL vendor / renderer
          * Трекеры (фильтры и контент)     * Буферы AudioContext
          * Трекинговые параметры в URL     * ClientRects / шрифты
                    |                               |
                    +---------------+---------------+
                                    |
                        +-----------v-----------+
                        |   Усиленный стек TLS  |
                        |   Только TLS 1.2+     |
                        +-----------------------+
```

---

## 1. Блокировка трекинга и защита контура

### Утечки IP через WebRTC
При включённом anti-fingerprinting (`anti_fingerprint/*.js`):
- Из SDP и ICE-кандидатов вырезаются локальные адреса (RFC 1918, `127.0.0.0/8`, link-local, unique-local IPv6) и `.local` mDNS-имена во всех методах (`createOffer`, `createAnswer`, `setLocalDescription`, геттер/сеттер `onicecandidate` через `WeakMap`, `EventTarget.prototype.addEventListener`/`removeEventListener`).
- `MediaDeviceInfo.prototype` скрывает реальные `deviceId` и `groupId` (`""`) до выдачи разрешения на камеру/микрофон.
- Примечание: внешний IP через STUN (`srflx`) при включённом WebRTC по-прежнему может определяться сервером - для полного отключения WebRTC включите защиту WebRTC в настройках (`webrtc_protection = true`) на уровне движка WebKit или используйте VPN.

### Cookie, HTTPS-Only и изоляция хранилища
- **Предотвращение отслеживания и cookie:** в стандартных профилях (`Balanced`, `Strict`, `Maximum`) включён WebKit Intelligent Tracking Prevention (ITP), а политика cookie по умолчанию установлена в `no_third_party`.
- **HTTPS-Only:** принудительно обновляет `http://` (без учёта регистра схемы) на прямых переходах, редиректах, `GET`-формах, JS-навигациях, сабфреймах и auth/OAuth-адресах, а также блокирует небезопасную отправку `POST`-форм.
- **Приватные окна и блокировка сессии:** приватные окна используют эфемерный `NetworkSession` в ОЗУ с отдельным ротируемым `private_session_secret` и `private_bridge_token` (отпечатки не связываются с обычным профилем); `--private <url>` передаётся в уже запущенный экземпляр через `HANDLES_COMMAND_LINE` и включает эфемерный режим до открытия ссылок; `Ctrl+Shift+P` переключает приватный режим, а `Ctrl+Shift+L` блокирует и закрывает приватную сессию; каталоги и файлы профилей создаются с правами `0700`/`0600`; `PrivateSessionGuard` служит экранной блокировкой интерфейса в ОЗУ (защита от подглядывания за открытым экраном, без шифрования ОЗУ `WebKitWebProcess`), выносит PBKDF2-HMAC-SHA256 на базе RustCrypto (`600 000` итераций в release, `pbkdf2` + `sha2` + `subtle`) в фоновые потоки без блокировки UI, применяет экспоненциальную задержку после 3 ошибок, зануление секретов через `zeroize` и слушает интерфейсы блокировки экрана D-Bus.
- **Изоляция схем и обоев:** `take://` зарегистрирована как `display_isolated` + `local` с `Cross-Origin-Resource-Policy: same-origin`. Кастомные обои стартовой страницы проверяются на размер, magic-байты и IHDR-лимиты и отдаются раздельно через `take://start/custom_wallpaper` (`0o600` на диске, запрет в эфемерном режиме) и `take://start/private_custom_wallpaper` (только RAM, только в эфемерных вкладках). `take-bergamot://` проверяет точный хост `take://translator` и CORS, а `take://test-suite` работает только с `--test-suite` (только debug-сборки).
- **Защита навигации, загрузок и диалогов:** переходы со страниц на `file://`/`take://` блокируются при клике, средней кнопке мыши, контекстном меню и `window.open("")`. Диалог выбора файла проверяет активную вкладку/панель и режим и выводит домен-источник в заголовке. Страница ошибки применяет строгий CSP и `data-*` атрибуты без inline-обработчиков. Имена загрузок усекаются по границе UTF-8 символов с проверкой путей (`symlink_metadata`/`canonicalize`), а PWA `.desktop` экранируют спецсимволы Freedesktop.

### Сетевой блокировщик трекеров и IPC
- Блокировка рекламы и трекеров работает на `adblock-rust` (`~179k` встроенных правил из EasyList, EasyPrivacy, Peter Lowe, uBlock и RUAdList), разделённом на ленивый `network.dat` в `libtakeweb_web_extension.so` и фоновый `cosmetic.dat` в UI-процессе, совместно с косметическим скрытием (`cosmetic_filter.js`) и лёгким `scriptlet_for_url()` на `LoadEvent::Committed`.
- Внутренние IPC-обработчики (`takeCosmetic`, `trackerBlocked`, `fingerprintDefended`, `settingsChange`, `takeAction`, `takeMedia`, `takeTranslate`, `takeReaderMode`) изолированы в мире `takeweb-ipc` с CSPRNG-токенами, лимитами размера JSON и ограничением частоты.
- Счётчики заблокированных трекеров вкладки ограничены 512 доменами и пишутся через очередь `AsyncDb`. Опция `adblock_auto_update` выключена по умолчанию (включается вручную в настройках) и при включении скачивает списки фильтров потоково с лимитом `25 МБ` не чаще раза в 48 часов; автоматической проверки обновлений приложения при запуске нет.

### Очистка URL от меток слежения
Перед навигацией и при копировании ссылок в [`crates/takeweb-privacy/src/url_cleaner.rs`](crates/takeweb-privacy/src/url_cleaner.rs) (поиск O(1) через `HashSet`, лимит 16 КБ на URL) удаляются:
- По префиксу: все `utm_*` (`utm_source`, `utm_medium`, `utm_campaign`, `utm_content`, `utm_term`, `utm_id` и др.).
- Точные параметры: `gclid`, `gbraid`, `wbraid`, `_ga`, `_gl`, `gad_source`, `gclsrc`, `dclid`, `fbclid`, `igshid`, `fref`, `yclid`, `ymclid`, `_openstat`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, `_hsenc`, `_hsmi`, `vero_id`, `vero_conv`, `mkt_tok`, `zanpid`, `wickedid`, `irclickid`, `ref_src`, `ref_url`, `from_source`.
- Функциональные параметры (включая OAuth) и `#`-фрагменты сохраняются.

---

## 2. Маскировка отпечатков и режимы защиты

При запуске генерируется 256-битный CSPRNG-ключ сессии из `/dev/urandom` (плюс отдельный ротируемый ключ для приватных окон). В настройках (`take://settings`) доступны четыре пресета приватности и два режима anti-fingerprinting (`Balanced` по умолчанию, `Strict` опционально):

### Пресеты приватности (`take://settings`)
- **Basic:** включён Adblock; HTTPS-Only, Anti-FP, Strict Anti-FP, Letterboxing, стандартизация языка, ITP, блокировка автовоспроизведения и защита WebRTC выключены; cookie - `always`; JavaScript включён.
- **Balanced (по умолчанию):** включены Adblock, HTTPS-Only, Anti-FP и ITP; cookie - `no_third_party`; Strict Anti-FP, Letterboxing, стандартизация языка, блокировка автовоспроизведения и защита WebRTC выключены; JavaScript включён.
- **Strict:** все меры `Balanced` плюс Strict Anti-FP, Letterboxing, стандартизация языка (`en-US`), блокировка автовоспроизведения и защита WebRTC; cookie - `no_third_party`; JavaScript включён.
- **Maximum:** все меры `Strict`, политика cookie `never`, JavaScript выключен.
- Ручное изменение любого отдельного тумблера переводит индикатор в режим **Custom**.

### `Balanced` и `Strict` Anti-Fingerprinting
- **Balanced (`STRICT_FP_MODE = false`):**
  - Защищает Canvas (`toDataURL`, `toBlob`, `getImageData`, `isPointInPath`, `<= 2x2` WebP и серии `1x1`/`4x4`, плюс `OffscreenCanvas.convertToBlob` в воркерах).
  - Защищает WebGL (`readPixels` через кросс-контекстные буферы `ArrayBuffer.isView` и WebGL2 `PIXEL_PACK_BUFFER` `getBufferSubData`).
  - Защищает AudioContext (`getChannelData`, `copyFromChannel` с защитой от повторных вызовов и нулевых буферов, `AnalyserNode` включая `getByteTimeDomainData`, `OfflineAudioContext`, `ScriptProcessorNode`).
  - Маскирует WebRTC (`getStats()` с сохранением прототипа `RTCStatsReport`), `navigator.hardwareConcurrency`, согласованные `plugins`/`mimeTypes`/`pdfViewerEnabled`, WebIDL `MediaDeviceInfo.toJSON`, User-Agent / `platform`, форматирование `en-US` в `.toLocaleString()`, touch-API, прототипную изоляцию `Worker`/`SharedWorker`/вложенных воркеров (`srcdoc`/`about:blank` + навигации в iframe) и `FontFaceSet.prototype.check` / `queryLocalFonts`.
  - Сохраняет системный часовой пояс, нативные `screen` / `devicePixelRatio` / `matchMedia` и быстрый синхронный доступ к геометрии DOM (`offsetWidth`, `getBoundingClientRect`).
- **Strict (`STRICT_FP_MODE = true`):**
  - Использует нативный `time-zone-override="UTC"` на `WebContext` WebKitGTK (без подмены `LC_ALL`), оборачивает `Temporal.*.prototype.toLocaleString()`, убирает `Proxy(Date)` (устраняя утечки `user-script` в стеке нативных исключений), приводит `Intl`/`Date`/`Temporal`/воркеры к `UTC`, огрубляет `performance.now()`, `Date.now()`, `Temporal.Now.instant()`, `PerformanceResourceTiming`, `PerformanceNavigationTiming`, `AnimationTimeline.currentTime` и `Date.now()` в воркерах до `20 мс` (примечание: `+new Date()` остаётся на `1 мс`), а также нормализует `Screen` / `devicePixelRatio = 1` / `ScreenOrientation` / JS `window.matchMedia` (с ограничением снизу по размеру viewport).
  - Расширяет `HW_CORE_POOL` до `[2, 4, 6, 8, 10, 12, 16, 24]`, пересекает `getSupportedExtensions()` с реально поддерживаемыми GPU-расширениями WebGL (без `claimedButNull`), скрывает `AudioWorklet` и `AudioWorkletNode` и включает доменную фильтрацию подмножества плагинов.
  - Включает многописьменные и вертикальные пробы Font Shield (латиница, кириллица, CJK, арабский, математические символы, эмодзи) с событийной/DOM инвалидацией кэша (`DOMTokenList`, `dataset`, `className`/`id`, атрибуты, `<style>`, `CSSStyleSheet`, `document.fonts`) и `MutationObserver`-невидимой санитизацией `<style>` и inline-шрифтов для `offsetWidth`, `offsetHeight`, `clientWidth`, `clientHeight`, `getBoundingClientRect`, `getClientRects`, `Range.prototype` и `measureText`.

### Нативные флаги движка WebKitGTK (`WebKitFeature`)
Там, где в апстриме WebKitGTK есть готовые C++ переключатели ([`configure_engine_features`](src/browser/engine/mod.rs)), TakeWeb выставляет их напрямую в движке вместо одних JS-обёрток:
- **Защищённые вкладки (`Balanced` и `Strict`):** отключает `ShouldAllowUserInstalledFonts`, `EnumeratingVisibleNetworkInterfaces`, `ExposeCaptureDevicesAfterCapture` и `ExposeDefaultSpeakerAsSpecificDevice`; включает `GlobalPrivacyControl` и `VerifyWindowOpenUserGestureFromUIProcess`.
- **Общие меры безопасности и экономии фона (`Hardened` и `Compat`):** включает `BlobFileAccessEnforcement`, `ContentDispositionAttachmentSandbox`, `HiddenPageDOMTimerThrottlingAutoIncreases` и `ShouldDropNearSuspendedAssertionAfterDelay`.
- **Только режим `Strict`:** отключает `GamepadVibrationActuator` и `BeaconAPI` на уровне движка (при исключении совместимости для домена они остаются включёнными); `navigator.getGamepads()` и `speechSynthesis.getVoices()` маскируются anti-fingerprint слоем без нативного переключения флагов, чтобы смена профилей `WebKitSettings` не вызывала краш OAuth-попапов в WebKitGTK.

### Конкретные подставляемые значения
- **User-Agent и платформа:** согласованы с Linux WebKitGTK (`Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15` и `Linux x86_64`) без расхождения с `MacIntel`.
- **Canvas:** детерминированный PRNG-шум на основе домена и сессионного ключа поверх закэшированных при старте примордиалов (устойчив к подмене `createElement`) на всех экспортах и малых пробах.
- **WebGL:** сохраняется стандартный маскированный профиль WebKitGTK на Linux (`gl.VENDOR` = `WebKit`, `gl.RENDERER` = `WebKit WebGL`, `WEBGL_debug_renderer_info` = `Apple Inc.` / `Apple GPU`, отдаётся только после явного `getExtension('WEBGL_debug_renderer_info')` с разделением enum WebGL1/WebGL2), прототипный `WebGLShaderPrecisionFormat` в окнах и воркерах, лимиты (`16384`) и шум в `readPixels` / PBO.
- **AudioContext:** детерминированная пертурбация копий буферов в `AudioBuffer`, `AnalyserNode` и `OfflineAudioContext` (`startRendering` и геттер/сеттер `oncomplete`) на кэшированных примордиалах.
- **Аппаратные поля, плагины и ОЗУ:** `navigator.hardwareConcurrency` выбирается по доменному seed из `[4, 6, 8, 12, 16]` в `Balanced` или `[2, 4, 6, 8, 10, 12, 16, 24]` в `Strict`; `Navigator.prototype.deviceMemory` удаляется; `navigator.plugins` (5 PDF-записей), `navigator.mimeTypes` (2 PDF-типа) и `navigator.pdfViewerEnabled` (`true`) отдаются через WebIDL-геттеры прототипов и cross-realm проверку.
- **Экран, тач, время и локаль:** экран `1920x1080`, `matchMedia` с поддержкой MQ4-диапазонов, списков через запятую, `color` и динамической ориентации viewport; `maxTouchPoints = 0`, `TouchEvent` удалён; в `Balanced` - системная таймзона, в `Strict` - `UTC`; при включённой стандартизации языка `Intl.*`, `Date.prototype.toLocale*`, `Number.prototype.toLocaleString`, `BigInt.prototype.toLocaleString` и `String.prototype.localeCompare` приводятся к `en-US`.
- **Воркеры, stealth-обёртки и HTTP-заголовки:** прототипные обёртки `Worker`/`SharedWorker` без `Proxy`-ловушек и kill-switch получают только 32-битный `DOMAIN_SEED`, разрешают относительные `fetch`/`XHR` URL и оборачивают вложенных воркеров до глубины 8 (`SecurityError` выше 8). Обёртки воспроизводят многострочный формат JSC `Function.prototype.toString` (`\n    [native code]\n`) в том числе после навигаций вложенных `srcdoc`/`about:blank`/HTTP iframe, точную арность, WebIDL brand-checks `this` и квантование `ClientRects` с шагом `1/64 px`. В `libtakeweb_web_extension.so` верхнеуровневые `http://`-переходы без `Sec-Fetch-Dest` учитываются симметрично HTTPS.
- **Системные шрифты (`fontconfig`):** изолированная конфигурация загружается внутри `WebKitWebProcess` через `FcConfigParseAndLoad`/`FcConfigSetCurrent` без установки `FONTCONFIG_FILE` в env, скрывая пользовательские каталоги шрифтов (`~/.fonts`, `~/.local/share/fonts`).

### Исключения совместимости по сайтам
- **Take Shield:** через иконку щита в адресной строке можно раздельно отключать блокировщик контента и anti-FP для каждого домена.
- **Приватные окна:** исключения в приватной сессии хранятся только в ОЗУ (`private_fp_disabled_domains`) и очищаются после закрытия всех приватных вкладок.
- **Исключения OAuth по умолчанию:** новый профиль добавляет исключения только для anti-FP (блокировщик рекламы остаётся включённым) для `accounts.google.com` и `appleid.apple.com`, чтобы OAuth-вход работал из коробки; исключения ограничены хостом верхнего уровня (`getTopLevelFrameHostname()`), поэтому сторонние OAuth-фреймы (например, Google One Tap) на обычных сайтах остаются под защитой. Оба исключения можно удалить в настройках.
- **Баннер для Facebook:** на `facebook.com` предлагается быстрое добавление исключения anti-FP для домена или скрытие уведомления.

---

## 3. Настройка TLS (`HARDENED_TLS_PRIORITY`)

Для сетевого стека GIO / libsoup задаётся строка приоритетов GnuTLS в [`src/browser/network.rs`](src/browser/network.rs#L19):

```text
NORMAL:-VERS-ALL:+VERS-TLS1.3:+VERS-TLS1.2
```

- **Протоколы:** только `TLS 1.2` и `TLS 1.3` (`SSL 3.0`, `TLS 1.0`, `TLS 1.1` отключены).
- **Шифры и обмен ключами:** используется стандартный порядок шифров и подписей GnuTLS `NORMAL` для совместимости с серверами TLS 1.2 и чтобы не создавать уникальный для TakeWeb JA3/JA4-отпечаток.
- **Прокси и песочница Flatpak:** настроенный прокси (`HTTP`/`SOCKS5`/`socks5h`) применяется и к WebKit-сессиям, и ко всем внутренним клиентам `libsoup` (проверка обновлений, списки фильтров, загрузка моделей Bergamot). `socks5://` и `socks4://` автоматически переводятся в `socks5h://` и `socks4a://`, чтобы DNS шёл через прокси. Невалидный или пустой URL в режиме `custom` завершается fail-closed через `http://127.0.0.1:0` без отката на прямое соединение. В Flatpak-сборке загрузки идут в `~/Downloads`, у песочницы `rw`-доступ к этой директории (`--filesystem=xdg-download:create`), а интеграция с блокировкой экрана работает через `--system-talk-name=org.freedesktop.login1`.
- **Дополнительная защита и пределы движка:** косметические правила применяются через нативный `UserStyleSheet` (без тега `<style data-take-cosmetic>` в DOM). Когда загружен `libtakeweb_web_extension.so`, нативный `UserContentFilter` содержит только 24 правила Private Network Access без дизъюнкций (`.local`, `.internal`, `.lan`, RFC 1918, loopback включая `127.x` и `0x7f*`, link-local, `100.64.0.0/10`, `fe80::/10`, `fc00::/7`, `::ffff:*`) и остаётся активным даже при выключенном AdBlock — благодаря этому все заблокированные трекеры на страницах, во фреймах и воркерах точно учитываются `adblock-rust` в щите и `take://trackers`; `default_rules.json` подключается только как fallback, если WebExtension недоступен. При включении режима прокси `custom` защита WebRTC активируется автоматически, чтобы исключить утечку внешнего IP мимо прокси. В `compat_settings` отключены автоматические попапы на доменах-исключениях. `ws://`/`wss://` проходят через `adblock-rust`, HTTPS-Only и JS-защиту конструктора `WebSocket` (блокировка public→LAN и апгрейд `ws://` → `wss://` на `https:`-страницах). В `Strict` `domainSeed` привязан к расширенному списку мультиарендных суффиксов `eTLD+1`; обёртки и воркеры очищают `user-script:`/`blob:`/`importScripts` (и ведущую строку `@[native code]`) из `Error.stack`; `blob:`-URL Dedicated Worker отзывается сразу внутри воркера, а `fetch`/`XHR`/`importScripts` по внутренним bootstrap-blob блокируются и в воркерах, и в main/iframe-контекстах (вложенные воркеры — fail-closed при `SecurityError`); шум Canvas/WebGL использует полный 8-битный `hashColor` со сдвигом `±1` по одному каналу (ломает `& 0xFE`, коллизии соседних цветов и `3×3`/`4×4` медиану, 0 артефактов на однотонной заливке, согласованность `subrect`/`1×1`/`2×2`/Worker); аудио-защита добавляет 2-tap FIR-наклон, плавную низкочастотную деформацию и покадровый джиттер для активных сэмплов (`> 1e-12`) плюс шум в `DynamicsCompressorNode.reduction` (ломает `sum1/sum2` и нормализованный high-pass, не трогая тишину); закрыты `RTCIceTransport` и `icecandidateerror`; в Font Shield закрыты `var()`, `getComputedStyle` (`width`/`height`/`inlineSize`/`blockSize`, включая псевдоэлементы `::before`/`::after`), `@font-face { src: local(...) }` (`<style>`, `CSSStyleSheet`, `new FontFace`) и `OffscreenCanvas` (main + Worker); `matchMedia` поддерживает рекурсивные MQ4 `not`/`and`/`or`, 3-частные диапазоны и доп. свойства; `+new Date()` / `Date.prototype` (включая `set*`-сдвиги, без `Proxy(Date)` и без порчи будущих синтетических дат) и `File.lastModified` огрубляются до `20 мс`; `outerWidth`/`outerHeight` у iframe совпадают с верхним окном; под `Strict` `CSP: worker-src 'self'` отдаётся стандартное пустое `ErrorEvent('error')`; доступен опциональный режим без JIT (`JSC_useJIT=0`). Пределы самого WebKitGTK: узнаваемость сетевого стека GnuTLS/libsoup3, общее состояние HSTS/TLS tickets, отсутствие встроенных DoH/ECH и OOPIF `SiteIsolation`, DNS-rebinding для PNA, CNAME-cloaking, нативные CSS `@media` без JS и дефолтные верхнеуровневые исключения OAuth (`accounts.google.com`, `appleid.apple.com`).

---

## 4. Проверка и ограничения

1. **Автоматические тесты (`cargo test --workspace` - 333 теста: `288` модульных + `3` CLI-интеграционных `takeweb`, `34` `takeweb-privacy`, `8` `takeweb-web-extension`):**
   - Очистка URL, O(1)-поиск, лимит 16 КБ от DoS и сохранение OAuth/фрагментов (`takeweb_privacy::url_cleaner::tests`, `tracker_classify::tests`, `adblock_engine::tests`).
   - Scoping заголовков plain `http://` vs subresources (`takeweb-web-extension`), TLS-приоритеты, HTTPS-Only + сессионные исключения TLS, CSP на странице ошибки, изоляция `take://` + проверка хоста `take://translator` для Bergamot, безопасность имён загрузок, диалога выбора файлов, PWA `.desktop` и состояние нативных `WebKitFeature` в профилях Balanced, Compat и Strict.
   - Кэширование примордиалов, арность и формат обёрток JSC, изоляция воркеров (`DOMAIN_SEED`), детект iframe через `CustomEvent` независимо от нативного GPC, WebIDL-геттеры `plugins`/`mimeTypes`/`pdfViewerEnabled`, `ClientRects`, Audio/Canvas/WebGL/WebRTC, приватные исключения и `PrivateSessionGuard` (lockout/zeroize).
   - Неголодающая очередь `AsyncDb` и изоляция таблиц SQLite.
2. **Живой аудит движка WebKitGTK (`scripts/verify_privacy.sh` / `benchmarks/privacy_stress_audit.py`):**
   - Проверяет в реальном WebKitGTK 6 (`Balanced`, `Strict`, включая `UTC`-изоляцию воркеров, и HTTP Worker/CSP) нативные флаги `WebKitFeature`, пробы Canvas `1x1`/`4x4`/`2x2` WebP, кросс-контекстный `readPixels`, `copyFromChannel` / `getByteTimeDomainData`, `MediaDeviceInfo.toJSON`, согласованность `plugins`/`mimeTypes`/`pdfViewerEnabled`, same-tick DOM-инвалидацию Font Shield, изоляцию `Worker`/`SharedWorker` под строгим CSP и kill-switch, cross-frame `Function.prototype.toString` через навигации, `Date.parse` и пропускную способность DOM/Rect.
3. **Публичные чекеры и ограничения:**
   - Проверен на EFF [Cover Your Tracks](https://coveryourtracks.eff.org) (`assets/screenshots/privacy_test.png`), [BrowserLeaks](https://browserleaks.com) (сессионная ротация хэшей Canvas/WebGL, `No Leak` WebRTC, GPC `true`) и [CreepJS](https://abrahamjuliot.github.io/creepjs/) (`0% stealth`, `0% headless`, новый FP ID на каждую сессию).
   - **Ограничение:** веб-чекеры и внутренние авто-аудиты не являются формальной криптографической сертификацией; в режиме Strict CSS-медиазапросы `<style> @media` отражают реальный viewport движка независимо от `window.matchMedia`, а сайты со специфичными поведенческими пробами WebKit или корреляцией по реальному IP всё ещё могут различать сессии.
