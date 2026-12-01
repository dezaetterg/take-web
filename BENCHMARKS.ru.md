# Тесты производительности и потребления памяти TakeWeb (`0.1.2-beta`)

[English version](BENCHMARKS.md)

Здесь собраны замеры `TakeWeb 0.1.2-beta` в сравнении с Google Chrome под Linux. Браузер находится в бете, и основные автоматизированные прогоны сделаны на одном тестовом ПК, поэтому на другом железе, драйверах и сайтах расход ОЗУ и плавность могут заметно отличаться.

---

## 1. Как устроены тесты и методика замеров

### Учёт дерева процессов (`PSS` и `RSS`)
Скрипт [`benchmarks/benchmark.py`](benchmarks/benchmark.py) снимает память напрямую из ядра Linux (`/proc`) без сторонних утилит:
1. Функция `_collect_descendants` за один проход читает `/proc/<pid>/stat`, строит полное дерево дочерних PID (исключая зомби `'Z'`). Для TakeWeb туда входят UI-процесс GTK4 (`takeweb`), `WebKitNetworkProcess`, все `WebKitWebProcess`, песочница `bwrap` и `xdg-dbus-proxy`. Для Chrome — главный процесс, GPU, сеть, zygote и процессы рендереров.
2. Функция `measure_tree_memory` читает строки `Pss:` и `Rss:` из `/proc/<pid>/smaps_rollup` для каждого процесса в дереве и суммирует их в MiB.

**Зачем рядом с `RSS` используется `PSS`:** если просто складывать `RSS` у 8–30 процессов в песочнице, разделяемые библиотеки (`libwebkitgtk-6.0`, `libgtk-4`, `libjavascriptcoregtk`, `Mesa`, `glibc`) считаются по 8–30 раз. `PSS` (Proportional Set Size) делит общие страницы пропорционально числу использующих их процессов и честнее отражает реальную нагрузку на физическую ОЗУ.

### Изоляция профилей
Каждый сценарий запускается в свежем временном каталоге:
- Для TakeWeb задаются изолированные `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `GSETTINGS_BACKEND=memory` и отдельный `TAKEWEB_APP_ID`, чтобы открытая пользовательская сессия, кэш, SQLite и D-Bus не влияли на результат.
- Для Chrome передаётся отдельный `--user-data-dir` и флаги `--no-first-run --no-default-browser-check --disable-sync --password-store=basic`.

### Три уровня проверки
1. **CI и модульные тесты (`cargo test --workspace`):** 214 юнит-тестов (`183` в `takeweb` + `26` в `takeweb-privacy` + `5` в `takeweb-web-extension`) проверяют очистку URL, классификатор трекеров, строку шифров GnuTLS, параметры anti-FP скрипта, парсеры `/proc`, эвристики давления памяти, профили NVIDIA Wayland/X11, раздельные `network`/`cosmetic` движки `adblock-rust`, предикаты очистки процессов `takeweb-reap-idle`, SQLite и неблокирующую очередь `AsyncDb`, логику гибернации, защиту `PrivateSessionGuard` (lockout/zeroize), scoping заголовков plain `http://` и паритет `632` ключей `en.json` / `ru.json`. Дополнительно прогоняются `cargo fmt --check` и `cargo clippy --workspace --all-targets -- -D warnings`.
2. **Интеграционная проверка движка (`takeweb --test-suite`):** запускает реальный `WebKitWebView` в тестовом окружении и проверяет работу `backdrop-filter`, пользовательских шрифтов, WebGL, `localStorage`, `IndexedDB`, `audio` и `video`.
3. **Оффлайн-стенд (`benchmarks/benchmark.py --offline`) и стресс-тесты:**
   - Флаг `--offline` поднимает локальный HTTP-сервер на `127.0.0.1` (`60` DOM-карточек и отрисовка `<canvas>`), убирая влияние интернета, CDN и меняющегося содержимого сайтов.
   - Набор тестов скорости измеряет холодный и тёплый старт до ответа `/ping` -> `/pong`, затем прогоняет локальную страницу с числовыми циклами `Float64Array`, конструктором `Date`, layout/rect-проходами на `400` узлах, `500` переключениями шрифтов, `120` проходами Canvas 2D + `getImageData` + `toDataURL` и `25` кадрами прокрутки через `requestAnimationFrame`.
   - Отдельными стресс-тестами на сборке `0.1.2` проверялись цепочка из `8` кросс-ориджин редиректов (`127.0.0.1..8`), `15` кросс-доменных `<iframe>`, шторм `document.title`/`history.replaceState` на `4000` узлах, запуск `8` вкладок из CLI (обычный и приватный режим), DoS-нагрузка 100 КБ URL в Rust-ядре, живой anti-FP аудит (`benchmarks/privacy_stress_audit.py`) и 9-секундная загрузка живых `en.wikipedia.org/wiki/Linux` и `www.reddit.com`.

