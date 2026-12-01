[English](ARCHITECTURE.md) | **Русский**

# Архитектура TakeWeb

Документ описывает внутреннее устройство, модель изоляции процессов, графический конвейер и алгоритмы управления ресурсами в TakeWeb.

## 1. Модель процессов и изоляция

TakeWeb построен на базе многопроцессной архитектуры WebKitGTK 6.0 с разделением привилегий и адресных пространств.

```
+------------------------------------------------------------------------+
|                      UI Process (takeweb)                             |
|  - Главный поток GTK4 / Libadwaita                                     |
|  - Управление окнами, вкладками, боковой панелью, адресной строкой    |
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

### 1.1. Процесс интерфейса (UI Process)
Является координатором приложения. Выполняет:
* Рендеринг элементов графического окружения средствами GTK4 и Libadwaita.
* Маршрутизацию действий пользователя между вкладками.
* Управление состоянием браузера через локальную БД SQLite (`browser.db`). Запись истории, настроек, масштаба и счётчиков трекеров вынесена из потока UI в фоновый поток `AsyncDb` по ограниченному каналу `sync_channel(4096)` (неблокирующий `try_send` для телеметрии, жёсткий дедлайн сброса `next_flush_at` без голодания и разовый `prune_tracker_stats()` на транзакцию), а горячие чтения UI (закладки, zoom по доменам, счётчики групп вкладок, настройки автоперевода, исключения щита) кэшируются в памяти. Загрузка и компиляция разделённых списков `adblock-rust` полностью вынесены в фон со счётчиком поколений `adblock_reload_gen`, на `LoadEvent::Committed` вызывается лёгкий `scriptlet_for_url()`, обновления списков фильтров (`adblock_updater.rs`) скачиваются потоково с инкрементальным лимитом `25 МБ`, а кодирование PNG-фавиконок (`<= 256x256`, `<= 512 КБ`) выполняется единым фоновым воркером с каналом `sync_channel(64)`.

### 1.2. Сетевой процесс (WebKitNetworkProcess)
Выполняет обработку сетевых протоколов отдельно от парсинга веб-страниц:
* Хранит кеш DNS, TLS-сессии и дисковый кеш HTTP.
* Ограничивает размер дискового кеша жестким лимитом 500 МБ. Фоновый поток выполняет асинхронную ротацию каталога кеша по алгоритму LRU.
* Через расширение `libtakeweb_web_extension.so` (`on_send_request`) выполняет сетевую фильтрацию `adblock-rust` (лениво подгружаемый `engine-*-network.dat` при первом HTTP(S)-запросе) и очистку URL за O(1) с лимитом 16 КБ в `takeweb-privacy`, а в качестве резерва использует скомпилированные правила `WebKitUserContentFilterStore`. Системные пути расширений (`/usr/lib/takeweb/extensions`, `/usr/local/lib/takeweb/extensions`) проверяются раньше пользовательских каталогов.

### 1.3. Процесс веб-содержимого (WebKitWebProcess)
Исполняет недоверенный сетевой код страниц. Защищен песочницей Bubblewrap (`bwrap`):
* Доступ к локальной файловой системе изолирован: открыты только системные пути (шрифты, иконки, темы, DRI/OpenGL), а изоляция личных шрифтов загружается напрямую в `libtakeweb_web_extension.so` через `FcConfigParseAndLoad`/`FcConfigSetCurrent` без записи `FONTCONFIG_FILE` в окружение процесса. Переменные часового пояса/локали в процессе применяются однократно при инициализации через `OnceLock`.
* Переходы с внешних сайтов на `file://` и `take://` заблокированы для обычных кликов, средней кнопки мыши, контекстного меню и `window.open("")`, а запросы выбора файла проверяют принадлежность `WebView` к активной вкладке/split-панели и текущему режиму, отображая origin-домен в заголовке диалога.
* `take://` зарегистрирована как `display_isolated` + `local` с `Cross-Origin-Resource-Policy: same-origin`; кастомные обои стартовой страницы декодируются в UI с проверкой magic-байтов/IHDR против pixel-bomb и раздаются через `take://start/custom_wallpaper` (`0o600` на диске, запрет с эфемерного профиля) и `take://start/private_custom_wallpaper` (только RAM, только в эфемерных вкладках). Схема `take-bergamot://` проверяет точный хост `take://translator`, а `take://test-suite` доступен только с флагом `--test-suite`.
* Все внутренние IPC-обработчики (`takeCosmetic`, `trackerBlocked`, `fingerprintDefended`, `settingsChange`, `takeAction`, `takeMedia`, `takeTranslate`, `takeReaderMode`) изолированы в мире `takeweb-ipc` с CSPRNG-токенами, лимитами размера JSON и ограничением частоты (rate-limit).

