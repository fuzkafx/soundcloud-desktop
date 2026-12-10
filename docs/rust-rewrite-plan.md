# План переписывания SoundCloud Desktop на Rust

Состояние на 2026-12-07, исходная версия 1.0.11 (Electron 45, ~2200 строк).

## 1. Что есть сейчас

| Файл | Строк | Что делает |
|---|---|---|
| `src/main.js` | 734 | Главный процесс: окна, трей, мини-плеер, своё меню, горячие клавиши, автозапуск, Win32-хаки через `koffi`, офлайн, громкость, цвет по обложке, журнал |
| `src/player.js` | 70 | JS-строки, которые выполняются на soundcloud.com: чтение состояния из DOM, клики по кнопкам, громкость, перемотка |
| `src/discord.js` | 108 | Discord Rich Presence (`@xhayper/discord-rpc`) |
| `src/settings.js` | 64 | `settings.json` в `%APPDATA%\SoundCloud Desktop`, значения по умолчанию, горячие клавиши |
| `src/i18n.js` | 160 | Строки ru/en |
| `src/widget.html`, `settings.html`, `menu.html` | 747 | Интерфейс мини-плеера, настроек и своего контекстного меню |
| `src/*-preload.js` | 23 | Мосты `window.sc`, `window.cfg`, `window.menu` |
| `tools/*` | 257 | Иконки, арт установщика, скриншоты для README, GIF |
| `.github/workflows/build.yml` | 47 | Сборка NSIS-установщика по тегу `v*` |

Суть приложения: сайт soundcloud.com в отдельном окне плюс нативная обвязка. Поэтому веб-движок нужен в любом случае, а переписывается обвязка.

## 2. Выбор стека

**Рекомендация: Tauri 2 (Rust + WebView2) и сохранение HTML-интерфейсов мини-плеера, настроек и меню.**

| Вариант | Плюсы | Минусы |
|---|---|---|
| **Tauri 2** (рекомендуется) | Трей, single-instance, глобальные клавиши, автозапуск и NSIS-установщик уже есть (плагины и бандлер). `widget.html`, `settings.html`, `menu.html` переносятся почти без изменений. Установщик ~5–10 МБ вместо ~90 МБ, заметно меньше памяти | WebView2 вместо встроенного Chromium: другое поведение входа через Google, фоновой работы, профиля |
| `wry` + `tao` без Tauri | Полный контроль, меньше зависимостей | Трей, клавиши, автозапуск, IPC, установщик придётся собирать самому: +1–2 недели |
| Нативный UI (Slint / egui / iced) для мини-плеера и настроек + `wry` для сайта | Мини-плеер без веб-движка, самый лёгкий | Переписать ~750 строк вёрстки и анимаций с нуля; прозрачность, масштаб, темы делать заново. Выигрыш небольшой: WebView2 всё равно запущен ради сайта |

Нативный мини-плеер можно сделать позже отдельным этапом, если понадобится.

## 3. Целевая структура репозитория

```
soundcloud-desktop/
├─ Cargo.toml                    # workspace
├─ crates/
│  ├─ core/                      # чистая логика без Tauri, покрыта тестами
│  │  ├─ settings.rs             # структура настроек, serde, значения по умолчанию, совместимость с текущим settings.json
│  │  ├─ i18n.rs                 # загрузка ui/i18n/*.json, выбор языка
│  │  ├─ url_policy.rs           # isInternal: какие хосты открываются внутри
│  │  ├─ geometry.rs             # прилипание к краям, «вернуть на экран», размещение меню
│  │  ├─ hotkeys.rs              # разбор и нормализация сочетаний
│  │  └─ player_state.rs         # PlayerState, сравнение, команды
│  └─ discord-ipc/               # маленький клиент Discord IPC (named pipe)
├─ app/                          # Tauri-приложение (бывший src/main.js)
│  ├─ src/
│  │  ├─ main.rs, app.rs         # запуск, AUMID, single instance, пути, журнал
│  │  ├─ windows/main_window.rs  # окно SoundCloud: навигация, всплывающие окна входа, клавиши, состояние окна
│  │  ├─ windows/widget.rs       # мини-плеер
│  │  ├─ windows/settings.rs
│  │  ├─ windows/menu.rs         # своё HTML-меню
│  │  ├─ player.rs               # мост к странице: приём состояния, отправка команд, раздача подписчикам
│  │  ├─ tray.rs, hotkeys.rs, autostart.rs, discord.rs, art_color.rs, offline.rs
│  │  ├─ win32/                  # всё, что сейчас на koffi
│  │  │  ├─ toolwindow.rs        # WS_EX_TOOLWINDOW / NOACTIVATE, topmost
│  │  │  ├─ watchdog.rs          # защита мини-плеера от Win+D
│  │  │  ├─ thumbar.rs           # кнопки на превью в панели задач
│  │  │  └─ msghook.rs           # подкласс окна: WM_COMMAND, WM_DISPLAYCHANGE, WM_POWERBROADCAST, WM_QUERYENDSESSION
│  │  └─ migrate.rs              # перенос с Electron-версии
│  ├─ capabilities/              # local.json (свои окна), soundcloud-remote.json (страница сайта)
│  ├─ windows/hooks.nsh          # NSIS-хуки: удаление старой версии
│  └─ tauri.conf.json
├─ ui/                           # widget.html, settings.html, menu.html, bridge.js, i18n/{en,ru}.json
└─ inject/player.js              # скрипт, встраиваемый в soundcloud.com (бывший src/player.js)
```