### Тестовые машины и стенд
Вручную браузер проверялся на пяти конфигурациях:
- Intel Core i7-3520M + Intel HD Graphics 4000 (Linux Mint Cinnamon, X11)
- Intel Core i5-5300U @ 2.30GHz (2 ядра / 4 потока) + Intel HD Graphics 5500, 16 ГБ DDR3 RAM (Arch Linux, ядро `7.3.6-arch1-1`, GNOME `51.1` на Wayland, Mesa `26.3.1`, GTK `4.24.2`, Libadwaita `1.10.0`, WebKitGTK `2.54.3`)
- AMD Radeon R7 360 (Debian 13 Trixie, GNOME на Wayland)
- NVIDIA RTX 3070 (Arch Linux, GNOME на Wayland)
- NVIDIA RTX 4060, AMD Ryzen 5 5600, 32 GiB DDR4 RAM (PikaOS / база Debian Sid, ядро 6.18.55 x86_64, GNOME на Wayland с мостом XWayland `GDK_BACKEND=x11`, `GSK_RENDERER=gl`, GTK 4.14.5, Libadwaita 1.5.0, WebKitGTK 2.52+)

Таблицы в разделах 2–4 сняты на десктопе **RTX 4060 / PikaOS** (`0.1.2-beta`); в разделе 5 приведены актуальные замеры на ноутбуке **Intel Core i5-5300U / Intel HD Graphics 5500 / 16 ГБ DDR3 / Arch Linux (GNOME Wayland)**.

---

## 2. Замеры памяти (`benchmarks/benchmark.py --offline`)

| Сценарий | Браузер | PSS (MiB) | RSS (MiB) | Процессов |
| :--- | :--- | ---: | ---: | ---: |
| Холодный старт (`about:blank`, 5s) | TakeWeb | **384.5** | **735.8** | 8 |
| Холодный старт (`about:blank`, 5s) | Google Chrome | 582.3 | 1836.6 | 17 |
| 1 вкладка (`Main Page`, 8s) | TakeWeb | **512.8** | **890.9** | 8 |
| 1 вкладка (`Main Page`, 8s) | Google Chrome | 594.5 | 1872.6 | 17 |
| 5 вкладок (`1 активная, 4 lazy`, 9s) | TakeWeb | **538.8** | **927.0** | 8 |
| 5 вкладок (`все загружены`, 11s) | Google Chrome | 633.3 | 2326.7 | 21 |
| 5 вкладок (`прокликивание, лимиты по умолчанию`, 21s) | TakeWeb | 1042.9 | 2373.8 | 32 |
| 5 вкладок (`прокликивание, LRU Cap=4`, 21s) | TakeWeb | 895.1 | 1988.2 | 26 |
| 10 вкладок (`1 активная, 9 lazy`, 10s) | TakeWeb | **544.7** | **934.6** | 8 |
| 10 вкладок (`все загружены`, 14s) | Google Chrome | 697.8 | 2943.0 | 26 |
| 10 вкладок (`прокликивание, лимиты по умолчанию`, 26s) | TakeWeb | 1052.2 | 2399.3 | 32 |
| 10 вкладок (`прокликивание, LRU Cap=4`, 26s) | TakeWeb | 812.0 | 1903.8 | 26 |
| Гибернация 10 вкладок (15s цикл + 22s ожидания) | TakeWeb | 1648.2 -> **796.5** (`-51.7%`) | 4290.4 -> **1694.1** | 62 -> 20 |

