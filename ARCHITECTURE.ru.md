[English](ARCHITECTURE.md) | **Русский**

# Архитектура TakeWeb

Документ описывает модель процессов, управление памятью, конфигурацию графики, подсистему хранения и вспомогательные модули TakeWeb (`0.2.0-beta`).

## 1. Модель процессов и разделение привилегий

TakeWeb использует многопроцессную архитектуру WebKitGTK 6.0 с разделением интерфейса, сетевого стека и недоверенного веб-содержимого на отдельные процессы ОС.

```text
+------------------------------------------------------------------------+
|                      UI Process (takeweb)                              |
|  - Главный поток GTK4 / Libadwaita                                     |
|  - Управление окнами, вкладками, боковой панелью, адресной строкой     |
|  - Планировщик MemoryManager                                           |
|  - Асинхронный воркер базы данных (AsyncDb)                            |
+------------------------------------------------------------------------+
         |                                           |
         | IPC (Unix Sockets)                        | IPC (Unix Sockets)
         v                                           v
+-----------------------------+       +----------------------------------+
|   WebKitNetworkProcess      |       |      WebKitWebProcess            |
|  - Сетевой стек, сокеты     |       |  (в песочнице Bubblewrap / bwrap)|
|  - HTTP дисковый кеш (LRU)  |       |  - Парсер HTML / CSS             |
|  - Cookie и HSTS хранилище  |       |  - Движок JavaScriptCore         |
|  - WebKit Content Filter    |       |  - Растеризатор Skia             |
+-----------------------------+       +----------------------------------+
```

### 1.1. Процесс интерфейса (`takeweb`)
Координатор приложения:
* Отрисовывает окна, вкладки и меню средствами GTK4 и Libadwaita.
* Маршрутизирует пользовательский ввод, горячие клавиши и события вкладок.
* Управляет состоянием браузера в SQLite (`browser.db`). Запись телеметрии, настроек, масштаба и истории вынесена из главного потока GTK в фоновый поток `AsyncDb` через ограниченный канал `sync_channel(4096)` (неблокирующий `try_send` для счётчиков трекеров, дедлайн сброса `next_flush_at` без голодания и разовый `prune_tracker_stats()` на транзакцию).
* Держит в памяти кэш горячих чтений UI (закладки, масштаб по доменам, счётчики групп вкладок, настройки автоперевода, исключения Take Shield).
* Выполняет компиляцию и перезагрузку разделённых движков `adblock-rust` в фоне со счётчиком поколений `adblock_reload_gen`, вызывает `scriptlet_for_url()` на `LoadEvent::Committed`, потоково скачивает обновления фильтров с инкрементальным лимитом 25 МБ (`adblock_updater.rs`) и кодирует фавиконки (`<= 256x256`, `<= 512 КБ`) на одном фоновом воркере (`sync_channel(64)`).

### 1.2. Сетевой процесс (`WebKitNetworkProcess`)
Обрабатывает сетевые протоколы отдельно от парсинга документов:
* Управляет DNS-кэшем, TLS-сессиями и дисковым кэшем HTTP.
* Ограничивает дисковый кэш лимитом 500 МБ с помощью безопасной к симлинкам стартовой LRU-очистки до инициализации `NetworkSession`.
* Через расширение `libtakeweb_web_extension.so` (`on_send_request`) выполняет сетевую фильтрацию `adblock-rust` (ленивая подгрузка `engine-*-network.dat` при первом активном HTTP/HTTPS-запросе) и очистку параметров URL за O(1) с лимитом 16 КБ в `takeweb-privacy`, а при отсутствии расширения использует запасной вариант `WebKitUserContentFilterStore`. Поиск `.so` проверяет `TAKEWEB_WEB_EXTENSION_DIR`, пути рядом с бинарником (включая кэш стейджинга), `/usr/lib/takeweb/extensions`, `/usr/local/lib/takeweb/extensions` и затем `~/.local/share/takeweb/extensions` (поэтому системная установка `.deb` всегда выбирает `/usr/lib/takeweb/extensions` раньше пользовательского каталога).

