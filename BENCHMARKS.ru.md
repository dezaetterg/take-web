# Тесты производительности и потребления памяти TakeWeb (`0.2.0-beta`)

[English version](BENCHMARKS.md)

Документ содержит замеры `TakeWeb 0.2.0-beta` в сравнении с Google Chrome и LibreWolf под GNU/Linux. Показатели получены на двух указанных тестовых машинах, поэтому на другом оборудовании, драйверах и сайтах расход ОЗУ и скорость могут отличаться.

---

## 1. Методика замеров

### Учёт дерева процессов (`PSS` и `RSS`)
Скрипт [`benchmarks/benchmark.py`](benchmarks/benchmark.py) снимает данные напрямую из Linux `/proc` без сторонних утилит:
1. `_collect_descendants` за один проход читает `/proc/<pid>/stat` и строит дерево дочерних PID (исключая зомби `'Z'`). Для TakeWeb учитываются `takeweb`, `WebKitNetworkProcess`, все `WebKitWebProcess`, `bwrap` и `xdg-dbus-proxy`. Для Chrome - главный процесс, GPU, сеть, zygote и рендереры. Для LibreWolf - главный процесс, socket/RDD/utility-процессы и обработчики Web Content.
2. `measure_tree_memory` суммирует `Pss:` и `Rss:` из `/proc/<pid>/smaps_rollup` по всем PID дерева в MiB.

**Зачем рядом с `RSS` используется `PSS`:** сложение `RSS` по 8-30 процессам в песочнице многократно учитывает общие библиотеки (`libwebkitgtk-6.0`, `libgtk-4`, `libjavascriptcoregtk`, `Mesa`, `glibc`). `PSS` делит общие страницы пропорционально числу отображающих их процессов.

### Изоляция профилей
- TakeWeb запускается во временных каталогах `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, с `GSETTINGS_BACKEND=memory` и уникальным `TAKEWEB_APP_ID`.
- Chrome запускается с отдельным `--user-data-dir` и `--no-first-run --no-default-browser-check --disable-sync --password-store=basic`.
- LibreWolf запускается с изолированными каталогами `XDG_*`, `MOZ_NO_REMOTE=1`, `--no-remote --new-instance --profile <tmp>` и минимальным `user.js`, отключающим диалоги первого запуска и восстановления сессии без изменения стандартных настроек приватности LibreWolf.

### Наборы проверок
1. **Модульные тесты (`cargo test --workspace`):** 245 тестов (`214` в `takeweb`, `26` в `takeweb-privacy`, `5` в `takeweb-web-extension`) проверяют очистку URL, классификатор трекеров, строку GnuTLS, параметры anti-FP, парсеры `/proc`, эвристики давления памяти, конфиг NVIDIA Wayland/X11, разделённый движок `adblock-rust`, `takeweb-reap-idle`, SQLite / `AsyncDb`, гибернацию, `PrivateSessionGuard`, заголовки plain `http://`, нативные `WebKitFeature` и паритет `663` ключей `en.json`/`ru.json`.
2. **Интеграционные проверки движка (`takeweb --test-suite`) и аудит приватности ([`benchmarks/privacy_stress_audit.py`](benchmarks/privacy_stress_audit.py)):** проверяют `backdrop-filter`, веб-шрифты, WebGL, хранилища, медиа и anti-FP векторы в реальном `WebKitGTK 6`.
3. **Стенд замеров ([`benchmarks/benchmark.py`](benchmarks/benchmark.py)):** `--offline` поднимает локальные страницы на `127.0.0.1` (`60` DOM-карточек и `<canvas>`); `--speed` измеряет старт `/ping` и проходы JS/DOM/Font/Canvas/rAF; `--mem-only`, `--sleep-test` и `--cross-origin-test` изолируют замеры памяти.

