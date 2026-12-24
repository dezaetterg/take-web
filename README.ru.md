<div align="center">

<img src="assets/takeweb_logo.png" alt="TakeWeb" width="112">

# TakeWeb

Браузер для GNU/Linux на GTK4, Libadwaita и WebKitGTK. Вертикальные вкладки, блокировка трекеров на уровне движка и локальный перевод страниц.

[![Version](https://img.shields.io/badge/version-0.2.1--beta-blue.svg?style=flat-square)](https://github.com/dezaetterg/take-web/releases)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-green.svg?style=flat-square)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/dezaetterg/take-web/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/dezaetterg/take-web/actions)

[English](README.md) | **Русский**

</div>

## Назначение

TakeWeb — нативный браузер для GNU/Linux на GTK4 и Libadwaita без телеметрии и облачных зависимостей: с вертикальной панелью вкладок, блокировкой трекеров на уровне движка, локальным переводом страниц через Bergamot и ленивой загрузкой / гибернацией вкладок для сдерживания ОЗУ (особенно на встроенной графике и ноутбуках). На проприетарном драйвере NVIDIA у WebKitGTK более высокий базовый оверхед RAM/VRAM по сравнению с Chromium, что честно отражено в замерах ниже.

**Статус: бета (`0.2.1-beta`).** Используется ежедневно, вручную проверялся на пяти конфигурациях GNU/Linux:
- Intel Core i7-3520M + Intel HD Graphics 4000 (Linux Mint Cinnamon, X11)
- Intel Core i5-5300U + Intel HD Graphics 5500, 16 ГБ DDR3 RAM (Arch Linux, GNOME 51.1 на Wayland)
- AMD Radeon R7 360 (Debian 13 Trixie, GNOME на Wayland)
- NVIDIA RTX 3070 (Arch Linux, GNOME на Wayland)
- NVIDIA RTX 4060, Ryzen 5 5600, 32 GiB RAM (PikaOS / Debian Sid, GNOME на Wayland)

На других конфигурациях железа и композиторов возможны ошибки совместимости, артефакты графики или утечки памяти на тяжёлых веб-приложениях. Баг-репорты принимаются с логами `RUST_LOG=info` по [шаблону issue](.github/ISSUE_TEMPLATE/bug_report.md).

| Светлая тема | Тёмная тема |
| :---: | :---: |
| <img src="assets/screenshots/startpage_light.png" width="420" alt="Светлая тема"> | <img src="assets/screenshots/startpage_dark.png" width="420" alt="Тёмная тема"> |

## Возможности

**Вкладки и окна**
- Вертикальная боковая панель со сворачиваемыми группами вкладок, списком для чтения и закладками.
- Split View (`F3` или `Ctrl+\`): два сайта рядом с раздельным управлением.
- Обзор вкладок (`Ctrl+Shift+O`, `Ctrl+Shift+E` или `F10`): сетка открытых обычных и приватных вкладок.
- Режим чтения (`F9`): очистка страницы от рекламы, скриптов и лишних блоков с поддержкой светлой и тёмной темы.
- Веб-инспектор / DevTools (`F12` или `Ctrl+Shift+I`): доступен на веб-страницах в release-сборках (изолирован от внутренних страниц `take://` и заблокирован при блокировке приватной сессии).
- Режим приложения (`takeweb --app=<URL>`): отдельное окно без адресной строки и генерация ярлыка `.desktop`.
- Управление медиаплеером по MPRIS (`org.mpris.MediaPlayer2.takeweb`).

| Обзор вкладок (`Ctrl+Shift+O` / `Ctrl+Shift+E` / `F10`) | Режим чтения (`F9`) |
| :---: | :---: |
| <img src="assets/screenshots/tab_overview.png" width="420" alt="Обзор вкладок"> | <img src="assets/screenshots/reader_mode.png" width="420" alt="Режим чтения"> |

**Приватность и безопасность**
- Блокировка рекламы и трекеров на разделённом движке `adblock-rust` (встроенные списки фильтров плюс WebKit Content Filter). В настройках доступны 4 пресета (`Basic`, `Balanced`, `Strict`, `Maximum` и `Custom`), а в Take Shield можно раздельно отключать блокировщик и anti-fingerprinting для конкретного сайта.
- Встроенный anti-fingerprinting (`Balanced` по умолчанию, `Strict` опционально): привязанный к домену и сессии шум на чтении Canvas/WebGL, маскировка `AudioContext`, огрубление `Performance.prototype.now()`, WebIDL-согласованные плагины и `MediaDeviceInfo`, системный часовой пояс в `Balanced` или `UTC` в `Strict`, форматирование `en-US`, выравнивание User-Agent под Linux WebKitGTK, изоляция `Worker` / `SharedWorker` и фильтр шрифтов.
- Усиление ядра и изоляции: HTTPS-Only для переходов, редиректов, форм и сабфреймов; изоляция внутренних IPC-вызовов в мире `takeweb-ipc` с сессионными токенами и rate-limit; схемы `take://` (`display_isolated`) и `take-bergamot://` с проверкой хоста; права `0700`/`0600` на профиль; переключение приватного режима (`Ctrl+Shift+P`) и блокировка `PrivateSessionGuard` (`Ctrl+Shift+L`) на PBKDF2-HMAC-SHA256 в фоновых потоках с задержкой перебора.
- Совместимость по доменам: для `facebook.com` выводится баннер быстрого добавления исключения anti-FP. Приватные окна работают в эфемерном контексте в ОЗУ с отдельным ротируемым ключом сессии и временными исключениями, очищаемыми при закрытии.
- Очистка ссылок: удаление `utm_*`, `fbclid`, `gclid`, `gbraid`, `wbraid`, `yclid`, `ymclid`, `vk_click_id`, `twclid`, `msclkid`, `ttclid`, `mc_cid`, `mc_eid`, `_openstat` и других трекинговых параметров при переходе и копировании.
- Сторонние cookie отключены по умолчанию; `Accept-Language`, `navigator.languages` и поисковые запросы привязаны к языку интерфейса.
- Телеметрии нет. Сетевые обращения происходят только при переходах пользователя, при опциональном `adblock_auto_update` (выключено по умолчанию; при включении в настройках - потоково до 25 МБ не чаще раза в 48 часов), ручной проверке релизов на GitHub и скачивании моделей перевода.

**Локальный перевод**
- Перевод страниц и выделенного текста выполняется локально в WebWorker на движке Mozilla Bergamot (WASM) без отправки текста во внешние API. Языковые модели скачиваются по запросу в `~/.local/share/takeweb/models/bergamot/`.

**Управление памятью**
- Ленивая загрузка вкладок: фоновые и восстановленные вкладки создаются как заглушки без запуска `WebKitWebProcess` до выбора пользователем.
- Выгрузка вкладок и адаптивный LRU-лимит: неактивные вкладки выгружают `WebView` с сохранением истории, прокрутки и `currentTime` медиа. Вкладки с несохранёнными формами или активным звуком/видео защищены. Базовый лимит зависит от ОЗУ (`4` при <=4 GiB, `6` при <=8 GiB, `8` при <=16 GiB, `10` при >16 GiB; с проприетарным драйвером NVIDIA — до `4`; в режиме дефицита памяти сжимается до `(cap / 2).max(3)`, переопределяется через `TAKEWEB_MAX_LIVE_TABS`).
- Очистка `WebProcessCache` при кросс-ориджин переходах: фоновый контроль числа и RSS дочерних `WebKitWebProcess` в `/proc` и рассылка `takeweb-reap-idle` в `libtakeweb_web_extension.so`.
- Аллокатор `mimalloc` в UI-процессе, настройки glibc `mallopt` для дочерних процессов, кэш SQLite до 2 МБ на соединение и дисковый кэш HTTP до 500 МБ с LRU-очисткой.

**Хранилище и локализация**
- Закладки и история в SQLite (режим WAL), полнотекстовый поиск FTS5 в адресной строке и асинхронная запись.
- Свой URL для стартовой страницы и поисковой системы (подстановка запроса через `%s`).
- Интерфейс (включая нативные настройки GTK4) и внутренние страницы (`take://start`, `take://trackers`, `take://welcome`) переведены на английский и русский (`en` по умолчанию). Инструкция по добавлению переводов: [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Проверка приватности

Браузер проверялся через EFF [Cover Your Tracks](https://coveryourtracks.eff.org): блокируются рекламные и скрытые трекеры, отпечаток рандомизируется. Это одиночный веб-тест, он не является формальным аудитом или сертификацией безопасности.

<p align="center">
  <img src="assets/screenshots/privacy_test.png" width="800" alt="Результат Cover Your Tracks">
</p>

Технические детали защиты приведены в [PRIVACY.ru.md](PRIVACY.ru.md), архитектура и изоляция данных - в [ARCHITECTURE.ru.md](ARCHITECTURE.ru.md), правила сообщения об уязвимостях - в [SECURITY.md](SECURITY.md). Данные профиля хранятся в `~/.local/share/takeweb/` вне каталога репозитория.

## Требования

- GNU/Linux x86_64.
- **Wayland или X11.** Ручная проверка проводилась на GNOME (Wayland) с Intel HD Graphics 5500, AMD Radeon R7 360, NVIDIA RTX 3070 / RTX 4060 и на Linux Mint Cinnamon (X11) с Intel HD Graphics 4000. На проприетарном драйвере NVIDIA в Wayland-сессиях по умолчанию используется нативный Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=gl` на GTK 4.16+ или `ngl` на GTK 4.14-4.15, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`), с фолбэком совместимости на X11/XWayland (`--x11` или `graphics_backend = x11`).
- GTK >= 4.12, Libadwaita >= 1.5, WebKitGTK 6.0 (>= 2.52), SQLite >= 3.40, GStreamer >= 1.22 (`good`, `bad`, `ugly`, `libav`). Для установки готового `.deb` и сборки из исходников нужен дистрибутив с `WebKitGTK >= 2.52`.
- Для сборки: Rust 1.92+ и заголовочные файлы библиотек выше.
- Bubblewrap (`bwrap`) для песочницы `WebKitWebProcess`.

## Установка

Готовые пакеты `.deb`, `.rpm`, `.pkg.tar.zst`, `.flatpak` и `.tar.gz` доступны на странице [Releases](https://github.com/dezaetterg/take-web/releases).

```bash
# Debian Sid / Testing и APT-дистрибутивы с WebKitGTK >= 2.52
sudo apt install ./takeweb_0.2.1_amd64.deb

# Портативный архив (требуются системные GTK4 / Libadwaita / WebKitGTK 6.0)
tar -xzf takeweb-0.2.1-linux-x86_64.tar.gz && cd takeweb-0.2.1-linux-x86_64 && ./bin/takeweb
```

Сборка и установка из исходников (без root):

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./install.sh
```

`install.sh` поддерживает флаги `-y` / `--yes` (без подтверждений), `--wayland` и `--x11` (записывает выбор бэкенда в `~/.local/share/takeweb/browser.db`). Бинарник ставится в `~/.local/bin/takeweb`, ярлыки и иконки - в `~/.local/share/`. Удаление: `./uninstall.sh` (с `--purge` также удаляются данные профиля и кэши).

Сборка дистрибутивных пакетов: `cargo build --release --workspace && ./scripts/build_dist.sh` (создаёт `.deb`, `.tar.gz`, `PKGBUILD` и RPM `.spec` в `dist/`).

## Параметры командной строки

```text
takeweb [OPTIONS] [URL...]
```

| Флаг | Описание |
| :--- | :--- |
| `-h`, `--help` | Показать справку и выйти |
| `-v`, `--version` | Вывести версию и выйти |
| `-p`, `--private` | Открыть переданные URL в приватном окне в ОЗУ |
| `--new-window` | Открыть новое окно браузера |
| `--app=<URL>` | Открыть URL в отдельном окне без интерфейса браузера |
| `--wayland` | Принудительно использовать нативный Wayland в Wayland-сессии |
| `--x11` | Принудительно использовать режим совместимости X11 / XWayland |
| `--set-graphics-backend=<val>` | Сохранить выбор бэкенда (`auto`, `wayland`, `x11`) в базу |
| `--test-suite` | Запустить встроенный набор проверок движка WebKitGTK (только debug-сборки) |

## Архитектура

TakeWeb разделён на три уровня процессов: UI-процесс GTK4, сетевой процесс WebKit (DNS, TLS, HTTP-кэш 500 МБ, фильтрация сети) и изолированные в песочнице Bubblewrap процессы `WebKitWebProcess`. Внутренние схемы `take://` и `take-bergamot://` проверяют сессионные токены. Подробнее: [ARCHITECTURE.ru.md](ARCHITECTURE.ru.md).

## Тесты и бенчмарки

Проверка сборки состоит из трёх уровней:
1. **CI и юнит-тесты (`cargo test --workspace`):** 331 тест (`286` модульных + `3` CLI-интеграционных в `takeweb`, `34` в `takeweb-privacy`, `8` в `takeweb-web-extension`) вместе с `cargo fmt --all -- --check` и `cargo clippy --workspace --all-targets -- -D warnings`. Подробный список проверок - в [PRIVACY.ru.md](PRIVACY.ru.md) и [BENCHMARKS.ru.md](BENCHMARKS.ru.md).
2. **Интеграционные проверки движка:** `cargo run -- --test-suite` (только debug-сборки) проверяет `backdrop-filter`, веб-шрифты, WebGL, `localStorage`, `IndexedDB`, `audio` и `video`; `scripts/verify_privacy.sh` запускает проверку синтаксиса JS и `benchmarks/privacy_stress_audit.py` для проверки защиты от фингерпринтинга (включая `UTC`-изоляцию воркеров в `Strict`) в режимах `Balanced`, `Strict` и HTTP Worker / Strict CSP.
3. **Замеры памяти и скорости дерева процессов:** [`benchmarks/benchmark.py`](benchmarks/benchmark.py) запускает TakeWeb, Google Chrome и LibreWolf в изолированных временных профилях и суммирует `PSS` и `RSS` по `/proc/<pid>/smaps_rollup` для всех дочерних процессов.

Замеры 8 декабря 2026 на ноутбуке **Intel Core i5-5300U, Intel HD Graphics 5500 (Wayland, дискретная NVIDIA GeForce 830M не задействована), 16 GiB RAM, Arch Linux / GNOME 51.1, WebKitGTK 2.54.4** в сравнении с **LibreWolf 161.0.1-1** (локальные фикстуры `--offline`, Chrome не установлен). В таблице приведён PSS всего дерева процессов. [Подробнее о ноутбуке](BENCHMARKS.ru.md#2-замеры-на-ноутбуке-intel-core-i5-5300u--hd-graphics-5500-arch-linux-gnome-511-wayland-webkitgtk-2544)

| Сценарий | TakeWeb | LibreWolf |
| :--- | ---: | ---: |
| Холодный старт (about:blank, 5 с) | 261.5 MiB | 510.0 MiB |
| 1 локальная страница (8 с) | 294.0 MiB | 529.4 MiB |
| 5 вкладок, загружена 1 в TakeWeb и все 5 в LibreWolf | 302.8 MiB | 643.5 MiB |
| После обхода 5 вкладок в TakeWeb (авто / лимит 4) и все 5 в LibreWolf | 548.0 / 451.1 MiB | 643.5 MiB |
| 10 вкладок, загружена 1 в TakeWeb и все 10 в LibreWolf | 300.8 MiB | 709.0 MiB |
| После обхода 10 вкладок в TakeWeb (лимит 8 / лимит 4) и все 10 в LibreWolf | 712.3 / 471.2 MiB | 709.0 MiB |
| Гибернация 10 вкладок с ускоренными таймерами | 867.2 → 267.9 MiB | — |
| Тёплый запуск (локальный /ping) | 1217.1 мс | 3031.7 мс |

На системе Intel с 16 GiB ОЗУ у TakeWeb по умолчанию восемь живых вкладок и ленивая загрузка неактивных, а LibreWolf загружает все вкладки сразу при запуске.

**Экспериментальная конфигурация NVIDIA WebKitGTK (проприетарный драйвер):** Замеры 8 декабря 2026 на **RTX 4060, Ryzen 5 5600, 32 GiB RAM, PikaOS 4 / GNOME Wayland**. В таблице приведён PSS всего дерева процессов. [Подробнее о ПК с NVIDIA](BENCHMARKS.ru.md#3-память-на-rtx-4060-экспериментальный-nvidia-wayland)

| Сценарий | TakeWeb | Google Chrome |
| :--- | ---: | ---: |
| Холодный старт (about:blank, 5 с) | 595.4 MiB | 573.6 MiB |
| 1 локальная страница (8 с) | 566.4 MiB | 595.8 MiB |
| 10 вкладок, загружена 1 в TakeWeb и все 10 в Chrome | 565.4 MiB | 686.0 MiB |
| После обхода 10 вкладок в TakeWeb (26 с), Chrome загрузил все 10 при запуске (14 с) | 886.0 MiB | 686.0 MiB |
| Гибернация 10 вкладок с ускоренными таймерами | 1924.6 → 566.6 MiB | — |
| Тёплый запуск (локальный /ping) | 540.5 мс | 288.7 мс |

На проприетарном драйвере NVIDIA у TakeWeb по умолчанию ограничение в четыре живые вкладки (из-за более высокого базового расхода памяти WebKitGTK + DMA-BUF относительно Chrome). В тесте гибернации лимит временно поднят до десяти.

## Переменные окружения

Опциональные переменные для отладки графики, лимитов памяти и тестов:

| Переменная | Значения | Назначение |
| :--- | :--- | :--- |
| `TAKEWEB_GFX_TUNING` | `1` (по умолчанию), `0` | `0` отключает автонастройку графического окружения |
| `TAKEWEB_GDK_BACKEND` | `auto` (по умолчанию), `wayland`, `x11` | Выбор бэкенда GDK |
| `TAKEWEB_GSK_RENDERER` | `ngl`, `gl`, `vulkan`, `cairo` | Выбор рендерера GTK4 |
| `TAKEWEB_WEBKIT_DMABUF` | `on`, `off`, `shm` | Управление DMA-BUF или передачей кадров через SHM |
| `TAKEWEB_FORCE_COMPOSITING_MODE` | `1`, `0` | Переопределение принудительного композитинга WebKit |
| `TAKEWEB_FORCE_VBLANK_TIMER` | `1`, `0` (по умолчанию) | Включает монотонный таймер VBlank (`WEBKIT_FORCE_VBLANK_TIMER=1`) |
| `TAKEWEB_SOFTWARE_RENDERING` | `1`, `0` (по умолчанию) | Принудительный программный рендеринг Cairo без DMA-BUF и композитинга |
| `TAKEWEB_MAX_LIVE_TABS` | целое (`>=1`) | Ручной лимит живых вкладок |
| `TAKEWEB_MIN_INACTIVE_AGE_SECS` | целое | Порог простоя в секундах до LRU-выгрузки |
| `TAKEWEB_SUSPEND_TIMEOUT_SECS` | целое | Таймаут простоя до фонового усыпления в `MemoryManager` (по умолчанию `180`, `60` при дефиците ОЗУ / >6 фоновых вкладок) |
| `TAKEWEB_HIBERNATE_TIMEOUT_SECS` | целое | Таймаут простоя до гибернации вкладок (по умолчанию `900`, `300` при дефиците ОЗУ / >6 фоновых вкладок) |
| `TAKEWEB_ENABLE_PAGE_CACHE` | `1`, `0` (по умолчанию) | Включение Back/Forward PageCache в памяти WebKit |
| `TAKEWEB_FORCE_GRAPHICS_REEXEC` | `1`, `0` (по умолчанию) | Разрешить перезапуск через `exec()` при несовпадении env на старте |
| `TAKEWEB_NVIDIA` | `1`, `0` | Переопределение детекта проприетарного драйвера NVIDIA |
| `TAKEWEB_GPU_VENDOR` | `0x10de`, `0x8086`, `0x1002` | Ручное указание vendor ID GPU (NVIDIA, Intel, AMD) |
| `TAKEWEB_VAAPI_VENDOR` | `0x8086`, `0x1002` | Указание vendor ID GPU для декодирования видео через VA-API |
| `TAKEWEB_WEB_EXTENSION_DIR` | путь | Дополнительный каталог поиска `libtakeweb_web_extension.so` |
| `TAKEWEB_APP_ID` | строка | Переопределение D-Bus Application ID (по умолчанию `io.github.dezaetterg.TakeWeb`) |

## Известные ограничения

- Расширения браузера (WebExtensions API) не поддерживаются.
- Воспроизведение защищённого контента Widevine DRM не поддерживается.

## Разработка

```bash
cargo run --release
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cargo run -- --test-suite
python3 benchmarks/privacy_stress_audit.py
```

Правила участия в разработке описаны в [CONTRIBUTING.md](CONTRIBUTING.md), история изменений - в [CHANGELOG.md](CHANGELOG.md).

## Лицензия

GPL-3.0-or-later, текст в [LICENSE](LICENSE). Лицензии встроенных списков фильтров, компонентов перевода и зависимостей перечислены в [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). Автор: [@dezaetterg](https://github.com/dezaetterg).