## 4. Соответствие модулей

| Сейчас (Electron) | В Rust |
|---|---|
| `BrowserWindow` + `persist:soundcloud` | `WebviewWindowBuilder` с `data_directory` в `%APPDATA%\SoundCloud Desktop\WebView2` |
| `app.userAgentFallback` / `setUserAgent` | `.user_agent(...)` (строка Chrome/Edge, проверить на этапе 0) |
| `autoplayPolicy`, `backgroundThrottling: false` | `.additional_browser_args(...)` с флагами автовоспроизведения и фоновой работы (в Tauri `background_throttling` на Windows не поддерживается) плюс флаги экономии памяти, см. 5.5. Флаги по умолчанию из wry (`msWebOOUI,msPdfOOUI,msSmartScreenProtection`) добавлены вручную в тот же `--disable-features`: Chromium учитывает только последний такой флаг |
| `executeJavaScript` с результатом (опрос раз в секунду) | Push-модель: `initialization_script` с `inject/player.js` сам следит за DOM и шлёт изменения в Rust. Команды идут через `webview.eval("window.__scd.cmd(...)")` |
| `setWindowOpenHandler`, `will-navigate` | `on_navigation` и `on_new_window` (всплывающие окна входа должны сохранять `window.opener`) |
| `before-input-event` (Ctrl+, / Ctrl+Q / Alt+← →) | Ctrl+, и Ctrl+Q ловит встроенный скрипт и шлёт команду. F5, Ctrl+R, Alt+← → WebView2 обрабатывает сам |
| `did-fail-load` (офлайн) | `with_webview` → `ICoreWebView2::NavigationCompleted` (`webview2-com`), проверка сети раз в 5 с |
| `page-title-updated` | Заголовок присылает встроенный скрипт |
| `Tray` | `tauri::tray::TrayIconBuilder`, правый клик открывает HTML-меню |
| своё меню `menu.html` | Без изменений, окно создаётся заранее и прячется |
| `globalShortcut` | `tauri-plugin-global-shortcut` + нормализация формата из `settings.json` (`Ctrl+Alt+Right` и т.п.) |
| `setLoginItemSettings` | `tauri-plugin-autostart` с аргументом `--hidden` |
| `requestSingleInstanceLock` / `second-instance` | `tauri-plugin-single-instance` |
| `shell.openExternal` | `tauri-plugin-opener` |
| `nativeTheme` | `Window::theme()` и `WindowEvent::ThemeChanged` |
| `screen` (workArea, курсор, события мониторов) | `Monitor::work_area()`, `cursor_position()`, `WM_DISPLAYCHANGE` в `msghook.rs` |
| `powerMonitor.on('resume')` | `WM_POWERBROADCAST` / `PBT_APMRESUMEAUTOMATIC` |
| `query-session-end` / `session-end` | `WM_QUERYENDSESSION` / `WM_ENDSESSION` |
| `setThumbarButtons` | `ITaskbarList3::ThumbBarAddButtons` / `ThumbBarUpdateButtons` (крейт `windows`), нажатия через `WM_COMMAND` + `THBN_CLICKED` |
| `koffi` + user32/dwmapi | крейт `windows` напрямую: `SetWindowLongPtrW`, `SetWindowPos`, `ShowWindow`, `IsIconic`, `DwmGetWindowAttribute(DWMWA_CLOAKED)`, `GetForegroundWindow`, `GetClassNameW`, `GetAsyncKeyState`, `SetForegroundWindow` |
| `net.fetch` + `nativeImage.resize(1×1)` | `reqwest` + `image` (средний цвет), кэш последнего URL |
| `@xhayper/discord-rpc` | свой клиент `crates/discord-ipc`: `\\.\pipe\discord-ipc-N`, рукопожатие, `SET_ACTIVITY`. Нужны поля `type: 2`, `status_display_type`, `details_url`, `large_image_url`, кнопки — свой клиент проще, чем ждать их в чужом крейте |
| `settings.js` | `serde` + `#[serde(default)]`, тот же файл и формат, отложенная запись 200 мс |
| `i18n.js` | `ui/i18n/en.json`, `ru.json`, общие для Rust и HTML |
| `debug.log` (≤64 КБ) | `tracing` + свой writer с тем же ограничением размера |
| `*-preload.js` | `ui/bridge.js`: те же `window.sc`, `window.cfg`, `window.menu` поверх `invoke` / `listen`, чтобы HTML почти не менять |

