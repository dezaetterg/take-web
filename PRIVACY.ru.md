# Архитектура приватности и безопасности TakeWeb (`0.1.2-beta`)

[English version](PRIVACY.md)

Документ описывает механизмы приватности и сетевой защиты в `TakeWeb 0.1.2-beta`, а также их реальные ограничения и компромиссы совместимости.

## Модель угроз и статус бета-версии

> **Важно: бета-статус и границы защиты**
>
> TakeWeb — не замена Tor Browser и не даёт формальной анонимности. Сайты и ваш провайдер по-прежнему видят реальный публичный IP, если вы не используете VPN или прокси. Часть защиты работает через UserScript в WebKitGTK, поэтому сложные anti-bot и anti-fraud системы могут либо детектировать особенности WebKitGTK, либо тормозить и конфликтовать с отдельными функциями (для этого встроены исключения на сайт).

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
          * Трекеры (WebKit Content Filter) * Буферы AudioContext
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
При включённом anti-fingerprinting (`anti_fingerprint/*.js`) из SDP и ICE-кандидатов вырезаются локальные адреса (RFC 1918, `127.0.0.0/8`, link-local, unique-local IPv6) и `.local` mDNS-имена во всех методах (`createOffer`, `createAnswer`, `setLocalDescription`, геттер+сеттер `onicecandidate` через `WeakMap`, `EventTarget.prototype.addEventListener`/`removeEventListener`), а `MediaDeviceInfo.prototype` скрывает реальные `deviceId`/`groupId` (`""`) до выдачи разрешения сайту. При этом внешний IP через STUN (`srflx`) при включённом WebRTC по-прежнему может определяться сервером — для полного отключения WebRTC включите защиту WebRTC в настройках (`webrtc_protection = true`) на уровне движка WebKit или используйте VPN.

### Cookie, HTTPS-Only и изоляция хранилища
- По умолчанию включён WebKit Intelligent Tracking Prevention (ITP) и политика cookie `no_third_party`.
- **HTTPS-Only:** принудительно апгрейдит `http://` (без учёта регистра схемы) на прямых переходах, редиректах, `GET`-формах, JS-навигациях, сабфреймах и auth/OAuth-адресах, а также блокирует небезопасную отправку `POST`-форм при включённом HTTPS-Only.
- **Приватный режим и изоляция сессий:** приватные окна используют эфемерный `NetworkSession` в ОЗУ с отдельным ротируемым `private_session_secret` и `private_bridge_token` (отпечатки не связываются с обычным профилем); флаг CLI `--private <url>` включает приватный режим **до** открытия ссылок; каталоги и файлы профилей создаются с правами `0700`/`0600`; `PrivateSessionGuard` (`Ctrl+Shift+L`) использует PBKDF2-HMAC-SHA256 (`600 000` итераций в release), экспоненциальную задержку перебора после 3 ошибок, зануление секретов через `write_volatile` и явные интерфейсы экранов блокировки в D-Bus.
- **Изоляция схем, загрузок и страниц ошибок:** `take://` зарегистрирована как `display_isolated` + `local` с заголовком `Cross-Origin-Resource-Policy: same-origin` (кастомные обои стартовой страницы декодируются с лимитами размера/magic-байтов/IHDR против pixel-bomb и раздаются раздельно через `take://start/custom_wallpaper` с правами `0o600` и запретом для эфемерных вкладок, и `take://start/private_custom_wallpaper` только в RAM); `take-bergamot://` проверяет точный хост `take://translator` и CORS; `take://test-suite` открывается только при `--test-suite`; переходы на `file://`/`take://` блокируются в том числе через среднюю кнопку мыши, контекстное меню и `window.open("")`; диалог выбора файла проверяет активную вкладку/панель и режим и показывает домен-источник в заголовке; страница ошибки использует строгий CSP и `data-*` атрибуты без inline `onclick`; имена загрузок режутся по границе UTF-8 символов с проверками `symlink_metadata`/`canonicalize`; PWA `.desktop` используют двойное экранирование Freedesktop.

