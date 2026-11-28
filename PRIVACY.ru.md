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

## 1. Блокировка трекинга и очистка ссылок

### Утечки IP через WebRTC
При включённом anti-fingerprinting (`anti_fingerprint.js`) из SDP и ICE-кандидатов вырезаются локальные адреса (RFC 1918, `127.0.0.0/8`, link-local, unique-local IPv6) и `.local` mDNS-имена, а `navigator.mediaDevices.enumerateDevices` возвращает обобщённые заглушки до выдачи разрешения сайту. При этом внешний IP через STUN (`srflx`) при включённом WebRTC по-прежнему может определяться сервером — для полного отключения WebRTC включите защиту WebRTC в настройках (`webrtc_protection = true`) на уровне движка WebKit или используйте VPN.

### Cookie и изоляция хранилища
- По умолчанию включён WebKit Intelligent Tracking Prevention (ITP) и политика `no_third_party`.
- Приватные окна используют эфемерный `NetworkSession` в оперативной памяти (история, cookie, `localStorage`, `IndexedDB` и кэш удаляются при закрытии) и могут блокироваться паролем (`Ctrl+Shift+L`).

### Блокировщик контента на уровне движка
- Правила из `resources/filters/default_rules.json` компилируются в нативный байткод `WebKitUserContentFilter`.
- Запросы к рекламным и аналитическим доменам блокируются до парсинга DOM, без внедрения лишних расширений на страницу. Заблокированные домены отображаются во всплывающем окне Take Shield.

### Очистка URL от меток слежения
Перед переходами и при копировании ссылок в [`src/privacy/url_cleaner.rs`](src/privacy/url_cleaner.rs) удаляются:
- По префиксу: все `utm_*` (`utm_source`, `utm_medium`, `utm_campaign`, `utm_content`, `utm_term`, `utm_id` и др.).
- Точные параметры: `gclid`, `gbraid`, `wbraid`, `_ga`, `_gl`, `gad_source`, `gclsrc`, `dclid`, `fbclid`, `igshid`, `fref`, `yclid`, `ymclid`, `_openstat`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, `_hsenc`, `_hsmi`, `vero_id`, `vero_conv`, `mkt_tok`, `zanpid`, `wickedid`, `irclickid`, `ref_src`, `ref_url`, `from_source`.
- Функциональные параметры (например, OAuth-редиректы) и `#`-фрагменты сохраняются.

---

## 2. Маскировка отпечатков и режимы защиты

При запуске браузера генерируется 256-битный сессионный ключ из `/dev/urandom`. В настройках (`take://settings`) доступны два профиля anti-fingerprinting:

### `Balanced` (по умолчанию) и `Strict`
- **Balanced (`STRICT_FP_MODE = false`):** защищает Canvas (`toDataURL`, `toBlob`, `getImageData`), WebGL, AudioContext (`getChannelData`, `copyFromChannel`, частотные массивы, `decodeAudioData`, `OfflineAudioContext.startRendering`), WebRTC, `navigator.hardwareConcurrency`, User-Agent / `platform`, таймзону, `Screen`, touch-API и `FontFaceSet.prototype.check` / `queryLocalFonts` без перехвата синхронной геометрии DOM.
- **Strict (`STRICT_FP_MODE = true`):** добавляет жёсткий whitelist шрифтов для inline-стилей (`ALLOWED_STRICT_FONTS`) и перехват геометрии (`offsetWidth`, `offsetHeight`, `getBoundingClientRect`, `getClientRects`, `Range.prototype`, `measureText`). Это заметно нагружает layout/JS на тяжёлых страницах (`~40 ms` против `~26 ms` в замерах `DOM/Rect`).

### Конкретные подставляемые значения
- **User-Agent и платформа:** согласованы с ОС Linux и движком WebKit (`Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko) Safari/605.1.15` и `Linux x86_64`) без лишнего токена `Version/60.5` и без подмены под `MacIntel`.
- **Canvas:** детерминированный псевдослучайный шум на основе домена и сессионной соли. Микро-пробы `1x1` не искажаются, чтобы не срабатывали детекторы ловушек.
- **WebGL:** стандартизация под `Intel` (`TARGET_WEBGL_VENDOR`) и `Mesa Intel(R) UHD Graphics 620 (KBL GT2)`, ограничение верхних лимитов параметров (`16384`), отключение ряда debug-расширений и шум в `readPixels`.
- **AudioContext:** клонированное искажение аудиобуферов `AudioBuffer` и данных `AnalyserNode` с привязкой к сессии.
- **Аппаратные поля:** `navigator.hardwareConcurrency` выбирается на сессию из пула `HW_CORE_POOL = [2, 4, 8, 16]`; свойство `Navigator.prototype.deviceMemory` удаляется (по поведению Safari/WebKit).
- **Экран, тач и время:** экран приводится к `1920x1080`, `maxTouchPoints = 0`, а `Date` и `Intl.DateTimeFormat` нормализуются к `America/New_York` при английской локали/стандартизации языка (чтобы таймзона не расходилась с `Accept-Language`).
- **Скрытность обёрток и шрифты:** модифицированные функции отдают `[native code]` через `Function.prototype.toString`, а изолированный профиль `fontconfig` скрывает локальные пользовательские каталоги шрифтов (`.fonts`) от веб-процесса.

### Исключения совместимости для сайтов
- **Take Shield:** для любого сайта можно раздельно отключить блокировщик контента и anti-fingerprinting.
- **Приватные окна:** исключения в приватной сессии хранятся только в памяти (`private_fp_disabled_domains`) и удаляются при закрытии всех приватных вкладок.
- **Баннер для Facebook:** на домене `facebook.com` предлагается быстрое отключение anti-FP для домена или скрытие предупреждения.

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

1. **Автоматические тесты (`cargo test`):** юнит-тесты постоянно проверяют:
   - удаление трекинг-параметров без поломки OAuth-ссылок и фрагментов (`privacy::url_cleaner::tests`);
   - приоритеты TLS и принудительный HTTPS-Only (`browser::network::tests`);
   - корректность `Balanced` / `Strict` скриптов, отсутствие `MacIntel`/`Apple GPU`/`Version/60.5`, наличие перехватов WebRTC/Canvas/WebGL/Audio, а также очистку приватных исключений (`privacy::anti_fingerprint::tests`, `browser::engine::tests`);
   - изоляцию БД, счётчики трекеров и фоновую запись (`storage::async_db::tests`, `storage::database::tests`).
2. **Публичные веб-проверки:**
   - На ранних сборках браузер прогонялся на EFF [Cover Your Tracks](https://coveryourtracks.eff.org) (скриншот сохранён в `assets/screenshots/privacy_test.png`) и [BrowserLeaks](https://browserleaks.com).
   - **Оговорка:** прохождение публичных веб-чекеров на конкретном ПК не является формальным аудитом безопасности и не даёт 100% защиты от корреляции сессий сложными скриптами или по вашему реальному IP-адресу.