## 5. Ключевые решения

### 5.1. Мост к странице SoundCloud
Сейчас главный процесс раз в секунду выполняет `READ_STATE` и разбирает ответ, а громкость выставляется циклом из десятков `executeJavaScript`. В новой версии:

- `inject/player.js` встраивается через `initialization_script` только на `soundcloud.com` (проверка `location.hostname`).
- Скрипт держит состояние сам: `MutationObserver` на нижней панели + таймер 1 с для позиции, отправляет в Rust только изменения.
- Логика громкости (шаги по 10%, выравнивание, «включить звук перед изменением»), перемотки и проверки окна входа после лайка переезжает в скрипт: там DOM читается синхронно, без гонок и номеров запросов. Rust шлёт одну команду `volume(70)`.
- Rust принимает `PlayerState` в одной команде `player_event` и раздаёт её: мини-плееру (событие), трею (подсказка), кнопкам на панели задач, Discord.
- Права: отдельная capability `soundcloud-remote.json` с `remote.urls: ["https://soundcloud.com/*", "https://*.soundcloud.com/*"]`, разрешена только команда `player_event`. Страницы Google, Apple и Facebook никаких прав не получают.

### 5.2. Мини-плеер
- Окно: `decorations(false)`, `transparent(true)`, `skip_taskbar(true)`, `focusable(false)`, `always_on_top` по настройке. После создания `win32::toolwindow` ставит `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` и убирает `WS_EX_APPWINDOW`.
- Перетаскивание: `data-tauri-drag-region`. Правый клик тогда остаётся обычным `contextmenu` в HTML, и подмена системного меню (`system-context-menu`) не нужна.
- Сторож от Win+D (таймер 300 мс, проверка рабочего стола на переднем плане, временный topmost, возврат свёрнутого окна без фокуса) переносится один в один в `win32/watchdog.rs`.
- Прилипание, «вернуть на экран», позиция по умолчанию — чистые функции в `core::geometry` с тестами.

### 5.3. Настройки и данные
- Явно задать каталог данных `%APPDATA%\SoundCloud Desktop` (по умолчанию Tauri взял бы `%APPDATA%\com.github.soundcloud-desktop`).
- `settings.json` читается тем же форматом. Неизвестные ключи сохраняются (`#[serde(flatten)] extra`), чтобы откат на старую версию ничего не терял.
- `window-state.json` — тот же формат.
- AppUserModelID остаётся `com.github.soundcloud-desktop` (`SetCurrentProcessExplicitAppUserModelID` при старте), имя exe `SoundCloud.exe`, чтобы закреплённые ярлыки продолжили работать.

### 5.4. Discord
`crates/discord-ipc`: подключение к первому доступному `discord-ipc-0..9`, кадры `[opcode u32][len u32][json]`, переподключение раз в 20 с, отправка активности только при смене трека, паузе или сдвиге позиции больше 3 с, обрезка полей до 2–128 символов (как `fit()` сейчас). Работает в отдельной задаче `tokio`, общение через канал.

### 5.5. Память
Почти вся память — страница soundcloud.com в WebView2. Сам Rust-процесс занимает ~6 МБ.

Замеры прототипа (личная память всех процессов, режим «в трее», без входа, без воспроизведения):

| Вариант | Память | Процессов |
|---|---|---|
| Без настроек | ~450 МБ | 11 |
| + MemoryUsageTargetLevel=Low для скрытого окна, блокировка аналитики | ~440 МБ (в пределах шума) | 11 |
| + `--disable-gpu --disable-gpu-compositing` | ~360 МБ | 11 |
| + `--js-flags=--lite-mode` | ~335 МБ | 11 |
| + `--renderer-process-limit=1 --disable-site-isolation-trials`, без запасного процесса страницы | **~280 МБ** | 8 |