## 2. Управление оперативной памятью

Система контроля ресурсов минимизирует удержание оперативной памяти неактивными вкладками.

### 2.1. Глобальный аллокатор памяти (`mimalloc`)
TakeWeb использует аллокатор `mimalloc` от Microsoft (`#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;`). В многопоточных графических приложениях со сложным взаимодействием с C-библиотеками (GLib, GTK4, WebKitGTK) стандартный аллокатор `glibc` страдает от фрагментации кучи и удержания памяти в TLS-аренах потоков. `mimalloc` активно утилизирует свободные страницы и немедленно возвращает память операционной системе.

### 2.2. Ленивая загрузка вкладок (Lazy Tab Loading) и визуальная индикация
При открытии нескольких ссылок при старте, восстановлении предыдущей сессии или открытии ссылок в фоне TakeWeb откладывает создание `WebView`. Создается легковесный контейнер `BrowserTab::new_lazy`:
* **Визуальный статус и кэшированные иконки**: Вкладка сразу загружает favicon домена из локального дискового кэша `FaviconManager::global().get_cached(&domain)`. При его отсутствии выводится символическая иконка. Индикатор в виде облачка (`weather-few-clouds-symbolic`) и подсказка ("Спящая вкладка") явно информируют пользователя о состоянии сна.
* **Нулевой оверхед по процессам**: Дочерние процессы `WebKitWebProcess` и песочница Bubblewrap не создаются (0 байт расхода RAM) до первого перехода на вкладку.
* **Плавное пробуждение**: При клике на вкладку `restore_tab` включает спиннер загрузки, убирает индикатор облачка, создает `WebView` и запускает сессию.

### 2.3. Безопасная гибернация вкладок (Safe Tab Discarding)
Когда фоновая вкладка долго простаивает или вытесняется по LRU-лимиту:
1. `view.session_state()` сериализует полный стек истории переходов (Назад/Вперед), координаты скролла и значения стандартных форм в компактный объект `WebKitWebViewSessionState`.
2. Фиксируется текущий прогресс воспроизведения видео и аудио (`currentTime`).
3. Виджет `WebView` отвязывается от контейнера GTK и удаляется (`discard_tab`).
4. WebKitGTK корректно завершает дочерний процесс `WebKitWebProcess`, освобождая память DOM, JIT JavaScript и Skia-буферов.
5. Сериализованное состояние и метаданные сохраняются в `DiscardedTabState`.
6. Вкладка сохраняет иконку сайта и отображает индикатор спящего режима.
7. При переходе на вкладку `restore_tab` воссоздает `WebView`, вызывает `restore_session_state` и восстанавливает позицию `list.current_item()`, возвращая историю Назад/Вперед, позицию прокрутки и таймкод медиа.

