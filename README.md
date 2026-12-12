# SoundCloud Desktop

Unofficial desktop client for [soundcloud.com](https://soundcloud.com) on Windows, with a mini player widget that stays on screen while the app is in the tray.

**[Русский](#русский)** · **[English](#english)**

> Not affiliated with, endorsed or sponsored by SoundCloud. It is the regular SoundCloud website in its own window, nothing is modified or downloaded.

<p align="center">
  <img src="docs/widget.gif" alt="Mini player: volume, pause, next track" width="552">
</p>

<p align="center">
  <a href="https://github.com/fuzkafx/soundcloud-desktop/releases/latest"><b>⬇ Download for Windows / Скачать для Windows</b></a>
</p>

![Main window](docs/main-window.png)

<p align="center">
  <img src="docs/settings.png" alt="Settings" width="420">
</p>

<p align="center">
  <img src="docs/menu.png" alt="Mini player menu" width="221">
  &nbsp;&nbsp;
  <img src="docs/discord.png" alt="Discord status: listening to a track" width="336">
</p>

---

## Русский

### Установка

1. Скачайте `SoundCloud-Desktop-Setup-<версия>.exe` со страницы [Releases](https://github.com/fuzkafx/soundcloud-desktop/releases/latest) и запустите. Установщик не просит прав администратора, ставит программу только для вас и добавляет ярлык в меню «Пуск» (на рабочий стол — нет). Версию 1.x он удалит сам, настройки сохранятся. Нужен WebView2, он уже есть в Windows 10 и 11.
   Без установки: скачайте `SoundCloud.exe`, положите в любую папку и запустите.
   Через winget (когда пакет пройдёт проверку Microsoft): `winget install fuzkafx.SoundCloudDesktop`.
2. Windows SmartScreen может предупредить, что издатель неизвестен (у программы нет платной подписи): нажмите «Подробнее» → «Выполнить в любом случае».
3. Войдите в свой аккаунт SoundCloud в окне программы. Вход сохраняется.

Чтобы закрепить на панели задач, нажмите правой кнопкой на значок запущенной программы → «Закрепить на панели задач».

Версия 2.x переписана на Rust (Tauri): умеет всё то же, что 1.x на Electron, но занимает в разы меньше места.

### Возможности

- Отдельное окно вместо вкладки браузера, своя иконка на панели задач.
- Крестик сворачивает в трей, музыка продолжает играть.
- **Мини-плеер** поверх окон: обложка, название, перемотка, назад / пауза / вперёд, лайк, перемешивание и повтор, **громкость** (кнопка или колесо мыши над плеером).
- Компактный и обычный размер, тёмная, светлая, системная тема или цвет по обложке, свой акцентный цвет, прозрачность и масштаб.
- Прилипание к краям экрана, закрепление положения, контекстное меню по правому клику.
- Кнопки управления на превью окна в панели задач, медиаклавиши клавиатуры.
- Статус «Слушает» в Discord: трек, исполнитель, обложка, время и кнопка «Слушать на SoundCloud». Отключается в настройках.
- Запуск вместе с Windows (можно сразу в трей): сайт загружается через 20 секунд, чтобы не тормозить вход в систему.
- Сама проверяет обновления раз в сутки и ставит новую версию по кнопке «Обновить» в трее или в настройках.
- Без интернета показывает экран «Нет соединения» и возвращается на сайт, когда сеть появится.
- Пункты на значке в панели задач (правый клик): играть / пауза, следующий, предыдущий, мини-плеер, настройки. Те же команды из командной строки: `SoundCloud.exe --play-pause`, `--next`, `--prev`, `--widget`, `--settings` (например, для Stream Deck).
- По желанию продолжает последний трек сразу после запуска.
- Интерфейс на русском и английском.

### Настройки

Открываются тремя способами: правой кнопкой по значку в трее → «Настройки…», правой кнопкой по мини-плееру → «Настройки…» или `Ctrl+,` в главном окне.

- **Основное:** язык, что делает крестик (в трей или выход), автозапуск с Windows, статус в Discord, продолжение воспроизведения после запуска.
- **Обновления и помощь:** проверка обновлений, «Выйти из аккаунта» (стирает данные входа, если вход перестал работать), журнал программы.
- **Мини-плеер:** когда показывать, поверх всех окон, прилипание к краям, закрепление положения, регулятор громкости, кнопки «Перемешать» и «Повтор».
- **Внешний вид:** размер (обычный или компактный), тема, акцентный цвет, непрозрачность, масштаб.

Самое нужное есть и в меню по правому клику на мини-плеере.

### Горячие клавиши

| Клавиши | Действие |
|---|---|
| `Alt+←` / `Alt+→` | Назад / вперёд по страницам |
| `F5`, `Ctrl+R` | Обновить страницу |
| `Ctrl+,` | Настройки |
| `Ctrl+Q` | Выход |

Глобальные клавиши работают из любой программы, их можно изменить или выключить в «Настройки → Горячие клавиши»:

| Клавиши | Действие |
|---|---|
| `Ctrl+Alt+P` | Играть / пауза |
| `Ctrl+Alt+→` / `Ctrl+Alt+←` | Следующий / предыдущий трек |
| `Ctrl+Alt+↑` / `Ctrl+Alt+↓` | Громче / тише |
| `Ctrl+Shift+Alt+M` | Выключить звук |

Клик по мини-плееру не забирает фокус у программы, в которой вы работаете или играете.

---

## English

### Install

1. Download `SoundCloud-Desktop-Setup-<version>.exe` from [Releases](https://github.com/fuzkafx/soundcloud-desktop/releases/latest) and run it. The installer needs no administrator rights, installs for your account only and adds a Start menu shortcut (no desktop icon). It removes version 1.x for you and keeps your settings. It needs WebView2, which Windows 10 and 11 already have.
   No install: download `SoundCloud.exe`, put it in any folder and run it.
   With winget (once Microsoft approves the package): `winget install fuzkafx.SoundCloudDesktop`.
2. Windows SmartScreen may warn about an unknown publisher (the app is not code-signed): click "More info" → "Run anyway".
3. Sign in to SoundCloud inside the app. The session is kept between launches.

To pin it, right-click the running app's taskbar icon → "Pin to taskbar".

Version 2.x is rewritten in Rust (Tauri): it does everything 1.x on Electron did, in a fraction of the disk space.

### Features

- Its own window and taskbar icon instead of a browser tab.
- The close button sends it to the tray, music keeps playing.
- **Mini player** that floats on top: artwork, title, seek bar, previous / play-pause / next, like, shuffle and repeat, **volume** (button or mouse wheel over the player).
- Normal and compact sizes; dark, light, system or artwork-based theme; custom accent color, opacity and scale.
- Snaps to screen edges, can be locked in place, right-click menu.
- Taskbar thumbnail buttons and keyboard media keys.
- Discord "Listening to" status: track, artist, artwork, time and a "Listen on SoundCloud" button. Can be turned off in settings.
- Start with Windows (optionally straight to the tray); the site loads 20 seconds later so sign-in to Windows stays fast.
- Checks for updates once a day and installs the new version from the "Update" button in the tray or settings.
- Without internet it shows a "No connection" screen and goes back to the site when the network returns.
- Tasks on the taskbar icon (right click): play / pause, next, previous, mini player, settings. The same commands work from the command line: `SoundCloud.exe --play-pause`, `--next`, `--prev`, `--widget`, `--settings` (for a Stream Deck, for example).
- Optionally resumes the last track right after start.
- Russian and English UI.

### Settings

Open them from the tray icon (right-click → "Settings…"), by right-clicking the mini player, or with `Ctrl+,` in the main window.

- **General:** language, what the close button does (tray or quit), start with Windows, Discord status, resume playback on start.
- **Updates and help:** update check, "Sign out" (erases sign-in data when signing in stops working), the app log.
- **Mini player:** when to show it, always on top, snap to edges, lock position, volume control, Shuffle and Repeat buttons.
- **Appearance:** size (normal or compact), theme, accent color, opacity, scale.

The most used options are also in the mini player's right-click menu.

### Shortcuts

| Keys | Action |
|---|---|
| `Alt+←` / `Alt+→` | Back / forward |
| `F5`, `Ctrl+R` | Reload |
| `Ctrl+,` | Settings |
| `Ctrl+Q` | Quit |

Global hotkeys work from any app and can be changed or turned off in Settings → Hotkeys:

| Keys | Action |
|---|---|
| `Ctrl+Alt+P` | Play / pause |
| `Ctrl+Alt+→` / `Ctrl+Alt+←` | Next / previous track |
| `Ctrl+Alt+↑` / `Ctrl+Alt+↓` | Volume up / down |
| `Ctrl+Shift+Alt+M` | Mute |

Clicking the mini player does not take focus away from the app you are working or playing in.

---

## Build from source

Requires Node.js 18+ on Windows.

```bash
npm install
npm start          # run in development
npm run dist       # build the installer into dist/
```

`npm run icons` regenerates `assets/icon.ico` and the thumbnail button images.

Releases are also built automatically by GitHub Actions when a `v*` tag is pushed (see `.github/workflows/build.yml`).

## Privacy / Приватность

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. It only loads soundcloud.com (and the sign-in pages you choose); what SoundCloud collects is covered by the [SoundCloud privacy policy](https://soundcloud.com/pages/privacy). Settings are stored locally in `%APPDATA%\SoundCloud Desktop`, your session and cache in `%LOCALAPPDATA%\com.github.soundcloud-desktop`.

Программа ничего не отправляет никуда, кроме самого soundcloud.com и выбранной вами страницы входа. Всё хранится только на вашем компьютере: настройки в `%APPDATA%\SoundCloud Desktop`, вход и кэш в `%LOCALAPPDATA%\com.github.soundcloud-desktop`.

## Uninstall / Удаление

Windows Settings → Apps → SoundCloud Desktop → Uninstall. By default it removes everything: the program, the Start menu shortcut, autostart, settings, sign-in data and logs. Untick "Settings, sign-in data…" to keep them.

Параметры Windows → Приложения → SoundCloud Desktop → Удалить. По умолчанию удаляется всё: программа, ярлык в «Пуске», автозапуск, настройки, данные входа и журналы. Чтобы их сохранить, снимите галочку «Настройки, данные входа…».

## License

[MIT](LICENSE)

The mini player and settings UI were polished with [unslop](https://github.com/heydamir/unslop) by Damir Sokolovsky ([@heydamir](https://x.com/heydamir)).
