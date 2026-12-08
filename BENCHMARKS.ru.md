# Тесты производительности и потребления памяти TakeWeb (`0.1.2-beta`)

[English version](BENCHMARKS.md)

Документ содержит замеры `TakeWeb 0.1.2-beta` в сравнении с Google Chrome под Linux. Показатели получены на двух указанных тестовых машинах, поэтому на другом оборудовании, драйверах и сайтах расход ОЗУ и скорость могут отличаться.

---

## 1. Методика замеров

### Учёт дерева процессов (`PSS` и `RSS`)
Скрипт [`benchmarks/benchmark.py`](benchmarks/benchmark.py) снимает данные напрямую из Linux `/proc` без сторонних утилит:
1. `_collect_descendants` за один проход читает `/proc/<pid>/stat` и строит дерево дочерних PID (исключая зомби `'Z'`). Для TakeWeb учитываются `takeweb`, `WebKitNetworkProcess`, все `WebKitWebProcess`, `bwrap` и `xdg-dbus-proxy`. Для Chrome - главный процесс, GPU, сеть, zygote и рендереры.
2. `measure_tree_memory` суммирует `Pss:` и `Rss:` из `/proc/<pid>/smaps_rollup` по всем PID дерева в MiB.

**Зачем рядом с `RSS` используется `PSS`:** сложение `RSS` по 8-30 процессам в песочнице многократно учитывает общие библиотеки (`libwebkitgtk-6.0`, `libgtk-4`, `libjavascriptcoregtk`, `Mesa`, `glibc`). `PSS` делит общие страницы пропорционально числу отображающих их процессов.

### Изоляция профилей
- TakeWeb запускается во временных каталогах `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, с `GSETTINGS_BACKEND=memory` и уникальным `TAKEWEB_APP_ID`.
- Chrome запускается с отдельным `--user-data-dir` и `--no-first-run --no-default-browser-check --disable-sync --password-store=basic`.

### Наборы проверок
1. **Модульные тесты (`cargo test --workspace`):** 232 тест (`201` в `takeweb`, `26` в `takeweb-privacy`, `5` в `takeweb-web-extension`) проверяют очистку URL, классификатор трекеров, строку GnuTLS, параметры anti-FP, парсеры `/proc`, эвристики давления памяти, конфиг NVIDIA Wayland/X11, разделённый движок `adblock-rust`, `takeweb-reap-idle`, SQLite / `AsyncDb`, гибернацию, `PrivateSessionGuard`, заголовки plain `http://` и паритет `644` ключей `en.json`/`ru.json`.
2. **Интеграционные проверки движка (`takeweb --test-suite`) и аудит приватности ([`benchmarks/privacy_stress_audit.py`](benchmarks/privacy_stress_audit.py)):** проверяют `backdrop-filter`, веб-шрифты, WebGL, хранилища, медиа и anti-FP векторы в реальном `WebKitGTK 6`.
3. **Стенд замеров ([`benchmarks/benchmark.py`](benchmarks/benchmark.py)):** `--offline` поднимает локальные страницы на `127.0.0.1` (`60` DOM-карточек и `<canvas>`); `--speed` измеряет старт `/ping` и проходы JS/DOM/Font/Canvas/rAF; `--mem-only`, `--sleep-test` и `--cross-origin-test` изолируют замеры памяти.

### Тестовые машины
- **Десктоп (разделы 2–3, замер 8 декабря 2026):** NVIDIA RTX 4060, Ryzen 5 5600, 32 GiB DDR4, PikaOS 4, Linux `6.18.55-pikaos`, GNOME 51.0 Wayland, драйвер NVIDIA `580.196.07`, GTK `4.24.0`, Libadwaita `1.10.0`, WebKitGTK `2.52.5`, Chrome `158.0.8127.88`. TakeWeb использовал нативный Wayland, GTK GL и DMA-BUF. В разделе 4 приведены более ранние замеры XWayland.
- **Ноутбук (раздел 5):** Intel Core i5-5300U @ 2.30 GHz (2 ядра / 4 потока), Intel HD Graphics 5500 (рендеринг на iGPU в GNOME 51.1 Wayland; в системе также установлена дискретная NVIDIA GeForce 830M), 16 GiB DDR3 RAM (Arch Linux, ядро `7.3.6-arch1-1`, Mesa `26.3.1`, GTK `4.24.2`, Libadwaita `1.10.0`, WebKitGTK `2.54.3`).

---

## 2. Память на RTX 4060

По одному замеру на сценарий из `benchmarks/benchmark.py --offline` в release-сборке с исправлениями выгрузки вкладок и утечки в боковой панели. В сценариях с обходом TakeWeb по очереди открывает все страницы. Chrome сразу загружает все страницы. Автоматический лимит TakeWeb на этом драйвере равен четырём живым вкладкам.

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

## 3. Скорость запуска и движка на RTX 4060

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

## 4. Стресс-сценарии и кросс-ориджин редиректы (ПК RTX 4060, ранний прогон XWayland)