### 2.4. LRU-лимит, защита несохраненных форм и инварианты стабильности
Для ограничения расхода памяти без потери открытой работы используется адаптивный LRU-лимит в [`src/ui/window/tab_controller/lifecycle.rs`](src/ui/window/tab_controller/lifecycle.rs):
* **Адаптивный лимит живых вкладок:** если `TAKEWEB_MAX_LIVE_TABS` не задана, функция `calculate_max_live_tabs_for_ram` выбирает порог по ОЗУ: `4` (<=4 GiB), `6` (<=8 GiB), `8` (<=16 GiB) и `10` (>16 GiB), уменьшая его до `(cap / 2).max(3)` при включённом режиме нехватки памяти.
* **Защита несохранённых форм (`has_dirty_form`) и кулдаун:** ввод в `input`, `textarea` и `contenteditable` отслеживается через IPC `takeMedia`. Вкладки с несохранённым текстом не выгружаются при обычной многозадачности, а при отклонении выгрузки `MemoryManager` ставит кулдаун `60s` (`discard_cooldown_until`) вместо повторов каждые 5 секунд.
* **Пороги простоя до выгрузки:** `5s` (при явном `TAKEWEB_MAX_LIVE_TABS` или `total_live > max_live_tabs * 2`), и `10s` в остальных случаях (переопределяется через `TAKEWEB_MIN_INACTIVE_AGE_SECS`).
* **Синхронизация URL навигации:** переходы и редиректы обновляют `requested_url` по `connect_uri_notify` и `LoadEvent::Committed`, чтобы пробуждаемая вкладка возвращалась на актуальный адрес.
* **Инвариант безопасности:** активная вкладка и вкладки, воспроизводящие аудио или видео (`view.is_playing_audio()`), защищены от выгрузки.

### 2.5. Ленивая инжекция скриптов, кэши и сброс `WebProcessCache`
* **Ленивые скрипты и ограниченные структуры:** скрипты режима чтения и Bergamot WASM запускаются только по запросу (`translator.inflight_requests` использует композитные ключи `tab_id:request_id` с лимитом `256` и очищается при закрытии вкладки); на `LoadEvent::Finished` вызов `detectPageLanguage()` пропускается, если переводчик не внедрялся; список `blocked_trackers` вкладки дедуплицируется через `HashSet` и ограничен `512` доменами.
* **Кэш SQLite и диска:** кэш страниц SQLite ограничен через `PRAGMA cache_size = -2000` (~2 МБ на соединение), HTTP-кэш на диске ограничен 500 МБ с фоновой LRU-очисткой.
* **PageCache и кросс-доменные процессы:** `enable_page_cache` по умолчанию выключен (включается через `TAKEWEB_ENABLE_PAGE_CACHE=1`). Так как в WebKitGTK 2.52+ включён `ProcessSwapOnCrossSiteNavigation`, старые процессы при редиректах оседают в `WebProcessCache`. Отложенная проверка (`1.5s` задержка/cooldown, флаг `reclaim_inflight` и пропуск при `is_loading()` в любой вкладке или Split View) в фоновом потоке считывает число и RSS дочерних `WebKitWebProcess` в `/proc`, масштабирует бюджет RSS под количество живых вкладок (включая Split View и виджет переводчика, никогда не трогая процессы при `wp_count <= live_tabs`) и рассылает `takeweb-reap-idle` в `libtakeweb_web_extension.so` для безопасного самозавершения (`_exit(0)`) осиротевших процессов.

### 2.6. Калибровка WebKit MemoryPressure
При запуске `detect_memory_pressure_plan` и `detect_web_process_memory_pressure_plan` читают `/proc/meminfo` и задают пороги для `NetworkSession` и `WebContext`:

| RAM системы / режим | Лимит NetworkSession (cons / strict / kill) | Лимит WebKitWebProcess (cons / strict / kill, опрос 2s) |
| :--- | :--- | :--- |
| До 4 GiB или мало свободной ОЗУ (`<15%`) | `256 МБ` (`0.35 / 0.55 / 0.85`) | `640 МБ` (`0.32 / 0.52 / 0.88`) |
| 4 GiB – 8 GiB | `320 МБ` (`0.40 / 0.60 / 0.88`) | `1024 МБ` (`0.25 / 0.45 / 0.88`) |
| Свыше 8 GiB | `384 МБ` (`0.45 / 0.65 / 0.90`) | `1536 МБ` (`0.20 / 0.36 / 0.88`) |