### 1.3. Процесс веб-содержимого (`WebKitWebProcess`)
Исполняет код веб-страниц внутри песочницы Bubblewrap (`bwrap`):
* Доступ к ФС ограничен системными каталогами только на чтение (шрифты, иконки, темы, драйверы DRI/OpenGL). Внутри `libtakeweb_web_extension.so` изолированная конфигурация fontconfig загружается напрямую через `FcConfigParseAndLoad`/`FcConfigSetCurrent` без установки переменной `FONTCONFIG_FILE` в окружении процесса, а настройки часового пояса и языка применяются через JS/WebKit API без небезопасного вызова `setenv` в многопоточном `WebKitWebProcess`.
* Переходы со сторонних сайтов на `file://` и `take://` блокируются при обычных кликах, клике средней кнопкой, через контекстное меню и `window.open("")`. Диалоги выбора файла проверяют принадлежность `WebView` к активной вкладке/split-панели и режиму и показывают origin-домен в заголовке.
* Схема `take://` зарегистрирована как `display_isolated` + `local` с `Cross-Origin-Resource-Policy: same-origin`. Пользовательские обои стартовой страницы декодируются с проверками размера, magic-байтов и IHDR и раздаются раздельно через `take://start/custom_wallpaper` (`0o600` на диске, запрещено в эфемерных вкладках) и `take://start/private_custom_wallpaper` (только в ОЗУ, только в эфемерных вкладках). Схема `take-bergamot://` проверяет точный хост `take://translator`, а `take://test-suite` доступен только при флаге `--test-suite` в debug-сборках.
* Внутренние обработчики сообщений (`takeCosmetic`, `trackerBlocked`, `fingerprintDefended`, `settingsChange`, `takeAction`, `takeMedia`, `takeTranslate`, `takeReaderMode`) изолированы в мире `takeweb-ipc` с CSPRNG-токенами, лимитами размера JSON и ограничением частоты (rate-limit).

## 2. Управление оперативной памятью

TakeWeb снижает удержание ОЗУ неактивными вкладками за счёт ленивой инициализации, адаптивного лимита живых вкладок и выгрузки вкладок.

### 2.1. Глобальный аллокатор памяти (`mimalloc`)
UI-процесс использует `mimalloc` (`#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;`). При интенсивных аллокациях из C-библиотек (GLib, GTK4, WebKitGTK) `mimalloc` снижает фрагментацию и быстрее возвращает освобождённые страницы ОС по сравнению со стандартными аренами `glibc`.

### 2.2. Ленивая загрузка вкладок (Lazy Tab Loading)
При открытии набора URL на старте, восстановлении сессии или открытии ссылок в фоне TakeWeb откладывает создание `WebView` и создаёт контейнер `BrowserTab::new_lazy`:
* **Индикация и кэшированные иконки:** Сразу загружает favicon из дискового кэша `FaviconManager::global().get_cached(&domain)` (при отсутствии выводит символическую иконку) и показывает индикатор спящей вкладки (`weather-clear-night-symbolic`, запасная `weather-few-clouds-symbolic`) с подсказкой.
* **Отсутствие дочерних процессов:** До первого выбора вкладки не запускается ни `WebKitWebProcess`, ни песочница Bubblewrap.
* **Пробуждение по клику:** При переходе на вкладку `restore_tab` включает спиннер, убирает индикатор сна, создаёт `WebView` и запускает навигацию.

### 2.3. Выгрузка вкладок (Tab Discarding)
Когда фоновая вкладка превышает порог простоя или вытесняется по LRU:
1. `view.session_state()` сериализует стек истории (Назад/Вперёд), позицию прокрутки и состояние форм в `WebKitWebViewSessionState`.
2. Фиксируется текущая позиция воспроизведения (`currentTime`) активного `HTMLMediaElement`.
3. Виджет `WebView` удаляется из GTK-контейнера (`discard_tab`).
4. WebKitGTK завершает связанный `WebKitWebProcess`, освобождая память DOM, JIT JavaScript и Skia-буферов.
5. Сериализованное состояние сохраняется в `DiscardedTabState`, а на вкладке остаются favicon и индикатор сна.
6. При выборе вкладки `restore_tab` создаёт `WebView`, вызывает `restore_session_state` и возвращается к `list.current_item()`.