Если быстро обойти все 10 вкладок подряд, Chrome показывает меньший `PSS` (`697.8 MiB` против `812.0`–`1052.2 MiB`), так как у каждого процесса WebKitGTK в песочнице больший базовый вес рантайма. Преимущество TakeWeb по ОЗУ проявляется в ленивых фоновых вкладках, при одиночной вкладке и после срабатывания гибернации.

---

## 3. Скорость запуска и движка (`--offline` Speed Suite)

| Браузер / Режим | Boot ms | Total ms | JS ms | DOM/Rect | Font ms | Canvas ms | rAF 25 кадров | PSS |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Google Chrome (Cold) | **314.6** | **790.2** | 20.5 | **21.9** | **85.1** | 122.2 | **110.5** | 615.9M |
| Google Chrome (Warm) | **294.5** | **771.8** | 12.8 | 26.1 | **86.3** | 130.4 | **110.1** | 598.0M |
| TakeWeb Balanced (Cold) | 1727.7 | 2573.4 | **8.0** | 22.0 | 192.0 | **86.0** | 398.0 | **552.9M** |
| TakeWeb Balanced (Warm) | 583.6 | 1375.6 | **8.0** | **26.0** | 192.0 | **24.0** | 378.0 | **428.5M** |
| TakeWeb Strict (Cold) | 1750.6 | 2574.2 | 20.0 | 40.0 | 220.0 | 80.0 | 380.0 | 562.5M |
| TakeWeb Strict (Warm) | 628.5 | 1375.9 | 20.0 | 40.0 | 220.0 | 20.0 | 380.0 | 437.1M |

Честные слабые места по замерам скорости:
- **Старт приложения:** Chrome запускается заметно быстрее (`314.6 ms / 294.5 ms` против `1727.7 ms / 583.6 ms`) за счёт более тяжёлой холодной инициализации GTK4 + WebKitGTK + Bubblewrap. Отказ от стартового `exec()`-перезапуска в `0.1.2` ускорил тёплый старт TakeWeb (раньше было ~720–790 ms), но разрыв с Chrome на холодном старте остаётся.
- **Цена `Strict`-режима anti-FP:** проверка шрифтов и DOM-геометрии замедляет `DOM/Rect` (`40.0 ms` против `26.0 ms`) и `Font` (`220.0 ms` против `192.0 ms`), поэтому по умолчанию оставлен `Balanced`.

---

## 4. Стресс-сценарии и разбор найденного бага с памятью (`0.1.2-beta` ПК, RTX 4060)

Во время тестирования предыдущие сборки уходили до `~2.4 ГБ` на одной вкладке Facebook и до `1062–1146.8 MiB PSS` (`11` процессов `WebKitWebProcess`) в тесте с 6 кросс-доменными редиректами. Причина оказалась в обязательном `ProcessSwapOnCrossSiteNavigation` в WebKitGTK 2.52+: даже при выключенном `enable_page_cache` старые процессы оставались в `WebProcessCache`, а `triggerMemoryPressureEvent(false)` блокировался внутренним таймером WebKit при частых переходах.

В `0.1.2-beta` временно использовался вызов `WTF::MemoryPressureHandler::releaseMemory(Critical::No, Synchronous::No)` через `dlsym` в UI-процессе. Поскольку неэкспортируемый C++-вызов мог разрушать внутреннее состояние дерева рендера GTK/WebKit (`SEGV`, особенно на проприетарном драйвере NVIDIA), позже его заменили на безопасный протокол `takeweb-reap-idle` внутри `libtakeweb_web_extension.so` (`g_object_weak_ref` на `WebKitWebPage` + `_exit(0)` и `malloc_trim(0)` со стороны самого дочернего процесса). Замеры новой реализации приведены в разделе 5.

