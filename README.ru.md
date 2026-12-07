<div align="center">

<img src="assets/takeweb_logo.png" alt="TakeWeb" width="112">

# TakeWeb

Браузер для Linux на GTK4, Libadwaita и WebKitGTK. Вертикальные вкладки, блокировка трекеров на уровне движка и локальный перевод страниц.

[![Version](https://img.shields.io/badge/version-0.1.2--beta-blue.svg?style=flat-square)](https://github.com/dezaetterg/take-web/releases)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-green.svg?style=flat-square)](LICENSE)
[![CI](https://img.shields.io/github/actions/workflow/status/dezaetterg/take-web/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/dezaetterg/take-web/actions)

[English](README.md) | **Русский**

</div>

## Назначение

TakeWeb разрабатывается для работы с большим числом вкладок при ограниченном потреблении ОЗУ, без телеметрии и облачных сервисов, с интерфейсом на GTK4 и вертикальной панелью вкладок.

**Статус: бета (`0.1.2-beta`).** Используется ежедневно, вручную проверялся на пяти конфигурациях Linux:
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
- Телеметрии нет. Сетевые обращения происходят только при переходах пользователя, при `adblock_auto_update` (включено по умолчанию: потоково до 25 МБ не чаще раза в 48 часов, можно отключить в настройках), ручной проверке релизов на GitHub и скачивании моделей перевода.

**Локальный перевод**
- Перевод страниц и выделенного текста выполняется локально в WebWorker на движке Mozilla Bergamot (WASM) без отправки текста во внешние API. Языковые модели скачиваются по запросу в `~/.local/share/takeweb/models/bergamot/`.

**Управление памятью**
- Ленивая загрузка вкладок: фоновые и восстановленные вкладки создаются как заглушки без запуска `WebKitWebProcess` до выбора пользователем.
- Выгрузка вкладок и адаптивный LRU-лимит: неактивные вкладки выгружают `WebView` с сохранением истории, прокрутки и `currentTime` медиа. Вкладки с несохранёнными формами или активным звуком/видео защищены. Базовый лимит зависит от ОЗУ (`4` при <=4 GiB, `6` при <=8 GiB, `8` при <=16 GiB, `10` при >16 GiB; в режиме дефицита памяти сжимается до `(cap / 2).max(3)`, переопределяется через `TAKEWEB_MAX_LIVE_TABS`).
- Очистка `WebProcessCache` при кросс-ориджин переходах: фоновый контроль числа и RSS дочерних `WebKitWebProcess` в `/proc` и рассылка `takeweb-reap-idle` в `libtakeweb_web_extension.so`.
- Аллокатор `mimalloc` в UI-процессе, настройки glibc `mallopt` для дочерних процессов, кэш SQLite до 2 МБ на соединение и дисковый кэш HTTP до 500 МБ с LRU-очисткой.

**Хранилище и локализация**
- Закладки и история в SQLite (режим WAL), полнотекстовый поиск FTS5 в адресной строке и асинхронная запись.
- Свой URL для стартовой страницы и поисковой системы (подстановка запроса через `%s`).
- Интерфейс и внутренние страницы (`take://start`, `take://settings`, `take://trackers`) переведены на английский и русский (`en` по умолчанию). Инструкция по добавлению переводов: [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md).

## Проверка приватности

Браузер проверялся через EFF [Cover Your Tracks](https://coveryourtracks.eff.org): блокируются рекламные и скрытые трекеры, отпечаток рандомизируется. Это одиночный веб-тест, он не является формальным аудитом или сертификацией безопасности.

<p align="center">
  <img src="assets/screenshots/privacy_test.png" width="800" alt="Результат Cover Your Tracks">
</p>

Технические детали защиты приведены в [PRIVACY.ru.md](PRIVACY.ru.md), архитектура и изоляция данных - в [ARCHITECTURE.ru.md](ARCHITECTURE.ru.md), правила сообщения об уязвимостях - в [SECURITY.md](SECURITY.md). Данные профиля хранятся в `~/.local/share/takeweb/` вне каталога репозитория.

## Требования

- Linux x86_64.
- **Wayland или X11.** Ручная проверка проводилась на GNOME (Wayland) с Intel HD Graphics 5500, AMD Radeon R7 360, NVIDIA RTX 3070 / RTX 4060 и на Linux Mint Cinnamon (X11) с Intel HD Graphics 4000. На проприетарном драйвере NVIDIA в Wayland-сессиях по умолчанию используется нативный Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=gl` на GTK 4.16+ или `ngl` на GTK 4.14-4.15, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`), с фолбэком совместимости на X11/XWayland (`--x11` или `graphics_backend = x11`).
- GTK >= 4.12, Libadwaita >= 1.5, WebKitGTK 6.0 (>= 2.52), SQLite >= 3.40, GStreamer >= 1.22 (`good`, `bad`, `ugly`, `libav`). Для установки готового `.deb` и сборки из исходников нужен дистрибутив с `WebKitGTK >= 2.52`.
- Для сборки: Rust 1.92+ и заголовочные файлы библиотек выше.
- Bubblewrap (`bwrap`) для песочницы `WebKitWebProcess`.

## Установка

Готовые пакеты `.deb` и `.tar.gz` доступны на странице [Releases](https://github.com/dezaetterg/take-web/releases).

```bash
# Debian Sid / Testing и APT-дистрибутивы с WebKitGTK >= 2.52
sudo apt install ./takeweb_0.1.2_amd64.deb

# Портативный архив (требуются системные GTK4 / Libadwaita / WebKitGTK 6.0)
tar -xzf takeweb-0.1.2-linux-x86_64.tar.gz && cd takeweb-0.1.2-linux-x86_64 && ./bin/takeweb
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
| `--test-suite` | Запустить встроенный набор проверок движка WebKitGTK |

## Архитектура

TakeWeb разделён на три уровня процессов: UI-процесс GTK4, сетевой процесс WebKit (DNS, TLS, HTTP-кэш 500 МБ, фильтрация сети) и изолированные в песочнице Bubblewrap процессы `WebKitWebProcess`. Внутренние схемы `take://` и `take-bergamot://` проверяют сессионные токены. Подробнее: [ARCHITECTURE.ru.md](ARCHITECTURE.ru.md).

## Тесты и бенчмарки

Проверка сборки состоит из трёх уровней:
1. **CI и юнит-тесты (`cargo test --workspace`):** 221 модульный тест (`190` в `takeweb`, `26` в `takeweb-privacy`, `5` в `takeweb-web-extension`) вместе с `cargo fmt --all -- --check` и `cargo clippy --workspace --all-targets -- -D warnings`. Подробный список проверок - в [PRIVACY.ru.md](PRIVACY.ru.md) и [BENCHMARKS.ru.md](BENCHMARKS.ru.md).
2. **Интеграционные проверки движка:** `takeweb --test-suite` проверяет `backdrop-filter`, веб-шрифты, WebGL, `localStorage`, `IndexedDB`, `audio` и `video`; `benchmarks/privacy_stress_audit.py` проверяет защиту от фингерпринтинга в режимах `Balanced`, `Strict` и HTTP Worker / Strict CSP.
3. **Замеры памяти и скорости дерева процессов:** [`benchmarks/benchmark.py`](benchmarks/benchmark.py) запускает TakeWeb и Google Chrome в изолированных временных профилях и суммирует `PSS` и `RSS` по `/proc/<pid>/smaps_rollup` для всех дочерних процессов.

Таблица сравнения ниже снята на десктопе (**NVIDIA RTX 4060, Ryzen 5 5600, 32 GiB RAM, PikaOS / GNOME Wayland**, ревизия `HEAD 1a01e41`, нативный Wayland `GDK_BACKEND=wayland`, `GSK_RENDERER=gl`). Тестируемые страницы: `about:blank`, локальные фикстуры `--offline` (`http://127.0.0.1/fixture/0..9.html`, 60 DOM-карточек + `<canvas>` `320x180`), 8 локальных доменов редиректа (`127.0.0.1..8`) и локальный сервер `/ping` (ранние стресс-тесты с живыми Wikipedia/Reddit вынесены в раздел 4 [BENCHMARKS.ru.md](BENCHMARKS.ru.md)):

| Сценарий | TakeWeb (`HEAD 1a01e41`) | Google Chrome |
| :--- | :--- | :--- |
| Холодный старт (`about:blank`, 5s) | `615.0 MiB` PSS / `1059.7 MiB` RSS (`8` proc) | `583.4 MiB` PSS / `1936.4 MiB` RSS (`18` proc) |
| 1 вкладка (`--offline` страница, 8s) | `596.9 MiB` PSS / `1050.2 MiB` RSS (`8` proc) | `612.3 MiB` PSS / `1982.2 MiB` RSS (`18` proc) |
| 5 вкладок (`1 активная, 4 lazy`, 9s) | `592.0 MiB` PSS / `1045.3 MiB` RSS (`8` proc) | `653.1 MiB` PSS / `2462.7 MiB` RSS (`22` proc, `5 загружено`) |
| 10 вкладок (`1 активная, 9 lazy`, 10s) | `602.1 MiB` PSS / `1055.3 MiB` RSS (`8` proc) | `705.7 MiB` PSS / `3041.5 MiB` RSS (`27` proc, `10 загружено`) |
| 10 вкладок по кругу (`Default` / `LRU Cap=4`, 26s) | `1222.4` / `907.4 MiB` PSS (`2785.8` / `2168.5 MiB` RSS) | `705.7 MiB` PSS (`10 Loaded`) |
| Гибернация 10 вкладок (15s цикл + 22s простоя) | `1958.2 -> 607.8 MiB` PSS (`-69.0%`, `62 -> 8` proc) | - |
| 8 кросс-ориджин редиректов (`127.0.0.1..8`, 13s) | `609.2 MiB` PSS (`1156.1 MiB` RSS, `17` proc, `2` WebProc) | - |
| Тёплый запуск (`/ping` локальный сервер) | `536.6 ms` (холодный `2208.5 ms`) | `261.6 ms` (холодный `263.4 ms`) |

На проприетарном драйвере NVIDIA в Wayland (`EGL_PLATFORM=wayland`, `WEBKIT_FORCE_DMABUF_RENDERER=1`) библиотеки `libnvidia-glcore` и буферы EGL/GBM/DMA-BUF задают фиксированный базовый порог ~`600 MiB` PSS: холодный старт (`615.0 MiB`), 1 вкладка (`596.9 MiB`), 5/10 ленивых вкладок (`592.0`/`602.1 MiB`, 9 заглушек добавляют всего `+5.2 MiB`) и состояние после гибернации (`607.8 MiB`) держатся на этом уровне, тогда как Intel/Mesa в нативном Wayland (таблица ноутбука ниже) стартует со `192.7 MiB` PSS. Строки 5 и 10 ленивых вкладок показывают незагруженные lazy-заглушки TakeWeb рядом с полностью загруженными вкладками Chrome, тогда как строка `10 вкладок по кругу` сравнивает браузеры уже после загрузки всех 10 вкладок.

Замеры только памяти на ноутбуке (**Intel Core i5-5300U, Intel HD Graphics 5500 на нативном Wayland, дискретная NVIDIA GeForce 830M не задействована, 16 GiB DDR3, Arch Linux, GNOME 51.1, WebKitGTK 2.54.3**, ревизия `HEAD 9c29f43`, флаги `--mem-only --offline --no-chrome` и `--sleep-test`, скорость старта не переснималась, Chrome не установлен). Тестируемые страницы: `about:blank`, локальные фикстуры `--offline` (`http://127.0.0.1/fixture/0..9.html`, 60 DOM-карточек + `<canvas>` `320x180`) и 8 локальных доменов редиректа (`127.0.0.1..8`); внешние сайты в этом прогоне не открывались:

| Сценарий | TakeWeb (`HEAD 9c29f43`) | Примечание |
| :--- | :--- | :--- |
| Холодный старт (`about:blank`, 5s) | `192.7 MiB` PSS / `340.3 MiB` RSS (`8` proc) | До открытия страниц |
| 1 вкладка (`--offline` страница, 8s) | `292.0 MiB` PSS / `490.6 MiB` RSS (`8` proc) | `takeweb` + Network + `1` WebProc |
| 5 вкладок (`1 активная, 4 lazy`, 9s) | `292.7 MiB` PSS / `490.9 MiB` RSS (`8` proc) | `1` активный WebProc + `4` lazy-заглушки |
| 5 вкладок по кругу (`Default` / `LRU Cap=4`, 21s) | `554.8` / `449.1 MiB` PSS (`1308.6` / `1064.4 MiB` RSS) | `32` / `26` proc (`5` / `4` живых WebProc) |
| 10 вкладок (`1 активная, 9 lazy`, 10s) | `297.4 MiB` PSS / `496.1 MiB` RSS (`8` proc) | `1` активный WebProc + `9` lazy-заглушек |
| 10 вкладок по кругу (`Default` / `LRU Cap=4`, 26s) | `711.9` / `480.3 MiB` PSS (`1888.1` / `1098.4 MiB` RSS) | `50` / `26` proc (`8` / `4` живых WebProc) |
| 1 вкладка, 8 кросс-ориджин редиректов (13s) | `346.4 MiB` PSS / `742.6 MiB` RSS (`20` proc) | `3` WebProc после `takeweb-reap-idle` |
| 10 активных вкладок до сна (15s цикл) | `866.3 MiB` PSS / `2318.7 MiB` RSS (`62` proc) | Пик перед гибернацией |
| 10 вкладок после гибернации (+22s простоя) | `268.5 MiB` PSS (`-69.0%`) / `471.4 MiB` RSS (`-79.7%`, `8` proc) | Все фоновые вкладки выгружены |

Chrome запускается быстрее, тогда как TakeWeb расходует меньше ОЗУ в одиночной/ленивых вкладках и после гибернации. Полные таблицы и оговорки приведены в [BENCHMARKS.ru.md](BENCHMARKS.ru.md) (английская версия: [BENCHMARKS.md](BENCHMARKS.md)).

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
| `TAKEWEB_MAX_LIVE_TABS` | целое (`>=1`) | Ручной лимит живых вкладок вместо автоподбора по ОЗУ |
| `TAKEWEB_MIN_INACTIVE_AGE_SECS` | целое | Порог простоя в секундах до LRU-выгрузки |
| `TAKEWEB_SUSPEND_TIMEOUT_SECS` | целое | Таймаут простоя до фонового усыпления в `MemoryManager` (по умолчанию `15`) |
| `TAKEWEB_HIBERNATE_TIMEOUT_SECS` | целое | Таймаут простоя до гибернации вкладок (по умолчанию `600`) |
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
target/release/takeweb --test-suite
python3 benchmarks/privacy_stress_audit.py
```

Правила участия в разработке описаны в [CONTRIBUTING.md](CONTRIBUTING.md), история изменений - в [CHANGELOG.md](CHANGELOG.md).

## Лицензия

GPL-3.0-or-later, текст в [LICENSE](LICENSE). Лицензии встроенных списков фильтров, компонентов перевода и зависимостей перечислены в [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). Автор: [@dezaetterg](https://github.com/dezaetterg).