### 2.4. LRU-лимит и защита открытой работы
Контроллер в [`src/ui/window/tab_controller/lifecycle.rs`](src/ui/window/tab_controller/lifecycle.rs) соблюдает следующие правила:
* **Адаптивный лимит живых вкладок:** Если `TAKEWEB_MAX_LIVE_TABS` не задана, базовый лимит равен `4` (<=4 GiB), `6` (<=8 GiB), `8` (<=16 GiB) или `10` (>16 GiB). С проприетарным драйвером NVIDIA он не превышает `4`. При дефиците памяти автоматический лимит снижается до `(cap / 2).max(3)`.
* **Защита несохранённых форм (`has_dirty_form`):** Ввод в `input`, `textarea` и `contenteditable` отслеживается через IPC `takeMedia`. Вкладки с несохранёнными данными не выгружаются при обычной нехватке лимита; при пропуске защищённой вкладки `MemoryManager` выставляет кулдаун `60s` (`discard_cooldown_until`).
* **Пороги простоя:** Минимальный возраст бездействия до LRU-выгрузки составляет `5s` при автоматическом лимите NVIDIA, при явном лимите или `total_live > max_live_tabs * 2`, и `10s` в остальных случаях (`TAKEWEB_MIN_INACTIVE_AGE_SECS`). Таймеры фонового усыпления и гибернации в `MemoryManager` по умолчанию равны `180s` (`TAKEWEB_SUSPEND_TIMEOUT_SECS`, `60s` при нехватке ОЗУ / >6 фоновых вкладок) и `900s` (`TAKEWEB_HIBERNATE_TIMEOUT_SECS`, `300s` при нехватке ОЗУ / >6 фоновых вкладок).
* **Синхронизация URL навигации:** Переходы и редиректы обновляют `requested_url` по `connect_uri_notify` и `LoadEvent::Committed`, чтобы после пробуждения открывался актуальный URL.
* **Исключения:** Текущая выбранная вкладка и вкладки, воспроизводящие звук (`view.is_playing_audio()`), не выгружаются.

### 2.5. Ленивая инъекция скриптов, кэши и сброс `WebProcessCache`
* **Скрипты по требованию и ограниченные структуры:** Режим чтения (`reader_mode.js`) и Bergamot WASM запускаются через `evaluate_javascript` только при вызове (`translator.inflight_requests` использует составные ключи `tab_id:request_id`, ограничен `256` записями и очищается при закрытии вкладки). На `LoadEvent::Finished` вызов `detectPageLanguage()` пропускается, если переводчик не внедрялся. По каждой вкладке `blocked_trackers` дедуплицируется через `HashSet` и ограничен `512` доменами.
* **Кэш SQLite и HTTP:** Для SQLite задаётся `PRAGMA cache_size = -2000` (~2 МБ на соединение) с выносом записи в `AsyncDb`; дисковый HTTP-кэш ограничен 500 МБ по LRU.
* **PageCache и кросс-доменные процессы:** `enable_page_cache` по умолчанию выключен (`TAKEWEB_ENABLE_PAGE_CACHE=1`). Из-за `ProcessSwapOnCrossSiteNavigation` в WebKitGTK 2.52+ старые процессы при редиректах могут оставаться в `WebProcessCache`. Отложенная проверка в фоновом потоке (`1.5s` задержка/cooldown, флаг `reclaim_inflight`, пропуск при `is_loading()` в любой вкладке или Split View) читает число и RSS дочерних `WebKitWebProcess` в `/proc`, масштабирует бюджет RSS под активные view (включая Split View и виджет переводчика, не трогая процессы при `wp_count <= live_tabs`) и отправляет `takeweb-reap-idle` в `libtakeweb_web_extension.so` для самозавершения осиротевших процессов через `_exit(0)`.

### 2.6. Калибровка WebKit MemoryPressure
При запуске `detect_memory_pressure_plan` и `detect_web_process_memory_pressure_plan` в [`src/browser/performance/memory.rs`](src/browser/performance/memory.rs) читают `/proc/meminfo` и задают пороги для `NetworkSession` и `WebContext` (интервал опроса 4s):

| ОЗУ системы / режим | Лимит NetworkSession (cons / strict / kill) | Лимит WebKitWebProcess (cons / strict / kill, опрос 4s) |
| :--- | :--- | :--- |
| До 4 GiB или мало свободной ОЗУ (`<15%`) | `256 МБ` (`0.35 / 0.55 / 0.85`) | `768 МБ` (`0.45 / 0.68 / 0.90`) |
| 4 GiB - 8 GiB | `320 МБ` (`0.40 / 0.60 / 0.88`) | `1152 МБ` (`0.45 / 0.68 / 0.90`) |
| Свыше 8 GiB | `384 МБ` (`0.45 / 0.65 / 0.90`) | `1792 МБ` (`0.45 / 0.68 / 0.90`) |