### Сетевой блокировщик трекеров и IPC
- Блокировка рекламы и трекеров построена на `adblock-rust` (`~179k` правил из EasyList, EasyPrivacy, Peter Lowe, uBlock и RUAdList) с разделением на лениво подгружаемый `network.dat` внутри `libtakeweb_web_extension.so` и фоновый `cosmetic.dat` в UI-процессе, плюс косметическое скрытие в изолированном мире (`cosmetic_filter.js`) и лёгкий `scriptlet_for_url()` на `LoadEvent::Committed`.
- Внутренние IPC-обработчики (`takeCosmetic`, `trackerBlocked`, `fingerprintDefended`, `settingsChange`, `takeAction`, `takeMedia`, `takeTranslate`, `takeReaderMode`) изолированы в мире `takeweb-ipc` с CSPRNG-токенами, лимитами размера JSON и ограничением частоты (rate-limit). Счётчики трекеров вкладки ограничены 512 доменами и пишутся в неблокирующую очередь `AsyncDb`. При включённом `adblock_auto_update` списки фильтров скачиваются потоково с жёстким лимитом `25 МБ` не чаще раза в 48 часов.

### Очистка URL от меток слежения
Перед переходами и при копировании ссылок в [`crates/takeweb-privacy/src/url_cleaner.rs`](crates/takeweb-privacy/src/url_cleaner.rs) (поиск O(1) через `HashSet`, лимит 16 КБ на URL) удаляются:
- По префиксу: все `utm_*` (`utm_source`, `utm_medium`, `utm_campaign`, `utm_content`, `utm_term`, `utm_id` и др.).
- Точные параметры: `gclid`, `gbraid`, `wbraid`, `_ga`, `_gl`, `gad_source`, `gclsrc`, `dclid`, `fbclid`, `igshid`, `fref`, `yclid`, `ymclid`, `_openstat`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, `_hsenc`, `_hsmi`, `vero_id`, `vero_conv`, `mkt_tok`, `zanpid`, `wickedid`, `irclickid`, `ref_src`, `ref_url`, `from_source`.
- Функциональные параметры (например, OAuth-редиректы) и `#`-фрагменты сохраняются.

---

## 2. Маскировка отпечатков и режимы защиты

При запуске браузера генерируется 256-битный CSPRNG-ключ сессии из `/dev/urandom` (плюс отдельный ротируемый ключ для приватных окон). В настройках (`take://settings`) доступны два профиля anti-fingerprinting:

### `Balanced` (по умолчанию) и `Strict`
- **Balanced (`STRICT_FP_MODE = false`):** защищает Canvas (`toDataURL`, `toBlob`, `getImageData`, `isPointInPath`, `2x2` WebP и пробы `4x4`/`1x1`, а также `OffscreenCanvas.convertToBlob` в воркерах), WebGL (кросс-контекстный `readPixels` через `ArrayBuffer.isView` и WebGL2 `PIXEL_PACK_BUFFER` `getBufferSubData`), AudioContext (`getChannelData`, `copyFromChannel` с защитой от двойного вызова и шума на нулях, `AnalyserNode` включая `getByteTimeDomainData`, `OfflineAudioContext`, `ScriptProcessorNode`), WebRTC (санитизация `getStats()` с сохранением прототипа `RTCStatsReport`), `navigator.hardwareConcurrency`, согласованные `plugins`/`mimeTypes`/`pdfViewerEnabled`, WebIDL `MediaDeviceInfo.toJSON`, User-Agent / `platform`, локализацию `en-US` в `.toLocaleString()`, `Screen` + MQ4 `matchMedia`, touch-API, прототипную изоляцию `Worker`/`SharedWorker`/вложенных воркеров (`srcdoc`/`about:blank` + навигации в iframe) и `FontFaceSet.prototype.check` / `queryLocalFonts`, оставляя хостовую таймзону и быстрый доступ к синхронной геометрии DOM.
- **Strict (`STRICT_FP_MODE = true`):** добавляет выравнивание часового пояса в `UTC` (`Date`, не-ISO строки в `Date.parse`, `Intl`, воркеры и `TZ` в `WebKitWebProcess`), расширенные пробы Font Shield (латиница, кириллица, CJK, арабский, математические символы, эмодзи + вертикальные метрики) и событийную/DOM инвалидацию кэша (`DOMTokenList`, `dataset`, `className`/`id`, атрибуты, `<style>`, `CSSStyleSheet`, `document.fonts`) вместо сброса по микротаску, жёсткий whitelist `ALLOWED_STRICT_FONTS` и тихую (`MutationObserver`-невидимую) санитизацию для `offsetWidth`, `offsetHeight`, `clientWidth`, `clientHeight`, `getBoundingClientRect`, `getClientRects`, `Range.prototype` и `measureText` (`~167k rect ops/s`, `~60 ms` на 10 тыс. вызовов) при полной защите от same-tick DOM-обходов.