Снято в раннем прогоне через `GDK_BACKEND=x11` (XWayland) до перехода NVIDIA на нативный Wayland по умолчанию; включает тяжёлые страницы с DOM/iframe, а также живые `en.wikipedia.org/wiki/Linux` и `www.reddit.com`. Ранние сборки достигали `~2.4 ГБ` на одной вкладке Facebook и `1062-1146.8 MiB PSS` (`11` процессов `WebKitWebProcess`) на 6 кросс-доменных редиректах из-за `ProcessSwapOnCrossSiteNavigation` в WebKitGTK 2.52+, удерживающего старые процессы в `WebProcessCache` при игнорировании `triggerMemoryPressureEvent(false)`. Временный `dlsym`-вызов внутреннего C++ `MemoryPressureHandler` был заменён на безопасный `takeweb-reap-idle` внутри `libtakeweb_web_extension.so` (`g_object_weak_ref` на `WebKitWebPage` + `_exit(0)` и `malloc_trim(0)` со стороны дочернего процесса).

| Стресс-сценарий | TakeWeb (`0.1.2-beta`) | Google Chrome |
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

## 5. Замеры на ноутбуке Intel Core i5-5300U / HD Graphics 5500 (Arch Linux, GNOME 51.1, Wayland, WebKitGTK 2.54.3)

Снято на ноутбуке **Intel Core i5-5300U @ 2.30 GHz + Intel HD Graphics 5500** (в системе также есть дискретная NVIDIA GeForce 830M, рендеринг на iGPU в Wayland, `16 GiB DDR3`, Arch Linux `7.3.6-arch1-1`, GNOME `51.1`, Mesa `26.3.1`, GTK `4.24.2`, WebKitGTK `2.54.3`). Google Chrome на этой машине не установлен.

### 5.1 Потребление памяти (`HEAD 9c29f43`, `--mem-only --offline --no-chrome` и `--sleep-test`)

Тестируемые страницы: `about:blank`, локальные фикстуры `--offline` (`http://127.0.0.1/fixture/0..9.html`, по 60 DOM-блоков `.card` и `<canvas>` `320x180`) и 8 локальных доменов редиректа (`127.0.0.1..8`); внешние сайты не загружались.

| Сценарий | Браузер | PSS (MiB) | RSS (MiB) | Процессов | Примечание |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Холодный старт (`about:blank`, 5s) | TakeWeb | **192.7** | **340.3** | 8 | До загрузки веб-страниц |
| 1 вкладка (`Main Page`, 8s) | TakeWeb | **292.0** | **490.6** | 8 | `takeweb` + Network + 1 WebProc |
| 5 вкладок (`1 активная, 4 lazy`, 9s) | TakeWeb | **292.7** | **490.9** | 8 | 1 активный WebProc + 4 lazy-заглушки |
| 5 вкладок (`прокликивание, лимиты по умолчанию`, 21s) | TakeWeb | 554.8 | 1308.6 | 32 | Все 5 вкладок загружены (`5` WebProc) |
| 5 вкладок (`прокликивание, LRU Cap=4`, 21s) | TakeWeb | **449.1** | **1064.4** | 26 | `4` живых WebProc, 1 выгружена |
| 10 вкладок (`1 активная, 9 lazy`, 10s) | TakeWeb | **297.4** | **496.1** | 8 | 1 активный WebProc + 9 lazy-заглушек |
| 10 вкладок (`прокликивание, лимиты по умолчанию`, 26s) | TakeWeb | 711.9 | 1888.1 | 50 | Лимит `8` живых WebProc на 16 GiB RAM |
| 10 вкладок (`прокликивание, LRU Cap=4`, 26s) | TakeWeb | **480.3** | **1098.4** | 26 | `4` живых WebProc, 6 выгружены |
| 1 вкладка кросс-ориджин (8 доменов, 13s) | TakeWeb | **346.4** | **742.6** | 20 | `3` WebProc после `takeweb-reap-idle` |
| 10 вкладок активны (до сна, 15s цикл) | TakeWeb | 866.3 | 2318.7 | 62 | Пик перед гибернацией |
| 10 вкладок после гибернации (+22s) | TakeWeb | **268.5** | **471.4** | 8 | **`-69.0%` PSS**, **`-79.7%` RSS** |

### 5.2 Скорость запуска и движка (`--offline` Speed Suite)

