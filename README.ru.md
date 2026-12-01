<div align="center">

<img src="assets/takeweb_logo.png" alt="TakeWeb" width="112">

# TakeWeb

Браузер для Linux на GTK4, Libadwaita и WebKitGTK. Вертикальные вкладки, блокировка трекеров на уровне движка, перевод страниц без облака.

[![Version](https://img.shields.io/badge/version-0.1.2--beta-blue.svg?style=flat-square)](https://github.com/dezaetterg/take-web/releases)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-green.svg?style=flat-square)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/dezaetterg/take-web/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/dezaetterg/take-web/actions)

[English](README.md) | **Русский**

</div>

## Зачем он нужен

Я хотел браузер, который держит десяток вкладок без лишнего расхода памяти и не отправляет телеметрию на сторонние серверы. Другие WebKit-браузеры под Linux либо заброшены, либо не доведены до повседневного использования. TakeWeb сделан под мой сценарий: вертикальные вкладки, минимум доверия к сайтам и интерфейс на GTK4.

**Статус: бета (`0.1.2-beta`).** Я пользуюсь им каждый день, но проект ещё сырой и может содержать баги (включая проблемы совместимости с отдельными сайтами, композиторами и утечки памяти в редких сценариях). Вручную браузер проверялся на пяти конфигурациях Linux:
- Intel Core i7-3520M + Intel HD Graphics 4000 (Linux Mint Cinnamon, X11)
- Intel Core i5-5300U + Intel HD Graphics 5500, 16 ГБ DDR3 RAM (Arch Linux, GNOME 51.1 на Wayland)
- AMD Radeon R7 360 (Debian 13 Trixie, GNOME на Wayland)
- NVIDIA RTX 3070 (Arch Linux, GNOME на Wayland)
- NVIDIA RTX 4060, Ryzen 5 5600, 32 GiB RAM (PikaOS / Debian Sid, GNOME на Wayland)

На другом железе и дистрибутивах возможны непредсказуемые ошибки. Если столкнётесь с багом — присылайте issue с логами (`RUST_LOG=info`).

| Светлая тема | Тёмная тема |
| :---: | :---: |
| <img src="assets/screenshots/startpage_light.png" width="420" alt="Светлая тема"> | <img src="assets/screenshots/startpage_dark.png" width="420" alt="Тёмная тема"> |

## Что внутри

**Вкладки и окна**
- Вертикальная боковая панель с группами вкладок, списком для чтения и закладками.
- Split View (`F3` или `Ctrl+\`): два сайта рядом.
- Обзор вкладок (`Ctrl+Shift+E`): наглядная сетка открытых обычных и приватных вкладок.
- Режим чтения (`F9`) без картинок и рекламы, с тёмной и светлой темой.
- Режим приложения: `takeweb --app=<URL>` открывает сайт в окне без адресной строки и создаёт ярлык `.desktop`.
- Медиаклавиши и управление плеером через MPRIS.

| Обзор вкладок (`Ctrl+Shift+E`) | Режим чтения (`F9`) |
| :---: | :---: |
| <img src="assets/screenshots/tab_overview.png" width="420" alt="Обзор вкладок"> | <img src="assets/screenshots/reader_mode.png" width="420" alt="Режим чтения"> |

**Приватность и безопасность**
- Блокировка рекламы и трекеров на разделённом движке `adblock-rust` (`~179k` правил: ленивый `network.dat` в `libtakeweb_web_extension.so` и фоновый `cosmetic.dat` в UI) + WebKit Content Filter. В Take Shield видно заблокированные трекеры, блокировщик и anti-FP отключаются раздельно по домену, а профиль `Work` явно показывает отключение защиты.
- Встроенный anti-fingerprinting (`Balanced` по умолчанию, `Strict` опционально): шум в Canvas/WebGL с привязкой к домену и сессии (`OffscreenCanvas`, кросс-контекстный `readPixels` и WebGL2 `PIXEL_PACK_BUFFER`, пробы `1x1`/`4x4`), защита AudioContext с `copyFromChannel` и `getByteTimeDomainData`, огрубление `Performance.prototype.now()`, WebIDL-совместимые `MediaDeviceInfo`, согласованные `plugins`/`mimeTypes`/`pdfViewerEnabled`, хостовая таймзона в `Balanced` или `UTC` в `Strict`, локализация `en-US` в `.toLocaleString()`, выравнивание Linux WebKit User-Agent, прототипная изоляция `Worker`/`SharedWorker` с `DOMAIN_SEED` (включая `srcdoc`/`about:blank` и навигации во фреймах) и фильтр шрифтов с инвалидацией по DOM-мутациям.
- Усиление ядра и изоляции: HTTPS-Only на редиректах, формах, JS-переходах, сабфреймах и OAuth; внутренний IPC изолирован в мире `takeweb-ipc` с CSPRNG-токенами и rate-limit; схемы `take://` (`display_isolated`, `CORP: same-origin`, раздельные кастомные обои с проверкой magic/размера для обычных и эфемерных вкладок) и `take-bergamot://` с проверкой хоста; права `0700`/`0600` на профили; блокировка `PrivateSessionGuard` (`Ctrl+Shift+L`) на PBKDF2 600k с задержкой перебора и занулением секретов.
- Исключения совместимости: для `facebook.com` показывается баннер быстрого отключения anti-FP; приватные окна используют эфемерное хранилище в памяти, отдельный ротируемый сессионный ключ и RAM-исключения до закрытия.
- Очистка ссылок за O(1): вырезаются `utm_*`, `fbclid`, `gclid`, `gbraid`, `wbraid`, `yclid`, `ymclid`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, `_openstat` и другие трекинговые параметры при переходе и копировании.
- Сторонние cookie отключены по умолчанию; `Accept-Language`, `navigator.languages` и поисковые запросы привязаны к выбранному языку браузера.
- Встроенной телеметрии нет. Фоновые запросы возможны только при включённом автообновлении списков фильтров (потоково до 25 МБ раз в 48 часов), ручной проверке релизов на GitHub и скачивании моделей перевода.

**Перевод**
- Страницы и выделенный текст переводятся локально движком Mozilla Bergamot (WASM). Текст никуда не отправляется. Модели скачиваются по запросу в `~/.local/share/takeweb/models/bergamot/`.

**Память**
- Ленивая загрузка вкладок: фоновые и восстановленные вкладки создаются как лёгкие заглушки без запуска `WebKitWebProcess` до первого клика.
- Выгрузка вкладок (Tab Discarding) и адаптивный LRU-лимит: неактивные вкладки выгружают WebView с сохранением истории переходов, позиции прокрутки и `currentTime` медиа, а вкладки с несохранёнными формами или звуком/видео защищены. Лимит живых вкладок зависит от ОЗУ (`4` при <=4 GiB, `6` при <=8 GiB, `8` при <=16 GiB, `10` при >16 GiB; в режиме дефицита ОЗУ сжимается до `(cap / 2).max(3)`, переопределяется через `TAKEWEB_MAX_LIVE_TABS`).
- Очистка кросс-доменного кэша процессов `WebProcessCache`: браузер в фоновом потоке отслеживает число и RSS дочерних `WebKitWebProcess` в `/proc` и рассылает `takeweb-reap-idle` в `libtakeweb_web_extension.so`, чтобы неиспользуемые процессы завершались сами без влияния на активные вкладки.
- Аллокатор `mimalloc`, тюнинг glibc через `mallopt` / env для дочерних процессов, кэш SQLite ~2 МБ на соединение и дисковый кэш HTTP до 500 МБ с LRU-очисткой.

**Прочее**
- История и закладки в SQLite (WAL), полнотекстовый поиск FTS5 прямо из адресной строки, запись в отдельном потоке.
- Свой URL для стартовой страницы и для поисковой системы (`%s` подставляется как запрос).
- Интерфейс и внутренние страницы (`take://start`, `take://settings`, `take://trackers`) на английском и русском. Язык по умолчанию английский, русский включается при `ru_RU`. Как добавить свой язык, написано в [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Приватность на практике

Я прогнал браузер через [Cover Your Tracks](https://coveryourtracks.eff.org) от EFF. Результат: блокируется реклама и скрытые трекеры, отпечаток рандомизирован. Это один тест, а не сертификация, и он не заменяет аудит.

<p align="center">
  <img src="assets/screenshots/privacy_test.png" width="800" alt="Результат Cover Your Tracks">
</p>

Подробные технические спецификации защиты от фингерпринтинга, блокировки утечек WebRTC и параметров TLS описаны в [PRIVACY.ru.md](PRIVACY.ru.md). Где что хранится, и что происходит с cookie, описано в разделе 5 [ARCHITECTURE.ru.md](ARCHITECTURE.ru.md). Коротко: профиль лежит в `~/.local/share/takeweb/`, в каталог проекта ничего не пишется, а базы и сессии исключены в `.gitignore`.

## Требования

- Linux x86_64.
- **Wayland или X11.** Ручная проверка проводилась на GNOME (Wayland) с Intel HD Graphics 5500, AMD Radeon R7 360 и NVIDIA RTX 4060 / 3070, а также на Linux Mint Cinnamon (X11) с Intel HD Graphics 4000. На проприетарном драйвере NVIDIA в сессии Wayland по умолчанию используется чистый нативный Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=ngl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`), а режим совместимости X11/XWayland (`--x11` или `graphics_backend = x11`) остаётся как фолбэк. На других X11-композиторах и драйверах возможны артефакты и просадки FPS.
- GTK 4.12+, Libadwaita 1.5+, WebKitGTK 6.0 (2.52+), SQLite 3.40+, GStreamer 1.22+ с plugins-good, bad, ugly и libav для видео.
- Для сборки: Rust 1.92+ (требование gtk4-rs) и заголовки перечисленных библиотек.
- Песочница веб-процесса использует `bwrap` (Bubblewrap).

## Установка

Готовые `.deb` и `tar.gz` лежат на странице [Releases](https://github.com/dezaetterg/take-web/releases).

```bash
# Debian, Ubuntu
sudo apt install ./takeweb_0.1.2_amd64.deb

# Портативный архив (требуются системные GTK4 / Libadwaita / WebKitGTK 6.0)
tar -xzf takeweb-0.1.2-linux-x86_64.tar.gz && cd takeweb-0.1.2-linux-x86_64 && ./bin/takeweb
```

Из исходников, без root:

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./install.sh
```

Скрипт собирает релизный бинарник, кладёт его в `~/.local/bin/takeweb`, ставит иконки и `.desktop`-файл в `~/.local/share/`. Удаление: `./uninstall.sh`, а с флагом `--purge` ещё и профиль с кешем.

Пакеты собираются скриптом `scripts/build_dist.sh` после `cargo build --release --workspace`. В `dist/` попадают `.deb` (если установлен `dpkg-deb`), tar.gz, `PKGBUILD` для Arch и spec для RPM.

## Как это устроено

Три процесса: интерфейс на GTK4, сетевой процесс WebKit (сеть, HTTP-кеш, фильтр трекеров) и процесс веб-содержимого в песочнице Bubblewrap. Страницы `take://` защищены сессионным токеном, чтобы обычный сайт не мог подделать служебную страницу. Подробности, схемы и расчёты: [ARCHITECTURE.ru.md](ARCHITECTURE.ru.md).

## Как проводятся тесты и замеры

Проверка сборки `0.1.2-beta` состоит из трёх уровней:
1. **Юнит-тесты и линтеры (`cargo test --workspace`):** 214 модульных тестов (`183` в `takeweb` + `26` в `takeweb-privacy` + `5` в `takeweb-web-extension`) проверяют очистку URL, классификатор трекеров, разделённый движок `adblock-rust`, строку TLS-приоритетов, флаги anti-FP скрипта, жизненный цикл SQLite и FTS5, фоновый `AsyncDb`, расчёты лимитов памяти, парсеры `/proc`, защиту `PrivateSessionGuard`, графические профили NVIDIA Wayland/X11 и полное совпадение ключей `en.json` / `ru.json`. CI прогоняет `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` и `cargo test`.
2. **Интеграционная проверка движка (`takeweb --test-suite`):** открывает реальный `WebKitWebView` в тестовом режиме и проверяет работу CSS `backdrop-filter`, шрифтов, WebGL, `localStorage`, `IndexedDB`, `audio` и `video`.
3. **Замеры памяти, скорости и стресс-тесты против Google Chrome:** скрипт [`benchmarks/benchmark.py`](benchmarks/benchmark.py) запускает оба браузера во временных изолированных профилях (`XDG_*` / `--user-data-dir`, отдельный `TAKEWEB_APP_ID`), обходит всё дерево процессов через `/proc/<pid>/stat` и суммирует физическую память (`PSS` и `RSS` из `/proc/<pid>/smaps_rollup`, включая `takeweb`, `WebKitNetworkProcess`, `WebKitWebProcess`, `bwrap` и `xdg-dbus-proxy`). Помимо воспроизводимого локального стенда `--offline`, отдельно гонялись стресс-сценарии с цепочкой из 8 кросс-ориджин редиректов, 15 кросс-доменными iframe, штормом `document.title`/`replaceState` и живыми сайтами (`Wikipedia`, `Reddit`) на ПК с RTX 4060 / PikaOS:

| Сценарий | TakeWeb (`0.1.2-beta`) | Google Chrome |
| :--- | :--- | :--- |
| Холодный старт (`about:blank`) | `384.5 MiB` PSS / `735.8 MiB` RSS (`8` proc) | `582.3 MiB` PSS / `1836.6 MiB` RSS (`17` proc) |
| 1 вкладка (`--offline` страница) | `512.8 MiB` PSS / `890.9 MiB` RSS (`8` proc) | `594.5 MiB` PSS / `1872.6 MiB` RSS (`17` proc) |
| 10 вкладок (`1 активная, 9 lazy`) | `544.7 MiB` PSS / `934.6 MiB` RSS (`8` proc) | `697.8 MiB` PSS / `2943.0 MiB` RSS (`10 Loaded`, `26` proc) |
| 10 вкладок по кругу (`Default` / `LRU Cap=4`) | `1052.2` / `812.0 MiB` PSS | `697.8 MiB` PSS (`10 Loaded`) |
| Гибернация 10 вкладок (через 22s простоя) | `1648.2 -> 796.5 MiB` PSS (`-51.7%`) | — |
| 8 кросс-ориджин редиректов в 1 вкладке | `526.3 MiB` PSS (`8` proc) | `615.0 MiB` PSS (`17` proc) |
| Wikipedia Linux / Reddit (9s на реальной сети) | `651.0` / `534.5 MiB` PSS | `676.2` / `600.4 MiB` PSS |
| Тёплый запуск (`/ping` локальный сервер) | `583.6 ms` (холодный `1727.7 ms`) | `294.5 ms` (холодный `314.6 ms`) |

Chrome заметно быстрее запускается, а TakeWeb потребляет меньше памяти на старте, в одиночных/ленивых вкладках и после усыпления. Подробная методика, полные таблицы (включая замеры на ноутбуке с Intel Core i5-5300U, Intel HD Graphics 5500, 16 ГБ DDR3 под Arch Linux и GNOME 51.1 на Wayland) и оговорки приведены в [BENCHMARKS.ru.md](BENCHMARKS.ru.md) (английская версия: [BENCHMARKS.md](BENCHMARKS.md)).

## Переменные окружения

Нужны для диагностики графики, кэша и лимитов памяти.

| Переменная | Значения | Что делает |
| :--- | :--- | :--- |
| `TAKEWEB_GFX_TUNING` | `1` (по умолчанию), `0` | `0` отключает автоподбор графических настроек |
| `TAKEWEB_GDK_BACKEND` | `x11`, `wayland` | принудительно выбирает бэкенд GDK |
| `TAKEWEB_GSK_RENDERER` | `gl`, `vulkan`, `cairo` | выбирает рендерер GTK4 |
| `TAKEWEB_WEBKIT_DMABUF` | `on`, `off`, `shm` | управляет DMA-BUF или передачей кадров через SHM |
| `TAKEWEB_FORCE_COMPOSITING_MODE` | `1`, `0` | переопределяет принудительный композитинг WebKit |
| `TAKEWEB_DISABLE_FRAME_RATE_LIMIT` | `1`, `0` (по умолчанию) | `1` отключает встроенный лимит частоты кадров WebKit |
| `TAKEWEB_MAX_LIVE_TABS` | число (`>=1`) | фиксирует лимит живых вкладок вручную |
| `TAKEWEB_MIN_INACTIVE_AGE_SECS` | число (сек.) | задаёт время простоя до выгрузки вкладки |
| `TAKEWEB_ENABLE_PAGE_CACHE` | `1`, `0` (по умолчанию) | включает Back/Forward PageCache в памяти WebKit |
| `TAKEWEB_FORCE_GRAPHICS_REEXEC` | `1`, `0` (по умолчанию) | включает старый перезапуск процесса через `exec()` |
| `TAKEWEB_NVIDIA` | `1`, `0` | вручную включает или выключает режим для NVIDIA |
| `TAKEWEB_GPU_VENDOR` | `0x10de`, `0x8086`, `0x1002` | вендор GPU (NVIDIA, Intel, AMD) |
| `TAKEWEB_VAAPI_VENDOR` | `0x8086`, `0x1002` | вендор GPU для декодирования видео через VA-API |

## Разработка

```bash
cargo run --release
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
target/release/takeweb --test-suite
```

CI на GitHub Actions запускает форматирование, `clippy -D warnings` и 214 юнит-тестов.

## Лицензия

GPL-3.0-or-later, текст в [LICENSE](LICENSE). Автор: [@dezaetterg](https://github.com/dezaetterg).