### Конкретные подставляемые значения
- **User-Agent и платформа:** согласованы с нативным WebKitGTK под Linux (`Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/60.5 Safari/605.1.15` и `Linux x86_64`) без подмены под `MacIntel`.
- **Canvas:** детерминированный PRNG-шум с привязкой к домену и сессии на основе закэшированных в начале работы примордиалов (не отключается подменой `createElement`) на всех экспортируемых canvas (включая пробы `<= 2x2` WebP) и сериях `1x1`.
- **WebGL:** сохраняется нативный профиль WebKitGTK (`gl.VENDOR` = `WebKit`, `gl.RENDERER` = `WebKit WebGL`, `WEBGL_debug_renderer_info` = `Apple Inc.` / `Apple GPU`, отдаются только после явного вызова `getExtension('WEBGL_debug_renderer_info')` с разделением enum WebGL1/WebGL2), прототипные геттеры `WebGLShaderPrecisionFormat` в окнах и воркерах, нормализация лимитов (`16384`) и шум в `readPixels` / PBO для типизированных массивов и `DataView`.
- **AudioContext:** детерминированная пертурбация копий аудиобуферов (`AudioBuffer`, `AnalyserNode` включая частотный и float/byte time-domain, `OfflineAudioContext.startRendering` и геттер/сеттер `oncomplete`) с защитой от падения fail-open через закэшированный `Math.imul`.
- **Аппаратные поля, плагины и ОЗУ:** `navigator.hardwareConcurrency` выбирается на сессию из пула ядер; `Navigator.prototype.deviceMemory` удаляется; `navigator.plugins` (5 стандартных PDF-плагинов), `navigator.mimeTypes` (2 PDF MIME) и `navigator.pdfViewerEnabled` (`true`) согласованы через WebIDL-геттеры прототипов и cross-realm проверку.
- **Экран, тач, время и локаль:** экран `1920x1080`, `matchMedia` с поддержкой MQ4-диапазонов, списков через запятую, `color` и динамической ориентации viewport; `maxTouchPoints = 0`, `TouchEvent` удалён; в `Balanced` сохраняется системная таймзона, в `Strict` — `UTC`; при стандартизации языка `Intl.*`, `Date.prototype.toLocale*`, `Number.prototype.toLocaleString`, `BigInt.prototype.toLocaleString` и `String.prototype.localeCompare` приведены к `en-US`.
- **Воркеры, stealth-обёртки и HTTP-заголовки:** прототипные обёртки `Worker`/`SharedWorker` без утечек `Proxy` и kill-switch получают только 32-битный `DOMAIN_SEED` (без глобальных переменных), корректно разрешают относительные `fetch`/`XHR` URL, оборачивают вложенных воркеров до глубины 8 (`SecurityError` выше 8) и проверяют `ev.isTrusted` на событиях CSP. Обёртки воспроизводят многострочный формат JSC `Function.prototype.toString` (`\n    [native code]\n`) в том числе после навигаций вложенных `srcdoc` и HTTP iframe, точную арность, WebIDL brand-checks `this`, прототипные перехваты (`Performance.prototype.now`, `Navigator.prototype.sendBeacon` с поддержкой `URL`-объектов только без WebExtension, `Document.prototype.referrer`, `MediaQueryList.prototype.matches`, `SpeechSynthesis.prototype.getVoices`, `DOMRectList.prototype`) и квантование `ClientRects` с шагом `1/64 px`. В `libtakeweb_web_extension.so` верхнеуровневые `http://`-переходы без `Sec-Fetch-Dest` учитываются симметрично HTTPS; изолированный `fontconfig` загружается через `FcConfigParseAndLoad`/`FcConfigSetCurrent` без установки `FONTCONFIG_FILE` в env.

### Профили и исключения совместимости
- **Take Shield и профиль `Work`:** для любого сайта можно раздельно отключить блокировщик и anti-FP; профиль `Work` отключает блокировщик, anti-FP и очистку URL целиком с явной индикацией в Take Shield и настройках.
- **Приватные окна:** исключения в приватной сессии хранятся только в ОЗУ (`private_fp_disabled_domains`) и удаляются при закрытии всех приватных вкладок.
- **Баннер для Facebook:** на `facebook.com` предлагается быстрое отключение anti-FP для домена или скрытие предупреждения.