| Браузер / Режим | Boot ms | Total ms | JS ms | DOM/Rect | Font ms | Canvas ms | rAF 25 | PSS (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TakeWeb Balanced (Cold, пустой XDG) | 6029.4 | 7901.6 | 68.0 | 126.0 | 938.0 | 90.0 | 436.0 | 309.3 |
| TakeWeb Balanced (Warm) | **1301.8** | **3032.7** | **48.0** | **106.0** | 874.0 | 54.0 | **422.0** | **261.5** |
| TakeWeb Strict (Cold, пустой XDG) | 5845.9 | 8088.7 | 60.0 | 260.0 | **700.0** | 120.0 | 780.0 | 312.9 |
| TakeWeb Strict (Warm) | 1423.9 | **2951.2** | 100.0 | 300.0 | **740.0** | **40.0** | 480.0 | 272.5 |

Вынос загрузки `adblock-rust` за пределы главного потока GTK снизил холодный старт на пустом `XDG_CACHE_HOME` с `~8.0 с` (`6.7-7.3 с` ранее) до `5.8-6.0 с`, а тёплый старт - до `1.30-1.42 с`. Оставшееся время холодного старта в пустом временном профиле уходит на компиляцию шейдеров Mesa `26.3.1` для Intel HD 5500 в `mesa_shader_cache/`.

### 5.3 Разделение `adblock`, `takeweb-reap-idle` и тюнинг скролла

- **Разделённый кэш `adblock-rust` (`RuleTypes::NetworkOnly` + `CosmeticOnly` + ленивая загрузка в WebProcess):**
  - Ранее монолитный `engine-*.dat` (`8.0 MiB`) десериализовался в UI и при старте каждого `WebKitWebProcess`, добавляя `+10.2 MiB PSS / +9.8 MiB Private_Dirty` на процесс.
  - Разделение на `engine-*-cosmetic.dat` (`CosmeticOnly`, в UI в фоне) и `engine-*-network.dat` (`NetworkOnly`, лениво в `libtakeweb_web_extension.so` при первом HTTP/HTTPS-запросе) снизило PSS для 5 и 10 ленивых вкладок на `81-94 MiB`.
- **Плавность скролла (`90` кадров `requestAnimationFrame` на `1800` карточках с тенями/градиентами и `position: sticky; backdrop-filter: blur(12px)`):**
  - **Базовый прогон** (среднее по 3 запускам на Intel HD 5500): `57.7 FPS`, `p95 = 23.7 ms`, `p99 = 47.0 ms` (до `61 ms`), `3` кадра `>33.3 ms`.
  - **`WEBKIT_SKIA_GPU_PAINTING_THREADS=2`** (отклонено): `34.7 FPS`, `max = 685 ms`, `8` кадров `>33.3 ms` из-за конкуренции за EGL-контекст Mesa (оставлено `=1`).
  - **`WEBKIT_FORCE_VBLANK_TIMER=1` + фичи `WebKitSettings`** (3 прогона): `56.9 / 59.4 / 54.2 FPS`, `p95 = 25 / 22 / 25 ms`, `p99 = 51 / 36 / 140 ms`, `1-2` кадра `>33.3 ms` (отдельно `WEBKIT_FORCE_VBLANK_TIMER=1` давал в среднем `59.2 FPS`, `p95 = 21.7 ms`, `p99 = 35.7 ms`). Устаревшая переменная `WEBKIT_DISABLE_FRAME_RATE_LIMIT` удалена; на Intel/AMD используются публичные фичи `WebKitSettings` (`AcceleratedCompositingForFixedPosition`, `EventHandlerDrivenSmoothKeyboardScrolling`, `UseDamagingInformationForCompositing`, `UseGiantTiles`, `ForceCompositingMode`) и опциональный `TAKEWEB_FORCE_VBLANK_TIMER=1`, тогда как проприетарные профили NVIDIA продолжают выставлять `WEBKIT_FORCE_DMABUF_RENDERER=1` и `WEBKIT_FORCE_COMPOSITING_MODE=1`.

### 5.4 Защита от DoS и пропускная способность Anti-FP (Intel Core i5-5300U)

- **Rust DoS-микробенчмарки на 100 КБ URL (`--release`):**
  - `UrlCleaner::clean_url` на URL 100 КБ (O(1) `HashSet` + лимит 16 КБ): `9.90 ms` -> **`1.94 µs`** (~5,100x быстрее)
  - `AdblockEngine::check_request` на трекинговом URL 100 КБ (`152 433` правил, усечение 16 КБ): `1.263 ms` -> **`55.41 µs`** (~22.8x быстрее)
  - `host_matches_domain_list` (50 доменов на URL 100 КБ): `480 µs` -> **`1.53 µs`** (~314x быстрее)
  - `classify_tracker` (`50 000` несовпадающих URL без аллокаций): `1001.41 ms` -> **`69.61 ms`** (~14.4x быстрее; URL 100 КБ = **`0.74 µs`**)
- **Живой аудит приватности WebKitGTK ([`benchmarks/privacy_stress_audit.py`](benchmarks/privacy_stress_audit.py)):**
  - Режимы `Balanced`, `Strict` и HTTP Worker / Strict CSP прошли все проверки (`vulnerable: false`).
  - `getBoundingClientRect` (`10 000` вызовов): `312 500 ops/sec` (`32 ms`) в `Balanced` и `166 667 ops/sec` (`60 ms`) в `Strict`.

---

## 6. Воспроизведение замеров

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./benchmarks/run_benchmark.sh --offline --json /tmp/takeweb_bench.json
```

Флаг `--mem-only` запускает только тесты памяти, `--no-chrome` отключает сравнение с Chrome, а запуск без `--offline` использует реальные сайты `DEFAULT_URLS_10` из [`benchmarks/benchmark.py`](benchmarks/benchmark.py).