| Стресс-сценарий | TakeWeb (`0.1.2-beta`) | Google Chrome |
| :--- | :--- | :--- |
| 8 кросс-ориджин редиректов (`127.0.0.1..8`, 1 вкладка) | **526.3M** PSS (`8` proc, `1` WebProc) | 615.0M PSS (`17` proc) |
| Тяжёлый SPA (4k DOM + шрифты + Canvas + 14 iframe) | **596.3M** PSS / **998.0M** RSS (`8` proc) | 697.9M PSS / 1967.0M RSS (`17` proc) |
| 15 кросс-ориджин iframe в 1 вкладке | **577.0M** PSS / **978.0M** RSS (`8` proc) | 597.6M PSS / 1757.2M RSS (`16` proc) |
| 8 iframe с разных IP + прокрутка `backdrop-filter` | **565.0M** PSS | 686.8M PSS |
| 100x шторм `title` / `replaceState` / ввода | `3248 ms`, `UI_CPU_ticks=244`, **562.7M** PSS | `3000 ms`, `198` ticks, 616.4M PSS |
| Живой `en.wikipedia.org/wiki/Linux` (9s) | **651.0M** PSS / **1059.2M** RSS (`8` proc) | 676.2M PSS / 1957.1M RSS (`17` proc) |
| Живой `www.reddit.com` (9s) | **534.5M** PSS / **939.9M** RSS (`8` proc) | 600.4M PSS / 1869.8M RSS (`17` proc) |

Примечание про песочницу `bwrap`: под Bubblewrap WebKitGTK в некоторых сценариях оставляет до ~4 лёгких предзагруженных/служебных процессов (~30 MiB PSS каждый) рядом с активной вкладкой; изоляция `bwrap` сохранена целенаправленно ради безопасности, а принудительное убийство служебных хелперов не применяется.

---

## 5. Замеры на ноутбуке Intel Core i5-5300U / HD Graphics 5500 (Arch Linux, GNOME 51.1, Wayland, WebKitGTK 2.54.3)

Замеры сняты на ноутбуке **Intel Core i5-5300U + Intel HD Graphics 5500, 16 ГБ DDR3 RAM** (Arch Linux `7.3.6-arch1-1`, GNOME `51.1` на Wayland, Mesa `26.3.1`, GTK `4.24.2`, WebKitGTK `2.54.3`) командой `benchmarks/benchmark.py --offline --no-chrome`. Google Chrome на этой машине не установлен.

### 5.1 Потребление памяти (`PSS` и `RSS`)

| Сценарий | Браузер | PSS (MiB) | RSS (MiB) | Процессов | Примечание |
| :--- | :--- | ---: | ---: | ---: | :--- |
| Холодный старт (`about:blank`, 5s) | TakeWeb | **260.5** | **409.0** | 8 | До загрузки веб-страниц |
| 1 вкладка (`Main Page`, 8s) | TakeWeb | **288.5** | **487.6** | 8 | `takeweb` + Network + 1 WebProc |
| 5 вкладок (`1 активная, 4 lazy`, 9s) | TakeWeb | **294.4** | **496.0** | 8 | Снижение с `388.3` MiB за счёт ленивого split-adblock |
| 5 вкладок (`прокликивание, лимиты по умолчанию`, 21s) | TakeWeb | 541.0 | 1285.6 | 32 | Все 5 вкладок активны (`5` WebProc) |
| 5 вкладок (`прокликивание, LRU Cap=4`, 21s) | TakeWeb | **440.3** | **1047.9** | 26 | `4` живых WebProc, 1 выгружена |
| 10 вкладок (`1 активная, 9 lazy`, 10s) | TakeWeb | **359.2** | **558.1** | 8 | Прогон `--quick` (1 активный WebProc + 9 заглушек) |
| 10 вкладок (`прокликивание, лимиты по умолчанию`, 26s) | TakeWeb | 707.5 | 1894.2 | 53 | Лимит на 16 ГБ RAM — `8` живых WebProc |
| 10 вкладок (`прокликивание, LRU Cap=4`, 26s) | TakeWeb | **540.8** | **1179.5** | 26 | `4` живых WebProc, 6 выгружены |
| 10 вкладок активны (до сна, 15s) | TakeWeb | 723.7 | 1870.1 | 50 | Пик перед гибернацией |
| 10 вкладок после гибернации (+22s) | TakeWeb | **263.8** | **468.8** | 8 | **`-63.5%` PSS**, **`-74.9%` RSS** |
| 1 вкладка кросс-ориджин (8 доменов, холодный XDG `@13s`) | TakeWeb | 583.1 | 1523.4 | 44 | Холодная компиляция шейдеров Mesa сдвигает 8-й переход к `~12.5s` (`7` WebProc на `12.7s`, падает до `2` WebProc к `14s`) |
| 1 вкладка кросс-ориджин (8 доменов, тёплый кэш `@9s -> @13s`) | TakeWeb | 662.0 -> **265.9** | 1872.5 -> **526.2** | 56 -> **14** | `takeweb-reap-idle`: `9` -> **`2` WebProc** (`-59.8%` PSS / `-71.9%` RSS) |