Таймер `MemoryManager` также переключает `CacheModel` между `DocumentBrowser` и `DocumentViewer`, если свободной памяти хоста `<15%` либо число/RSS дочерних `WebKitWebProcess` превышает бюджет.

## 3. Графический конвейер и аппаратные профили

Конфигурация графики рассчитывается до инициализации GTK в [`src/browser/performance/`](src/browser/performance/):

```text
[Запуск takeweb]
       |
       v
[Определение GPU и окружения] ---> (sysfs DRM, активные дисплеи, переменные PRIME)
       |
       +---> Классификация аппаратного профиля (11 профилей)
       |
       +---> Установка env (GDK_BACKEND, GSK_RENDERER, DMA-BUF, VA-API, MALLOC_*)
       |     + glibc mallopt(M_TRIM_THRESHOLD=-1, 65536 / M_ARENA_MAX=-8, 2)
       |
       +---> Опциональный execve() re-exec только при TAKEWEB_FORCE_GRAPHICS_REEXEC=1
       |
       v
[Инициализация GTK4 и WebKit]
```

### 3.1. Таблица аппаратных профилей

TakeWeb сканирует `/sys/class/drm/card*`, определяет драйвер ядра, выявляет активные выходы дисплеев и сопоставляет систему с одним из 11 профилей:

| Аппаратный профиль | Целевая архитектура / GPU | Конфигурация переменных окружения |
| :--- | :--- | :--- |
| `IntelModern` | Intel Iris Xe, ARC, Gen 12+ (`xe`, `i915`) | `WEBKIT_FORCE_DMABUF_RENDERER=1`, многопоточная загрузка текстур Skia GPU активна |
| `IntelLegacy` | Intel Gen 7 до 9 Haswell/Skylake (`i915`) | `LIBVA_DRIVER_NAME=i965`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1` для исключения блокировок контекста EGL |
| `AmdRadeon` | AMD Radeon RDNA/GCN (`amdgpu`, `radeon`) | `WEBKIT_FORCE_DMABUF_RENDERER=1`, zero-copy DMA-BUF в Wayland/X11, `LIBVA_DRIVER_NAME=radeonsi` |
| `NvidiaProprietaryWayland` | Проприетарный драйвер NVIDIA в Wayland (`auto` или `--wayland`) | `GDK_BACKEND=wayland`, `GSK_RENDERER=ngl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=wayland`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, `WEBKIT_FORCE_COMPOSITING_MODE=1` |
| `NvidiaProprietaryX11Compat` | Проприетарный драйвер NVIDIA в X11 или XWayland (`--x11` / `graphics_backend=x11`) | `GDK_BACKEND=x11`, `GSK_RENDERER=gl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, `EGL_PLATFORM=x11`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`, `WEBKIT_FORCE_COMPOSITING_MODE=1` |
| `NvidiaNouveau` | Открытый драйвер NVIDIA (`nouveau`) | `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` для защиты от зависаний буферов Gallium |
| `ArmModern` | Современные ARM64, Apple Silicon Asahi (`asahi`, `panfrost`) | Нативное DMA-BUF zero-copy ускорение, адаптивное масштабирование рабочих потоков |
| `ArmLowPower` | Raspberry Pi Broadcom VideoCore (`v3d`, `vc4`, `<=4` ядер) | `WEBKIT_DISABLE_TBS=1` для предотвращения падений в потоках скролла, потоки CPU ограничены до 2 |
| `VirtualMachineAccelerated` | QEMU/KVM virgl, VMware vmwgfx, VirtualBox vboxvideo | `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` для стабильной разделяемой памяти без сбоев DRM буферов хоста |
| `SoftwareRendering` | llvmpipe, softpipe, headless или `--disable-gpu` | `GSK_RENDERER=cairo`, `WEBKIT_DISABLE_COMPOSITING_MODE=1`, 1 поток для исключения 100% загрузки CPU |

### 3.2. Обработка гибридной графики (Optimus / PRIME)
В ноутбуках с гибридной графикой (интегрированный процессор Intel или AMD и дискретная карта NVIDIA):
1. TakeWeb проверяет статус подключения `/sys/class/drm/card*-*/status`, определяя физически подключенный экран (`eDP-1`, `HDMI-A-1`).
2. Если внутренний дисплей работает от встроенного видеоядра, браузер сохраняет нативный Wayland и передает рендеринг процессору Intel/AMD, снижая энергопотребление.
3. При наличии флагов PRIME offload (`DRI_PRIME=1`, `__NV_PRIME_RENDER_OFFLOAD=1`) TakeWeb автоматически задействует дискретную видеокарту.

### 3.3. Исправления специфичных сбоев композиторов и WebKitGTK
* **Нативный Wayland по умолчанию на NVIDIA и X11 fallback:** в Wayland-сессиях с проприетарным драйвером NVIDIA режимы `auto` и `--wayland` по умолчанию запускают чистый Wayland (`GDK_BACKEND=wayland`, `GSK_RENDERER=ngl`, `WEBKIT_FORCE_DMABUF_RENDERER=1`, перекрывая устаревший `EGL_PLATFORM=x11` на `wayland`, `__GL_SYNC_TO_VBLANK=0`, `WEBKIT_FORCE_COMPOSITING_MODE=1`), автоматически откатываясь на X11/XWayland в чистых X11-сессиях или при явном выборе режима совместимости (`--x11` / `graphics_backend=x11`).
* **Буферизация в виртуальных машинах:** драйверы ускорения в ВМ (`virgl`, `vmwgfx`) нестабильны при экспорте DMA-BUF. Использование `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` сохраняет работу через разделяемую память.
* **Защита скролла на ARM:** на Broadcom VideoCore (Raspberry Pi) параметр `WEBKIT_DISABLE_TBS=1` отключает проблемный поток отскока прокрутки.

### 3.4. Потоки растеризации и лимит кадров
* `WEBKIT_SKIA_CPU_PAINTING_THREADS`: масштабируется через `painting_threads_for(cpu_count)` (`1` до 2 ядер, `2` до 5, `3` до 11, `4` от 12 ядер).
* `WEBKIT_SKIA_GPU_PAINTING_THREADS=1`: один поток загрузки текстур на GPU для снижения риска гонок EGL (`0` при программном рендеринге).
* `WEBKIT_LAYERS_TILE_SIZE=512`: фиксированный размер тайла 512px на NVIDIA + X11/XWayland.
* Публичные флаги `WebKitSettings` (`AcceleratedCompositingForFixedPosition`, `EventHandlerDrivenSmoothKeyboardScrolling`, `UseDamagingInformationForCompositing`, плюс `UseGiantTiles` только при `is_hardware_compositing_active()` и `ForceCompositingMode` по `should_force_compositing_mode()`) совместно с опциональным `TAKEWEB_FORCE_VBLANK_TIMER=1` стабилизируют композитинг и прокрутку.
* **Тёмная тема для raw-документов:** для ответов `text/plain` и `*+json` оформление применяется в мире `takeweb-ipc` только после проверки `mime_type` у `main_resource` в Rust и корректно сбрасывается при переключении в светлую тему (включая Split View).

## 4. Подсистема хранения данных

Вся информация пользователя хранится локально в базе данных SQLite в `~/.local/share/takeweb/` (права `0700` на каталоги и `0600` на `browser.db`, `session.json` и оффлайн-экспорт):
* Путь к файлу: `~/.local/share/takeweb/browser.db`.
* Режим журнала: WAL (Write-Ahead Logging). Обеспечивает одновременное чтение из нескольких потоков без блокировки потока записи.
* Синхронизация: `PRAGMA synchronous = NORMAL` для баланса между сохранностью данных при сбоях питания и скоростью транзакций.
* Полнотекстовый поиск: виртуальная таблица `omnibox_fts` на базе SQLite FTS5 с триггерами автоматического обновления для закладок и истории. Поиск в адресной строке выполняется за время порядка единиц миллисекунд без предварительной загрузки всей истории в оперативную память.

## 5. Хранение Cookie и изоляция данных сайтов

* **Физическое расположение**: Все файлы cookies, localStorage, IndexedDB и HSTS-записи сохраняются изолированно системным менеджером `WebKitWebsiteDataManager` в каталоге `~/.local/share/takeweb/` (с правами `0700` / `0600`).
* **Абсолютная изоляция от репозитория (Zero-Repo)**: Каталог с профилем пользователя находится за пределами рабочей директории браузера в системном дереве XDG и строго исключён в `.gitignore`.
* **Приватный режим (RAM Only и несвязываемость)**: Для приватных окон создаётся эфемерный контекст `WebKitWebsiteDataManager(is_ephemeral = true)` с отдельными ротируемыми `private_session_secret` / `private_bridge_token` (исключения приватных сайтов не утекают в обычные процессы), а блокировка `PrivateSessionGuard` использует PBKDF2-HMAC-SHA256 (`600 000` итераций в release), задержку после 3 ошибок, `write_volatile` зануление и явные D-Bus интерфейсы блокировки экрана.
* **Политика защиты от трекеров**: Браузер форсирует `WebKitCookieAcceptPolicy::NoThirdParty`, предотвращая межсайтовое отслеживание (ITP).

## 6. Локальный нейросетевой переводчик Bergamot WASM

* **Zero-Cloud**: Перевод выполняется полностью офлайн без передачи текста сторонним API (Google, DeepL, Yandex).
* **Архитектура WebWorker**: Перевод страниц и выделенного текста осуществляется через инкапсулированный WebWorker с движком Mozilla Bergamot WASM.
* **Хранилище моделей**: Бинарные веса моделей скачиваются по требованию пользователя в `~/.local/share/takeweb/models/bergamot/` и раздаются локально через зарегистрированную схему `take://models/`.