Таймер `MemoryManager` также переключает `CacheModel` между `DocumentBrowser` и `DocumentViewer`, если свободной памяти хоста `<15%` либо число или RSS дочерних `WebKitWebProcess` превышает бюджет.

## 3. Графический конвейер и аппаратные профили

Конфигурация графики рассчитывается до инициализации GTK в [`src/browser/performance/`](src/browser/performance/):

```text
[Запуск takeweb]
       |
       v
[Определение GPU и сессии] ---> (sysfs /sys/class/drm, активные дисплеи, PRIME env)
       |
       +---> Классификация HardwareProfile (11 вариантов)
       |
       +---> Установка env (GDK_BACKEND, GSK_RENDERER, DMA-BUF, GStreamer, MALLOC_*)
       |     + glibc mallopt(M_TRIM_THRESHOLD=-1, 65536 / M_ARENA_MAX=-8, 2)
       |
       +---> Опциональный execve() re-exec только при TAKEWEB_FORCE_GRAPHICS_REEXEC=1
       |
       v
[Инициализация GTK4 и WebKit]
```

### 3.1. Классификация аппаратных профилей
Функция `classify_hardware_profile` в [`src/browser/performance/profile.rs`](src/browser/performance/profile.rs) сопоставляет `/sys/class/drm/card*`, драйвер ядра, тип сессии и `DISPLAY`/`WAYLAND_DISPLAY` с одним из 11 вариантов `HardwareProfile`, а [`src/browser/performance/gpu.rs`](src/browser/performance/gpu.rs) применяет соответствующие переменные окружения:

| Вариант `HardwareProfile` | Условие / оборудование | Фактическая конфигурация в `gpu.rs` |
| :--- | :--- | :--- |
| `NvidiaProprietaryWaylandX11` | Проприетарный драйвер NVIDIA в Wayland при наличии `DISPLAY` | По умолчанию нативный Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=gl` на GTK 4.16+ или `ngl` на 4.14-4.15, `EGL_PLATFORM=wayland`), при `--x11` / `graphics_backend=x11` - XWayland (`GDK_BACKEND=x11`, `GSK_RENDERER=gl`, `EGL_PLATFORM=x11`); общие флаги: `WEBKIT_FORCE_DMABUF_RENDERER=1`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, `WEBKIT_FORCE_COMPOSITING_MODE=1`, `WEBKIT_GST_DISABLE_GL_SINK=1`, запрет `nv*dec` в `GST_PLUGIN_FEATURE_RANK`, `__GL_SHADER_DISK_CACHE=1` |
| `NvidiaProprietaryPureWayland` | Проприетарный драйвер NVIDIA в чистом Wayland (без `DISPLAY`) | Нативный Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=gl` на GTK 4.16+ или `ngl` на 4.14-4.15, `EGL_PLATFORM=wayland`) и перечисленные выше флаги DMA-BUF, VBlank, композитинга, кэша шейдеров и GStreamer |
| `NvidiaProprietaryX11` | Проприетарный драйвер NVIDIA в X11-сессии | `GDK_BACKEND=x11`, `GSK_RENDERER=gl`, `EGL_PLATFORM=x11` (переопределяет устаревший `wayland`) и перечисленные выше флаги NVIDIA |
| `NvidiaNouveau` | Открытый драйвер `nouveau` | Базовые настройки `gpu.rs` (`WEBKIT_SKIA_GPU_PAINTING_THREADS=0`, если определяется как NVIDIA без ветки проприетарного Wayland/X11; без форсирования VA-API) |
| `IntelModern` | Intel Gen 11+, Iris Xe, Arc (`xe` или новые ID `i915`) | Штатный бэкенд GDK/GSK, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, приоритет VA-API кодеков (`GST_PLUGIN_FEATURE_RANK`) |
| `IntelLegacy` | Intel Gen 7-9 Haswell/Skylake (старые ID `i915`) | Штатный бэкенд GDK/GSK, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, приоритет VA-API кодеков (`GST_PLUGIN_FEATURE_RANK`) |
| `AmdRadeon` | AMD Radeon (`amdgpu`, `radeon`) | Штатный бэкенд GDK/GSK, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, приоритет VA-API кодеков (`GST_PLUGIN_FEATURE_RANK`) |
| `VirtualMachineAccelerated` | ВМ с `/dev/dri/renderD*` (`virtio_gpu`, `vmwgfx`, `vboxvideo`, `bochs-drm`, `qxl`, либо hypervisor DMI/CPU) | `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1` |
| `SoftwareRendering` | `TAKEWEB_SOFTWARE_RENDERING=1`, `LIBGL_ALWAYS_SOFTWARE=1`, `GALLIUM_DRIVER=llvmpipe`/`softpipe` или отсутствие `/dev/dri/renderD*` | `GSK_RENDERER=cairo`, `WEBKIT_DISABLE_DMABUF_RENDERER=1`, `WEBKIT_DISABLE_COMPOSITING_MODE=1`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=0` |
| `ArmLowPower` | Одноплатные ARM (`v3d`, `vc4` или `<=4` ядер) | `WEBKIT_DISABLE_TBS=1`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1` |
| `ArmModern` | Современные ARM64 (`asahi`, `panfrost`, `lima`, >4 ядер) | `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, а при `<=4` ядер также `WEBKIT_DISABLE_TBS=1` |

Для всех профилей также задаются `MALLOC_TRIM_THRESHOLD_=65536`, `MALLOC_ARENA_MAX=2` (дополняется вызовом `mallopt` в `memory.rs`) и `WEBKIT_SKIA_CPU_PAINTING_THREADS` (`1..=4` через `painting_threads_for`). Определение VA-API проверяет устройства Intel (`0x8086`) и AMD (`0x1002`) в `/sys/class/drm` независимо от наличия дискретной NVIDIA и добавляет в `GST_PLUGIN_FEATURE_RANK` приоритет `vah264dec`, `vaapih264dec`, `vavp9dec`, `vaapivp9dec`, `vaav1dec`, `vaapidecodebin`.

### 3.2. Гибридная графика (Optimus / PRIME)
На ноутбуках со встроенным видеоядром Intel/AMD и дискретной NVIDIA:
1. `scan_all_gpus` проверяет `/sys/class/drm/card*-*/status`, определяя адаптер с подключённым дисплеем (`eDP-1`, `HDMI-A-1`).
2. Если подключённый boot-дисплей висит на iGPU, `resolve_active_gpu` выбирает встроенную графику, если явно не заданы переменные offload (`__NV_PRIME_RENDER_OFFLOAD=1`, `__GLX_VENDOR_LIBRARY_NAME=nvidia`, `DRI_PRIME=1`) или `TAKEWEB_NVIDIA=1` / `TAKEWEB_GPU_VENDOR`.

### 3.3. Обходы ограничений композиторов и WebKitGTK
* **Нативный Wayland по умолчанию на NVIDIA и X11 fallback:** в Wayland-сессиях с проприетарным драйвером NVIDIA `auto` и `--wayland` запускают чистый Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=ngl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_FORCE_COMPOSITING_MODE=1`), а при `--x11`, `graphics_backend=x11` или в X11-сессии выбирается совместимость X11/XWayland (`GDK_BACKEND=x11`, `GSK_RENDERER=gl`, `EGL_PLATFORM=x11`).
* **Буферизация в ВМ:** ускоренные виртуальные GPU (`virgl`, `vmwgfx`, `vboxvideo`) получают `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` для обхода сбоев DMA-BUF.
* **Скролл на ARM:** на архитектуре ARM с `<=4` ядер выставляется `WEBKIT_DISABLE_TBS=1` для предотвращения гонок в потоке отскока прокрутки.