### 5.2 Скорость запуска и движка (`--offline` Speed Suite)

| Браузер / Режим | Boot ms | Total ms | JS ms | DOM/Rect | Font ms | Canvas ms | rAF 25 | PSS (MiB) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| TakeWeb Balanced (Cold, пустой XDG) | 6029.4 | 7901.6 | 68.0 | 126.0 | 938.0 | 90.0 | 436.0 | 309.3 |
| TakeWeb Balanced (Warm) | **1301.8** | **3032.7** | **48.0** | **106.0** | 874.0 | 54.0 | **422.0** | **261.5** |
| TakeWeb Strict (Cold, пустой XDG) | 5845.9 | 8088.7 | 60.0 | 260.0 | **700.0** | 120.0 | 780.0 | 312.9 |
| TakeWeb Strict (Warm) | 1423.9 | **2951.2** | 100.0 | 300.0 | **740.0** | **40.0** | 480.0 | 272.5 |

Вынос загрузки и компиляции `adblock-rust` полностью за пределы главного потока GTK ускорил холодный старт на пустом `XDG_CACHE_HOME` с `~8.0 с` (`6.7–7.3 с` ранее) до **`5.8–6.0 с`**, а тёплый старт — до **`1.30–1.42 с`**. Оставшееся время холодного запуска в изолированных прогонах связано с компиляцией шейдеров Mesa `26.3.1` для Intel HD Graphics 5500 в пустой `mesa_shader_cache/`.

### 5.3 Эффект разделения `adblock`, очистки процессов и тюнинга скролла

- **Разделённый кэш `adblock-rust` (`RuleTypes::NetworkOnly` + `CosmeticOnly` + ленивая загрузка в WebProcess):**
  - Ранее монолитный файл `engine-*.dat` (`8.0 MiB`, `~179.9k` правил) десериализовался в UI-процессе и сразу при старте каждого `WebKitWebProcess`, добавляя **+10.2 MiB PSS / +9.8 MiB Private_Dirty на каждый `WebKitWebProcess`** (5 вкладок с циклами: `541.0 MiB` против `490.0 MiB` без фильтров).
  - Разделение на `engine-*-cosmetic.dat` (`CosmeticOnly`, только UI-процесс с фоновой загрузкой) и `engine-*-network.dat` (`NetworkOnly`, лениво подгружается в `libtakeweb_web_extension.so` только при первом `http/https`-запросе; `0` байт в prewarmed-помощниках и `take://`) снизило PSS в тестах на 5 и 10 ленивых вкладок на **81–94 MiB** (`388.3 -> 294.4 MiB` и `371.2 -> 290.2 MiB`).
- **Безопасная очистка простаивающих процессов (`takeweb-reap-idle`):**
  - Через `g_object_weak_ref` на `WebKitWebPage` и `UserMessage` расширение `libtakeweb_web_extension.so` само определяет, когда процесс в `WebProcessCache` больше не обслуживает ни одну открытую вкладку или остался со старого кросс-доменного перехода, и завершается изнутри (`_exit(0)`), не затрагивая UI-процесс и GTK4 (`9 -> 2` WebProc, `-59.8%` PSS / `-71.9%` RSS).