### Тестовые машины
- **Ноутбук (раздел 2, замер 8 декабря 2026):** Intel Core i5-5300U @ 2.30 GHz (2 ядра / 4 потока), Intel HD Graphics 5500 (рендеринг на iGPU в GNOME 51.1 Wayland; в системе также установлена дискретная NVIDIA GeForce 830M), 16 GiB DDR3 RAM, Arch Linux, ядро `7.3.6-arch1-2`, Mesa `26.3.1`, GTK `4.24.2`, Libadwaita `1.10.0`, WebKitGTK `2.54.4`, LibreWolf `161.0.1-1`.
- **Десктоп — экспериментальный NVIDIA Wayland (разделы 3–4, замер 8 декабря 2026; раздел 5 — ранний прогон XWayland):** NVIDIA RTX 4060, Ryzen 5 5600, 32 GiB DDR4, PikaOS 4, Linux `6.18.55-pikaos`, GNOME 51.0 Wayland, драйвер NVIDIA `580.196.07`, GTK `4.24.0`, Libadwaita `1.10.0`, WebKitGTK `2.52.5`, Chrome `158.0.8127.88`. TakeWeb использовал нативный Wayland, GTK GL и DMA-BUF. В разделе 5 приведены более ранние замеры XWayland.

---

## 2. Замеры на ноутбуке Intel Core i5-5300U / HD Graphics 5500 (Arch Linux, GNOME 51.1, Wayland, WebKitGTK 2.54.4)

Снято 8 декабря 2026 на ноутбуке **Intel Core i5-5300U @ 2.30 GHz + Intel HD Graphics 5500** (дискретная NVIDIA GeForce 830M не задействована, рендеринг на iGPU в Wayland, `16 GiB DDR3`, Arch Linux `7.3.6-arch1-2`, GNOME `51.1`, Mesa `26.3.1`, GTK `4.24.2`, Libadwaita `1.10.0`, WebKitGTK `2.54.4`) для **TakeWeb `0.2.0-beta` (`HEAD 781f32c`)** и **LibreWolf `161.0.1-1`**. Google Chrome на этой машине не установлен.

### 2.1 Потребление памяти (`--offline --no-chrome`)

Тестируемые страницы: `about:blank`, локальные фикстуры `--offline` (`http://127.0.0.1/fixture/0..9.html`, по 60 DOM-блоков `.card` и `<canvas>` `320x180`) и 8 локальных доменов редиректа (`127.0.0.1..8`); внешние сайты не загружались.

| Сценарий | Браузер | PSS (MiB) | RSS (MiB) | Процессов | Примечание |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Холодный старт (`about:blank`, 5s) | TakeWeb | **261.5** | **405.5** | 8 | До загрузки веб-страниц |
| Холодный старт (`about:blank`, 5s) | LibreWolf | 510.0 | 1177.6 | 16 | `librewolf` + socket/utility + content-процессы |
| 1 вкладка (`Main Page`, 8s) | TakeWeb | **294.0** | **489.4** | 8 | `takeweb` + Network + 1 WebProc |
| 1 вкладка (`Main Page`, 8s) | LibreWolf | 529.4 | 1206.4 | 16 | 1 загруженная страница |
| 5 вкладок (`1 активная, 4 lazy`, 9s) | TakeWeb | **302.8** | **497.7** | 8 | 1 активный WebProc + 4 lazy-заглушки |
| 5 вкладок (`все загружены`, 11s) | LibreWolf | 643.5 | 1626.2 | 19 | Все 5 вкладок загружены при старте |
| 5 вкладок (`прокликивание, лимиты по умолчанию`, 21s) | TakeWeb | 548.0 | 1300.6 | 32 | Все 5 вкладок загружены (`5` WebProc) |
| 5 вкладок (`прокликивание, LRU Cap=4`, 21s) | TakeWeb | **451.1** | **1060.8** | 26 | `4` живых WebProc, 1 выгружена |
| 10 вкладок (`1 активная, 9 lazy`, 10s) | TakeWeb | **300.8** | **495.8** | 8 | 1 активный WebProc + 9 lazy-заглушек |
| 10 вкладок (`все загружены`, 14s) | LibreWolf | 709.0 | 1697.7 | 19 | Все 10 вкладок загружены при старте |
| 10 вкладок (`прокликивание, лимиты по умолчанию`, 26s) | TakeWeb | 712.3 | 1888.3 | 50 | Лимит `8` живых WebProc на 16 GiB RAM |
| 10 вкладок (`прокликивание, LRU Cap=4`, 26s) | TakeWeb | **471.2** | **1084.8** | 26 | `4` живых WebProc, 6 выгружены |
| 1 вкладка кросс-ориджин (8 доменов, 13s) | TakeWeb | **300.5** | **576.4** | 23 | `2` WebProc после `takeweb-reap-idle` (`257.9` MiB / `1` WebProc отдельно) |
| 10 вкладок активны (до сна, 15s цикл) | TakeWeb | 867.2 | 2317.6 | 62 | Пик перед гибернацией |
| 10 вкладок после гибернации (+22s) | TakeWeb | **267.9** | **467.1** | 8 | **`-69.1%` PSS**, **`-79.8%` RSS** |

