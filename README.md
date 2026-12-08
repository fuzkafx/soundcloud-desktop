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

1. Скачайте `SoundCloud.exe` со страницы [Releases](https://github.com/fuzkafx/soundcloud-desktop/releases/latest). Установка не нужна: положите файл в любую папку, например `%LOCALAPPDATA%\Programs\SoundCloud`, и запустите. Нужен WebView2, он уже есть в Windows 10 и 11.
2. Windows SmartScreen может предупредить, что издатель неизвестен (у программы нет платной подписи): нажмите «Подробнее» → «Выполнить в любом случае».
3. Войдите в свой аккаунт SoundCloud в окне программы. Вход сохраняется.

Чтобы закрепить на панели задач, нажмите правой кнопкой на значок запущенной программы → «Закрепить на панели задач».

Версия 2.x переписана на Rust (Tauri) и занимает в разы меньше места и памяти. Discord-статус, глобальные горячие клавиши и автозапуск в ней пока не работают. Если они нужны, возьмите установщик версии [1.0.11](https://github.com/fuzkafx/soundcloud-desktop/releases/tag/v1.0.11) на Electron.

### Возможности

- Отдельное окно вместо вкладки браузера, своя иконка на панели задач.
- Крестик сворачивает в трей, музыка продолжает играть.
- **Мини-плеер** поверх окон: обложка, название, перемотка, назад / пауза / вперёд, лайк, перемешивание и повтор, **громкость** (кнопка или колесо мыши над плеером).
- Компактный и обычный размер, тёмная, светлая, системная тема или цвет по обложке, свой акцентный цвет, прозрачность и масштаб.
- Прилипание к краям экрана, закрепление положения, контекстное меню по правому клику.
- Кнопки управления на превью окна в панели задач, медиаклавиши клавиатуры.
- Статус «Слушает» в Discord: трек, исполнитель, обложка, время и кнопка «Слушать на SoundCloud». Отключается в настройках.
- Запуск вместе с Windows (можно сразу в трей).
- Интерфейс на русском и английском.

### Настройки

Открываются тремя способами: правой кнопкой по значку в трее → «Настройки…», правой кнопкой по мини-плееру → «Настройки…» или `Ctrl+,` в главном окне.

- **Основное:** язык, что делает крестик (в трей или выход), автозапуск с Windows.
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

1. Download `SoundCloud.exe` from [Releases](https://github.com/fuzkafx/soundcloud-desktop/releases/latest). No installation needed: put it in any folder, for example `%LOCALAPPDATA%\Programs\SoundCloud`, and run it. It needs WebView2, which Windows 10 and 11 already have.
2. Windows SmartScreen may warn about an unknown publisher (the app is not code-signed): click "More info" → "Run anyway".
3. Sign in to SoundCloud inside the app. The session is kept between launches.

To pin it, right-click the running app's taskbar icon → "Pin to taskbar".

Version 2.x is rewritten in Rust (Tauri) and takes far less disk space and memory. The Discord status, global hotkeys and start with Windows do not work in it yet. If you need them, use the Electron installer of [1.0.11](https://github.com/fuzkafx/soundcloud-desktop/releases/tag/v1.0.11).

### Features

- Its own window and taskbar icon instead of a browser tab.
- The close button sends it to the tray, music keeps playing.
- **Mini player** that floats on top: artwork, title, seek bar, previous / play-pause / next, like, shuffle and repeat, **volume** (button or mouse wheel over the player).
- Normal and compact sizes; dark, light, system or artwork-based theme; custom accent color, opacity and scale.
- Snaps to screen edges, can be locked in place, right-click menu.
- Taskbar thumbnail buttons and keyboard media keys.
- Discord "Listening to" status: track, artist, artwork, time and a "Listen on SoundCloud" button. Can be turned off in settings.
- Start with Windows (optionally straight to the tray).
- Russian and English UI.

### Settings

Open them from the tray icon (right-click → "Settings…"), by right-clicking the mini player, or with `Ctrl+,` in the main window.

- **General:** language, what the close button does (tray or quit), start with Windows.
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

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. It only loads soundcloud.com (and the sign-in pages you choose); what SoundCloud collects is covered by the [SoundCloud privacy policy](https://soundcloud.com/pages/privacy). Settings and your session are stored locally in `%APPDATA%\SoundCloud Desktop`.

Программа ничего не отправляет никуда, кроме самого soundcloud.com и выбранной вами страницы входа. Настройки и вход хранятся только на вашем компьютере в `%APPDATA%\SoundCloud Desktop`.

## Uninstall / Удаление

Windows Settings → Apps → SoundCloud Desktop → Uninstall. / Параметры Windows → Приложения → SoundCloud Desktop → Удалить.

## License

[MIT](LICENSE)

The mini player and settings UI were polished with [unslop](https://github.com/heydamir/unslop) by Damir Sokolovsky ([@heydamir](https://x.com/heydamir)).