- **Плавность скролла (`90` непрерывных кадров `requestAnimationFrame` на `1800` DOM-карточках с тенями/градиентами и `position: sticky; backdrop-filter: blur(12px)`):**
  - **До оптимизации** (среднее по 3 прогонам на Intel HD 5500): `57.7 FPS`, `p95 = 23.7 ms`, `p99 = 47.0 ms` (до `61 ms`), `3` сильных просадки `>33.3 ms`.
  - **`WEBKIT_SKIA_GPU_PAINTING_THREADS=2`** (проверено и отклонено): просадка до **`34.7 FPS`**, `max = 685 ms`, `8` лагов `>33.3 ms` из-за конкуренции за EGL-контекст Mesa (оставлено `=1`).
  - **`WEBKIT_FORCE_VBLANK_TIMER=1` + `WebKitFeature` для композитинга и скролла** (итоговая сборка, 3 прогона): `56.9 / 59.4 / 54.2 FPS`, `p95 = 25 / 22 / 25 ms`, `p99 = 51 / 36 / 140 ms`, `1–2` лага `>33.3 ms` (изолированно `WEBKIT_FORCE_VBLANK_TIMER=1` давал в среднем **`59.2 FPS`**, `p95 = 21.7 ms`, `p99 = 35.7 ms`). Недействующие в WebKitGTK 2.54 переменные (`WEBKIT_FORCE_DMABUF_RENDERER`, `WEBKIT_FORCE_COMPOSITING_MODE`, `WEBKIT_DISABLE_FRAME_RATE_LIMIT`) удалены и заменены на `WEBKIT_FORCE_VBLANK_TIMER=1` и публичный API `WebKitSettings` (`AcceleratedCompositingForFixedPosition`, `EventHandlerDrivenSmoothKeyboardScrolling`, а также `ForceCompositingMode` при активном флаге).

### 5.4 Защита от DoS и пропускная способность Anti-FP (Intel Core i5-5300U)

- **Rust DoS-микробенчмарки на 100 КБ URL (`--release`):**
  - `UrlCleaner::clean_url` на URL длиной 100 КБ (O(1) `HashSet` + лимит 16 КБ): `9.90 ms` -> **`1.94 µs`** (~5 100× быстрее)
  - `AdblockEngine::check_request` на трекинговом URL 100 КБ (`152 433` правил, fail-closed усечение до 16 КБ): `1.263 ms` -> **`55.41 µs`** (~22.8× быстрее)
  - `host_matches_domain_list` (50 доменов на URL 100 КБ): `480 µs` -> **`1.53 µs`** (~314× быстрее)
  - `classify_tracker` (`50 000` несовпадающих URL без аллокаций): `1001.41 ms` -> **`69.61 ms`** (~14.4× быстрее; 100 КБ URL = **`0.74 µs`**)
- **Живой стресс-аудит приватности WebKitGTK (`benchmarks/privacy_stress_audit.py`):**
  - Все проверки в режимах `Balanced`, `Strict` и HTTP Worker / Strict CSP пройдены без уязвимостей (`vulnerable: false`, включая `getByteTimeDomainData`, согласованность `plugins`/`mimeTypes`/`pdfViewerEnabled`, кросс-контекстный `readPixels` и шум `2x2` WebP, `MediaDeviceInfo.toJSON`, same-tick DOM-инвалидацию Font Shield и синхронизацию `toString()` через навигации в `srcdoc`/iframe).
  - `getBoundingClientRect` (`10 000` вызовов): **312 500 ops/sec** (`32 ms`) в `Balanced` и **166 667 ops/sec** (`60 ms`) в `Strict` (благодаря кэшу computed-font с DOM/CSS-инвалидацией).

---

## 6. Воспроизведение замеров

```bash
git clone https://github.com/dezaetterg/take-web.git
cd take-web
./benchmarks/run_benchmark.sh --offline --json /tmp/takeweb_bench.json
```

Без флага `--offline` бенчмарк использует список реальных сайтов `DEFAULT_URLS_10` из [`benchmarks/benchmark.py`](benchmarks/benchmark.py); флаг `--no-chrome` отключает сравнение с Chrome.