### 3.4. Потоки растеризации, `WebKitSettings` и тёмная тема raw-документов
* `WEBKIT_SKIA_CPU_PAINTING_THREADS`: `1` (<=2 ядер), `2` (<6), `3` (<12), `4` (>=12 ядер).
* `WEBKIT_SKIA_GPU_PAINTING_THREADS`: `1` на аппаратном GPU (`0` при программном рендеринге или fallback-ветке NVIDIA).
* Флаги `WebKitSettings`: включаются `AcceleratedCompositingForFixedPosition`, `EventHandlerDrivenSmoothKeyboardScrolling`, `UseDamagingInformationForCompositing`, а также `UseGiantTiles` (при `is_hardware_compositing_active()`) и `ForceCompositingMode` (по `should_force_compositing_mode()`), совместно с опциональным `TAKEWEB_FORCE_VBLANK_TIMER=1`.
* **Тёмная тема для raw-документов:** для ответов `text/plain` и `*+json` оформление в мире `takeweb-ipc` применяется только после проверки `mime_type` у `main_resource` в Rust и сбрасывается при живом переключении `dark -> light` (включая Split View).

## 4. Подсистема хранения данных

Пользовательские данные хранятся локально в SQLite в `~/.local/share/takeweb/` (права `0700` на каталог, `0600` на `browser.db`, `session.json` и оффлайн-экспорты):
* **Путь:** `~/.local/share/takeweb/browser.db`.
* **Режим журнала:** WAL (Write-Ahead Logging) для параллельного чтения без блокировки фоновой записи.
* **Синхронизация:** `PRAGMA synchronous = NORMAL`.
* **Полнотекстовый поиск:** виртуальная таблица `omnibox_fts` (SQLite FTS5) с триггерами автообновления по закладкам и истории.

## 5. Хранение Cookie и изоляция данных сайтов

* **Хранилище сайтов:** cookies, `localStorage`, `IndexedDB` и HSTS изолированы через `WebKitWebsiteDataManager` в `~/.local/share/takeweb/` (`0700` / `0600`).
* **Разделение с деревом исходников:** каталог профиля располагается в стандартном XDG-дереве данных вне рабочего каталога репозитория и исключён в `.gitignore`.
* **Приватный режим:** использует эфемерный контекст (`WebKitWebsiteDataManager(is_ephemeral = true)`) с отдельными ротируемыми `private_session_secret` / `private_bridge_token`, RAM-исключениями без утечки в обычные процессы и экранной блокировкой `PrivateSessionGuard` (UI screen-lock на `600 000` итерациях PBKDF2-HMAC-SHA256 на базе RustCrypto в release, задержка после 3 неверных попыток, зануление секретов через `zeroize` и D-Bus интерфейсы блокировки экрана; память `WebKitWebProcess` не шифруется).
* **Политика cookie:** по умолчанию задана `WebKitCookieAcceptPolicy::NoThirdParty` при активном WebKit ITP.

## 6. Локальный переводчик (Bergamot WASM)

* **Локальное выполнение:** перевод страниц и выделенного текста выполняется в изолированном WebWorker на движке Mozilla Bergamot (WASM) без передачи текста на внешние серверы.
* **Модели и раздача по схеме:** веса моделей скачиваются по запросу в `~/.local/share/takeweb/models/bergamot/` и отдаются только странице `take://translator` через allowlist-схему `take-bergamot://models/<pair>/<file>` и `take-bergamot://wasm/<file>` ([`src/browser/scheme_handler.rs`](src/browser/scheme_handler.rs)).

## 7. Дополнительные подсистемы

* **Reader Mode:** скрипт извлечения основного текста (`reader_mode.js`) убирает рекламу, меню и трекеры, поддерживает светлую и тёмную тему.
* **Split View (`F3` / `Ctrl+\`):** разделение окна на две панели через `GtkPaned` с независимыми `WebView` и выбором вкладок.
* **App Mode (`--app=<URL>`):** запуск сайтов в отдельном окне без адресной строки и создание `.desktop`-ярлыков в `~/.local/share/applications/`.
* **Локализация (`i18n`):** встроенные словари `en.json` и `ru.json` с проверкой паритета ключей в юнит-тестах, резервом на `en` и автоопределением системной локали.
* **Встроенная тема иконок:** 64 символьных SVG-иконки вкомпилированы в бинарник и регистрируются в GTK4, обеспечивая отображение элементов интерфейса независимо от системной темы и DE/WM (GNOME, KDE, Hyprland, Sway, i3, XFCE).
* **Интеграция MPRIS:** регистрирует `org.mpris.MediaPlayer2.takeweb` в D-Bus (Waybar, виджеты KDE, `playerctl`); обработчики медиа на странице проверяют `e.isTrusted`, ограничивают частоту и отрезают query/fragment (`origin + pathname`).