## 7. Дополнительные подсистемы

* **Reader Mode (Режим чтения)**: Движок парсинга DOM отсекает рекламные блоки, скрипты и медиа, предоставляя чистый структурированный текст с поддержкой светлой/тёмной темы.
* **Split View (Разделенный экран, F3 / Ctrl+\)**: Векторное разбиение рабочего пространства через `GtkPaned` с независимыми процессами и возможностью быстрого выбора вкладки.
* **PWA / App Mode (`--app=<URL>`)**: Компактный запуск веб-приложений без панелей навигации и генератор системных ярлыков `.desktop` в `~/.local/share/applications/`.
* **Локализация (i18n)**: Встроенные ресурсы `en.json` и `ru.json` со сквозным контролем паритета ключей через модульные тесты и динамическим определением системного языка.
* **Встроенная тема иконок TakeWeb**: 64 символьных SVG-иконки встроены в бинарник и автоматически распаковываются/регистрируются для GTK4, гарантируя одинаковый и полный вид интерфейса на любом DE и оконном менеджере (Hyprland, Sway, KDE, i3, XFCE, GNOME).
* **Интеграция MPRIS D-Bus**: управление воспроизведением на `org.mpris.MediaPlayer2.takeweb` (Waybar, виджеты KDE, `playerctl`) с проверкой `e.isTrusted`, троттлингом событий, обрезкой query/fragment (`origin + pathname`) и прямым управлением `<video>`/`<audio>` без доверия глобальным хукам страницы.