LibreWolf сразу при старте загружает все переданные вкладки в общий пул процессов Gecko (`709.0` MiB PSS на 10 вкладок). TakeWeb открывает неактивные вкладки лениво (`300.8` MiB PSS) и на Intel с 16 GiB ОЗУ ставит автолимит в 8 живых вкладок: после обхода всех 10 вкладок расход по умолчанию почти совпадает с LibreWolf (`712.3` против `709.0` MiB PSS), тогда как `LRU Cap=4` удерживает 10 прокликанных вкладок в `471.2` MiB PSS, а гибернация возвращает процессное дерево к `267.9` MiB PSS.

### 2.2 Скорость запуска и движка (`--offline --no-chrome --speed`)

| Браузер / Режим | Boot ms | Total ms | JS ms | DOM/Rect | Font ms | Canvas ms | rAF 25 | PSS (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| LibreWolf (Cold, пустой XDG) | **3580.1** | 9255.6 | 100.0 | **33.3** | **266.7** | 200.0 | 516.7 | 667.4 |
| LibreWolf (Warm) | 3031.7 | 5477.8 | 50.0 | **50.0** | **250.0** | 66.7 | 600.0 | 606.2 |
| TakeWeb Balanced (Cold, пустой XDG) | 5406.3 | 7197.3 | 100.0 | 118.0 | 776.0 | 94.0 | 408.0 | 329.6 |
| TakeWeb Balanced (Warm) | **1217.1** | **2753.7** | 60.0 | 88.0 | 676.0 | **50.0** | 406.0 | **267.1** |
| TakeWeb Strict (Cold, пустой XDG) | 5636.5 | **7096.9** | 100.0 | 220.0 | 860.0 | 80.0 | 440.0 | 337.1 |
| TakeWeb Strict (Warm) | 1260.5 | 2847.2 | **40.0** | 280.0 | 740.0 | 60.0 | **400.0** | 307.5 |

У LibreWolf по умолчанию включён `privacy.resistFingerprinting`, округляющий `performance.now()` с шагом `16.67 мс` (`60 Гц`). На пустом `XDG_CACHE_HOME` LibreWolf стартует быстрее, так как WebKitGTK и Mesa в холодном профиле компилируют шейдеры Intel HD 5500, а нативный C++ `RFP` быстрее на замерах DOM и шрифтов (`33.3–50.0 мс` и `250.0–266.7 мс`) без накладных расходов JS-прослойки. На прогретом кэше TakeWeb запускается заметно быстрее (`1217.1 мс` против `3031.7 мс` до `/ping`, `2753.7 мс` против `5477.8 мс` итого) и потребляет вдвое меньше ОЗУ (`267.1` против `606.2` MiB PSS).

### 2.3 Разделение `adblock`, `takeweb-reap-idle` и тюнинг скролла

- **Разделённый кэш `adblock-rust` (`RuleTypes::NetworkOnly` + `CosmeticOnly` + ленивая загрузка в WebProcess):**
  - Ранее монолитный `engine-*.dat` (`8.0 MiB`) десериализовался в UI и при старте каждого `WebKitWebProcess`, добавляя `+10.2 MiB PSS / +9.8 MiB Private_Dirty` на процесс.
  - Разделение на `engine-*-cosmetic.dat` (`CosmeticOnly`, в UI в фоне) и `engine-*-network.dat` (`NetworkOnly`, лениво в `libtakeweb_web_extension.so` при первом HTTP/HTTPS-запросе) снизило PSS для 5 и 10 ленивых вкладок на `81-94 MiB`.
- **Плавность скролла (`90` кадров `requestAnimationFrame` на `1800` карточках с тенями/градиентами и `position: sticky; backdrop-filter: blur(12px)`):**
  - **Базовый прогон** (среднее по 3 запускам на Intel HD 5500): `57.7 FPS`, `p95 = 23.7 ms`, `p99 = 47.0 ms` (до `61 ms`), `3` кадра `>33.3 ms`.
  - **`WEBKIT_SKIA_GPU_PAINTING_THREADS=2`** (отклонено): `34.7 FPS`, `max = 685 ms`, `8` кадров `>33.3 ms` из-за конкуренции за EGL-контекст Mesa (оставлено `=1`).
  - **`WEBKIT_FORCE_VBLANK_TIMER=1` + фичи `WebKitSettings`** (3 прогона): `56.9 / 59.4 / 54.2 FPS`, `p95 = 25 / 22 / 25 ms`, `p99 = 51 / 36 / 140 ms`, `1-2` кадра `>33.3 ms` (отдельно `WEBKIT_FORCE_VBLANK_TIMER=1` давал в среднем `59.2 FPS`, `p95 = 21.7 ms`, `p99 = 35.7 ms`). Устаревшая переменная `WEBKIT_DISABLE_FRAME_RATE_LIMIT` удалена; на Intel/AMD включены `EventHandlerDrivenSmoothKeyboardScrolling`, `UseDamagingInformationForCompositing` и `ForceCompositingMode` (`UseGiantTiles` и `AcceleratedCompositingForFixedPosition` оставлены на дефолтах апстрима, чтобы исключить артефакты выгрузки тайлов) плюс опциональный `TAKEWEB_FORCE_VBLANK_TIMER=1`, тогда как проприетарные профили NVIDIA продолжают выставлять `WEBKIT_FORCE_DMABUF_RENDERER=1` и `WEBKIT_FORCE_COMPOSITING_MODE=1`.

### 2.4 Защита от DoS и пропускная способность Anti-FP (Intel Core i5-5300U)

- **Rust DoS-микробенчмарки на 100 КБ URL (`--release`):**
  - `UrlCleaner::clean_url` на URL 100 КБ (O(1) `HashSet` + лимит 16 КБ): `9.90 ms` -> **`1.94 µs`** (~5,100x быстрее)
  - `AdblockEngine::check_request` на трекинговом URL 100 КБ (`152 433` правил, усечение 16 КБ): `1.263 ms` -> **`55.41 µs`** (~22.8x быстрее)
  - `host_matches_domain_list` (50 доменов на URL 100 КБ): `480 µs` -> **`1.53 µs`** (~314x быстрее)
  - `classify_tracker` (`50 000` несовпадающих URL без аллокаций): `1001.41 ms` -> **`69.61 ms`** (~14.4x быстрее; URL 100 КБ = **`0.74 µs`**)
- **Живой аудит приватности WebKitGTK ([`benchmarks/privacy_stress_audit.py`](benchmarks/privacy_stress_audit.py)):**
  - Режимы `Balanced`, `Strict` и HTTP Worker / Strict CSP прошли все проверки (`vulnerable: false`).
  - `getBoundingClientRect` (`10 000` вызовов): `312 500 ops/sec` (`32 ms`) в `Balanced` и `166 667 ops/sec` (`60 ms`) в `Strict`.

---

## 3. Память на RTX 4060 (экспериментальный NVIDIA Wayland)

Поддержка проприетарного драйвера NVIDIA + WebKitGTK/DMA-BUF носит экспериментальный характер и даёт заметно более высокий базовый расход памяти на процесс по сравнению с Intel/AMD Mesa. По одному замеру на сценарий из `benchmarks/benchmark.py --offline` в release-сборке с исправлениями выгрузки вкладок и утечки в боковой панели. В сценариях с обходом TakeWeb по очереди открывает все страницы. Chrome сразу загружает все страницы. Автоматический лимит TakeWeb на этом драйвере равен четырём живым вкладкам.

| Сценарий | Браузер | PSS (MiB) | RSS (MiB) | Процессов |
| :--- | :--- | ---: | ---: | ---: |
| Холодный старт (about:blank, 5 с) | TakeWeb | 595.4 | 1027.2 | 8 |
| Холодный старт (about:blank, 5 с) | Google Chrome | 573.6 | 1784.9 | 17 |
| 1 локальная страница (8 с) | TakeWeb | 566.4 | 1009.3 | 8 |
| 1 локальная страница (8 с) | Google Chrome | 595.8 | 1928.8 | 18 |
| 5 вкладок, загружена 1 (9 с) | TakeWeb | 563.8 | 1007.1 | 8 |
| 5 вкладок, загружены все (11 с) | Google Chrome | 637.5 | 2432.7 | 22 |
| Обход 5 вкладок, автоматический лимит (21 с) | TakeWeb | 1031.8 | 2291.6 | 26 |
| Обход 5 вкладок, явный лимит 4 (21 с) | TakeWeb | 1029.3 | 2289.5 | 26 |
| 10 вкладок, загружена 1 (10 с) | TakeWeb | 565.4 | 1008.6 | 8 |
| 10 вкладок, загружены все (14 с) | Google Chrome | 686.0 | 2984.8 | 27 |
| Обход 10 вкладок, автоматический лимит (26 с) | TakeWeb | 886.0 | 2123.3 | 26 |
| Обход 10 вкладок, явный лимит 4 (26 с) | TakeWeb | 901.2 | 2138.6 | 26 |
| 1 вкладка после переходов между 8 локальными адресами (13 с) | TakeWeb | 585.6 | 1115.4 | 17 |
| 10 вкладок до гибернации (15 с) | TakeWeb | 1924.6 | 4835.6 | 62 |
| 10 вкладок после гибернации (ещё через 22 с) | TakeWeb | 566.6 | 1015.0 | 8 |

Тест гибернации поднимает лимит до десяти, выставляет таймеры приостановки и гибернации на 5 и 10 секунд и измеряет PSS до и после 22 секунд простоя. Расход снизился на 70.6%.

### Проверки исправлений

В отдельном тесте с обходом десяти локальных страниц PSS снимали раз в секунду в течение 28 секунд. Пик по медиане снизился с 1 884 до 1 069 MiB, а расход на 28-й секунде — с 1 158 до 851 MiB. Для старого автоматического лимита выполнено два прогона, для нового — три. Обе сборки учитывали только успешную выгрузку вкладок.

В тесте боковой панели одна локальная страница 300 раз меняла заголовок с интервалом 80 мс, а 39 вкладок оставались незагруженными. По медиане двух прогонов на сборку PSS интерфейса снизился с 657 до 280 MiB, PSS всего браузера — с 889 до 513 MiB. Обе сборки использовали автоматический лимит NVIDIA. Тест [освобождения строк GTK](src/ui/sidebar/mod.rs) проверяет эту утечку отдельно.

---

## 4. Скорость запуска и движка на RTX 4060 (экспериментальный NVIDIA Wayland)

Холодный запуск использует новый профиль, тёплый — уже созданный профиль. Boot измеряет время до ответа локальной страницы `/ping`. Total включает запуск и выполнение тестовой страницы.

Режим Strict округляет показания таймера страницы. Результат JS 0.0 мс означает, что начало и конец замера попали в один интервал таймера.

| Браузер / режим | Boot (мс) | Total (мс) | JS (мс) | DOM (мс) | Шрифты (мс) | Canvas (мс) | 25 кадров rAF (мс) | PSS (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Google Chrome (Cold) | 269.9 | 851.8 | 14.0 | 19.7 | 77.2 | 98.3 | 250.4 | 629.9 |
| Google Chrome (Warm) | 288.7 | 859.8 | 11.4 | 18.9 | 68.9 | 107.5 | 256.5 | 627.2 |
| TakeWeb Balanced (Cold) | 2114.3 | 2938.6 | 8.0 | 20.0 | 174.0 | 100.0 | 390.0 | 576.2 |
| TakeWeb Balanced (Warm) | 540.5 | 1214.7 | 6.0 | 16.0 | 172.0 | 20.0 | 362.0 | 469.6 |
| TakeWeb Strict (Cold) | 2134.2 | 3030.5 | 0.0 | 40.0 | 200.0 | 60.0 | 400.0 | 570.4 |
| TakeWeb Strict (Warm) | 564.6 | 1310.8 | 0.0 | 40.0 | 200.0 | 20.0 | 380.0 | 482.2 |

---

## 5. Стресс-сценарии и кросс-ориджин редиректы (ПК RTX 4060, ранний прогон XWayland)

Снято в раннем прогоне через `GDK_BACKEND=x11` (XWayland) до перехода NVIDIA на нативный Wayland по умолчанию; включает тяжёлые страницы с DOM/iframe, а также живые `en.wikipedia.org/wiki/Linux` и `www.reddit.com`. Ранние сборки достигали `~2.4 ГБ` на одной вкладке Facebook и `1062-1146.8 MiB PSS` (`11` процессов `WebKitWebProcess`) на 6 кросс-доменных редиректах из-за `ProcessSwapOnCrossSiteNavigation` в WebKitGTK 2.52+, удерживающего старые процессы в `WebProcessCache` при игнорировании `triggerMemoryPressureEvent(false)`. Временный `dlsym`-вызов внутреннего C++ `MemoryPressureHandler` был заменён на безопасный `takeweb-reap-idle` внутри `libtakeweb_web_extension.so` (`g_object_weak_ref` на `WebKitWebPage` + `_exit(0)` и `malloc_trim(0)` со стороны дочернего процесса).

| Стресс-сценарий | TakeWeb (`0.2.0-beta`) | Google Chrome |
| :--- | :--- | :--- |
| 8 кросс-ориджин редиректов (`127.0.0.1..8`, 1 вкладка) | **526.3M** PSS (`8` proc, `1` WebProc) | 615.0M PSS (`17` proc) |
| Тяжёлый SPA (4k DOM + шрифты + Canvas + 14 iframe) | **596.3M** PSS / **998.0M** RSS (`8` proc) | 697.9M PSS / 1967.0M RSS (`17` proc) |
| 15 кросс-ориджин iframe в 1 вкладке | **577.0M** PSS / **978.0M** RSS (`8` proc) | 597.6M PSS / 1757.2M RSS (`16` proc) |
| 8 iframe с разных IP + прокрутка `backdrop-filter` | **565.0M** PSS | 686.8M PSS |
| 100x шторм `title` / `replaceState` / ввода | `3248 ms`, `UI_CPU_ticks=244`, **562.7M** PSS | `3000 ms`, `198` ticks, 616.4M PSS |
| Живой `en.wikipedia.org/wiki/Linux` (9s) | **651.0M** PSS / **1059.2M** RSS (`8` proc) | 676.2M PSS / 1957.1M RSS (`17` proc) |
| Живой `www.reddit.com` (9s) | **534.5M** PSS / **939.9M** RSS (`8` proc) | 600.4M PSS / 1869.8M RSS (`17` proc) |

Примечание о `bwrap`: под Bubblewrap WebKitGTK может удерживать лёгкие (~30 MiB PSS) prewarm-процессы рядом с активной вкладкой; песочница `bwrap` сохранена без принудительного завершения вспомогательных процессов.

---

## 6. Воспроизведение замеров

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./benchmarks/run_benchmark.sh --offline --json /tmp/takeweb_bench.json
```

Флаг `--mem-only` запускает только тесты памяти, `--no-chrome` и `--no-librewolf` отключают сравнение с соответствующим браузером (`--chrome-bin` / `--librewolf-bin` задают путь вручную), а запуск без `--offline` использует реальные сайты `DEFAULT_URLS_10` из [`benchmarks/benchmark.py`](benchmarks/benchmark.py).