---

## 3. Настройка TLS (`HARDENED_TLS_PRIORITY`)

Для сетевого стека GIO / libsoup задаётся строка приоритетов GnuTLS в [`src/browser/network.rs`](src/browser/network.rs#L23-L24):

```text
NORMAL:-VERS-ALL:+VERS-TLS1.3:+VERS-TLS1.2:-KX-ALL:+ECDHE-ECDSA:+ECDHE-RSA:-CIPHER-ALL:+AES-128-GCM:+AES-256-GCM:+CHACHA20-POLY1305:-MAC-ALL:+AEAD:-GROUP-ALL:+GROUP-X25519:+GROUP-SECP256R1:+GROUP-SECP384R1
```

- Разрешены только `TLS 1.2` и `TLS 1.3` (`SSL 3.0`, `TLS 1.0`, `TLS 1.1` отключены).
- Используются шифры AEAD (`AES-128-GCM`, `AES-256-GCM`, `CHACHA20-POLY1305`), обмен ключами `ECDHE-ECDSA` / `ECDHE-RSA` и явно перечисленные группы `X25519`, `secp256r1`, `secp384r1` (исключают лишний `HelloRetryRequest` +1 RTT на первом соединении).

---

## 4. Как это проверяется и какие есть ограничения

1. **Автоматические тесты (`cargo test --workspace` — 214 тестов: `183` `takeweb`, `26` `takeweb-privacy`, `5` `takeweb-web-extension`):**
   - очистка URL, O(1)-поиск, лимит 16 КБ от DoS и сохранение OAuth/фрагментов (`takeweb_privacy::url_cleaner::tests`, `tracker_classify::tests`, `adblock_engine::tests`);
   - scoping HTTP-заголовков на plain `http://` vs subresources (`takeweb-web-extension`), TLS-приоритеты, HTTPS-Only, CSP на странице ошибки, изоляция `take://` + проверка точного хоста `take://translator` для Bergamot, безопасность имён загрузок и диалога файлов / PWA `.desktop` (`browser::network::tests`, `error_page::tests`, `scheme_handler::tests`, `download_manager::tests`, `pwa::tests`, `policy::tests`);
   - проверка примордиалов, арности и формата обёрток JSC, изоляции воркеров (`DOMAIN_SEED`), согласованных WebIDL-геттеров `plugins`/`mimeTypes`/`pdfViewerEnabled`, `ClientRects`, Audio/Canvas/WebGL/WebRTC, приватных исключений и защиты `PrivateSessionGuard` (`privacy::anti_fingerprint::tests`, `session_guard::tests`, `browser::engine::tests`);
   - отсутствие голодания `AsyncDb` при непрерывном потоке событий и изоляция таблиц БД (`storage::async_db::tests`, `storage::database::tests`).
2. **Живые атаки на движок WebKitGTK (`benchmarks/privacy_stress_audit.py`):**
   - Проверяют в реальном WebKitGTK 6 (`Balanced`, `Strict` и HTTP Worker/CSP стенд) пробы Canvas `1x1`/`4x4`/`2x2` WebP, кросс-контекстный `readPixels`, `copyFromChannel` / `getByteTimeDomainData`, `MediaDeviceInfo.toJSON`, согласованность `plugins`/`mimeTypes`/`pdfViewerEnabled` и cross-realm геттеров, инвалидацию Font Shield при мутациях (`dataset`, класс предка, `<style>`), изоляцию `Worker`/`SharedWorker` под строгим CSP и kill-switch, cross-frame `Function.prototype.toString` через навигации, `Date.parse` и пропускную способность DOM/Rect.
3. **Публичные веб-чекеры и оговорки:**
   - На ранних сборках браузер прогонялся на EFF [Cover Your Tracks](https://coveryourtracks.eff.org) (`assets/screenshots/privacy_test.png`) и [BrowserLeaks](https://browserleaks.com).
   - **Оговорка:** прохождение веб-чекеров и внутренних авто-аудитов не является формальной криптографической сертификацией и не гарантирует 100% анонимности при атаках через ваш реальный IP-адрес или специфичные поведенческие эвристики сайтов.