**Решение (2026-12-07): по умолчанию последний вариант (F).**

**Отменено (2026-12-10): вариант F ломал вход в аккаунт.** С `--renderer-process-limit=1` окно входа Google / Facebook / Apple оставалось пустым и подвешивало страницу (взаимная блокировка в window.open), а `--js-flags=--lite-mode` (без WebAssembly) и `--disable-gpu` мешали проверкам «вы не робот». Сейчас флаги экономии памяти не используются; из оптимизаций остались только MemoryUsageTargetLevel=Low для скрытого окна. Цена варианта F, для справки:
- без процесса видеокарты страница рисуется на процессоре: при открытом окне прокрутка и анимации нагружают CPU сильнее;
- V8 без оптимизирующего JIT: тяжёлые страницы сайта могут работать медленнее;
- все страницы, включая окна входа Google / Apple / Facebook и мини-плеер, в одном процессе без изоляции сайтов: падение одной страницы роняет остальные, слабее защита между сайтами.

Сильнее снизить память, пока сайт открыт, нельзя: страница сама по себе занимает 150–200 МБ. Снижение в разы возможно только без постоянно открытого сайта (гибрид: веб-движок закрывается в трее, звук играет Rust) — отложено.

## 6. Этапы

Оценки для одного разработчика, знакомого с Rust.

### Этап 0. Прототип и решение «идём или нет» — 3–4 дня
Проверить на чистом Tauri-проекте то, от чего зависит весь план:
1. Вход через Google, Apple и Facebook во всплывающем окне WebView2 (с подменой UA и без). Окно входа должно вернуть результат в основное окно через `window.opener`.
2. Музыка играет 30+ минут при скрытом в трей окне, таймеры встроенного скрипта не засыпают.
3. `initialization_script` + remote capability: страница шлёт состояние в Rust.
4. Прозрачное окно без фокуса: клик по нему не забирает фокус у игры в полноэкранном окне.
5. Кнопки на превью в панели задач через подкласс окна Tauri.

**Критерий:** все пять работают. Если не работает п.1, см. риски.

### Этап 1. Каркас — 2 дня
Workspace, `tauri.conf.json`, `core::settings` с тестами на реальных `settings.json`, i18n в JSON, журнал, single instance, AUMID, каталог данных, разбор `--hidden`.

### Этап 2. Главное окно — 3 дня
Загрузка `/discover`, UA, флаги браузера, политика навигации и всплывающих окон (порт `INTERNAL` с тестами), клавиши, сохранение размера и положения, «крестик в трей», корректный выход при завершении работы Windows, офлайн и автоперезагрузка.

### Этап 3. Мост к плееру — 3–4 дня
`inject/player.js` (состояние, команды, громкость, перемотка, лайк с проверкой окна входа), `player.rs`, раздача состояния. Проверка на нескольких типах страниц: трек, плейлист, лента, без входа.

### Этап 4. Мини-плеер — 4–5 дней
`widget.html` + `bridge.js`, оба размера, масштаб, темы (включая системную и цвет по обложке), громкость колесом, перемотка, Win32-стили, сторож Win+D, прилипание, проверка при смене мониторов и после сна, логика «когда показывать».

### Этап 5. Трей и своё меню — 2–3 дня
Иконка, подсказка, клик левой кнопкой (показать/спрятать с учётом потери фокуса), HTML-меню трея и мини-плеера: размер от страницы, размещение у курсора, закрытие по потере фокуса и по клику мимо.

### Этап 6. Настройки, горячие клавиши, автозапуск — 2–3 дня
`settings.html` через `bridge.js`, применение каждой настройки на лету, запись сочетаний (пауза глобальных клавиш на время записи), список занятых сочетаний, автозапуск с `--hidden`.

### Этап 7. Discord — 2 дня
`crates/discord-ipc`, интеграция, подпись кнопки на текущем языке, очистка статуса при паузе и выходе.

### Этап 8. Панель задач и системные события — 2 дня
Кнопки назад / пауза / вперёд на превью (иконки как HICON из `assets/icons`), смена иконки при паузе, `WM_DISPLAYCHANGE`, `WM_POWERBROADCAST`.

### Этап 9. Установщик и миграция — 3–4 дня
- NSIS из бандлера Tauri: `installMode: currentUser`, языки en/ru, `sidebarImage`, `headerImage`, иконки, «Запустить после установки», без ярлыка на рабочем столе.
- `webviewInstallMode: downloadBootstrapper` для редких систем без WebView2.
- `hooks.nsh` (`NSIS_HOOK_PREINSTALL`): найти установку electron-builder в `HKCU\...\Uninstall`, тихо удалить её, не трогая `%APPDATA%\SoundCloud Desktop`.
- `migrate.rs` при первом запуске: убрать старую запись автозапуска Electron, перенести `settings.json` как есть.
- Вход в аккаунт: профиль Chromium из Electron в WebView2 автоматически не переносится. По умолчанию — один раз войти заново (сказать об этом в примечаниях к релизу). Необязательно, +2–3 дня: прочитать `Partitions/soundcloud/Cookies` (SQLite, ключ из `Local State` через DPAPI, AES-256-GCM) и добавить куки `soundcloud.com` через `ICoreWebView2CookieManager`.
- CI: `windows-latest`, `dtolnay/rust-toolchain`, `Swatinem/rust-cache`, `cargo tauri build`, выгрузка `.exe` в релиз (как сейчас).
- `tools/make-icons.ps1` → `cargo tauri icon assets/icon-512.png` + отдельная генерация иконок кнопок. `capture-docs.js` переписать последним или временно оставить на старой версии.

### Этап 10. Тестирование и выпуск — 3–5 дней
Бета-релиз (`v2.0.0-beta.N`) параллельно с 1.x, ручной чек-лист (раздел 8), исправления, затем `v2.0.0`.

**Итого: ~30–37 рабочих дней (6–7 недель)**, плюс 2–3 дня на перенос входа, если нужен.

## 7. Риски

| Риск | Вероятность | Что делать |
|---|---|---|
| Google блокирует вход во встроенном WebView2 («Этот браузер или приложение небезопасны») | Средняя | Проверить на этапе 0 с разными UA. Запасной путь: вход по почте / паролю SoundCloud работает всегда; для Google — открыть вход в системном браузере и перенести сессию SoundCloud (сложно, отдельная оценка) |
| WebView2 усыпляет скрытую страницу, музыка или Discord-статус замирают | Низкая–средняя | Флаги Chromium из раздела 4; держать WebView видимым, но со скрытым окном; Web Lock в скрипте |
| SoundCloud меняет вёрстку (риск есть и сейчас) | Средняя | Все селекторы в одном файле `inject/player.js`, `navigator.mediaSession` в приоритете, журнал при пустом состоянии |
| Подкласс окна конфликтует с обработкой сообщений в tao | Низкая | `SetWindowSubclass` поверх окна, всё необработанное — в `DefSubclassProc`; проверить на этапе 0 |
| Пользователи теряют вход при обновлении | Высокая без переноса кук | Перенос кук или явное предупреждение в релизе и при первом запуске |
| Нет WebView2 Runtime (старые Windows 10) | Низкая | Bootstrapper в установщике |

## 8. Проверка

**Автотесты (`cargo test`, `crates/core`):** чтение старых `settings.json` (полные, частичные, битые), политика URL (все текущие регулярки + `google.com.tr`, `evil-google.com`), разбор сочетаний, прилипание и «вернуть на экран» на нескольких мониторах, размещение меню у краёв, `fit()` для Discord, отбор изменений состояния.

**Ручной чек-лист перед релизом:**
- вход через почту, Google, Apple, Facebook; вход сохраняется после перезапуска;
- воспроизведение 1 час в трее; медиаклавиши; глобальные клавиши из полноэкранной игры;
- мини-плеер: все кнопки, громкость (кнопка, колесо, перетаскивание), перемотка, лайк без входа, Win+D, отключение второго монитора, смена масштаба Windows, сон и пробуждение;
- трей и меню: открытие у краёв экрана, закрытие кликом мимо;
- настройки: каждая применяется без перезапуска; язык меняет трей, превью, Discord;
- Discord: трек, пауза, перемотка, выход;
- обновление поверх 1.0.11: настройки на месте, старая версия удалена, автозапуск один, закреплённый ярлык работает;
- выключение Windows при свёрнутом в трей приложении не блокируется.

**Сравнение с 1.x:** размер установщика, память в простое и при воспроизведении, время запуска — замерить и указать в примечаниях к релизу.

## 9. Что не переносится или упрощается
- Перенос профиля из ранней сборки «SoundCloud Client» (в `main.js` при старте): к 2.0 не нужен.
- Подмена системного меню у области перетаскивания: в Tauri её нет.
- Цикл опроса страницы раз в секунду и номера запросов: заменены push-моделью.
- `koffi` и нативные модули Node: заменены крейтом `windows`.
