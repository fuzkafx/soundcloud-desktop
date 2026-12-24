// Замена *-preload.js из Electron: те же window.sc / window.cfg / window.menu поверх Tauri IPC,
// чтобы HTML-интерфейсы остались почти без изменений.
(() => {
  // Мини-плеер внутри страницы настроек (widget.html#preview): тот же вид, но данные даёт сама страница,
  // а кнопки ничего не делают
  if (location.hash === '#preview') {
    window.sc = { send() {}, onConfig: (fn) => { window.preview = { ...window.preview, config: fn }; }, onState: (fn) => { window.preview = { ...window.preview, state: fn }; } };
    return;
  }
  const T = window.__TAURI__;
  const invoke = T.core.invoke;
  // ответ на 'ready' / get должен прийти уже после подписки на события, иначе первое событие потеряется
  const subscriptions = [];
  const on = (event, fn) => { subscriptions.push(T.event.listen(event, (e) => fn(e.payload))); };
  const subscribed = () => Promise.all(subscriptions);

  // мини-плеер (widget-preload.js)
  const configFns = [];
  window.sc = {
    send: async (cmd, arg) => {
      if (cmd === 'ready') await subscribed();
      const r = await invoke('widget_cmd', { cmd, arg: arg === undefined ? null : arg });
      // на 'ready' настройки приходят прямо в ответе
      if (cmd === 'ready' && r) configFns.forEach((fn) => fn(r));
      return r;
    },
    onState: (fn) => on('state', fn),
    onConfig: (fn) => { configFns.push(fn); on('config', fn); },
  };

  // настройки (settings-preload.js)
  window.cfg = {
    get: async () => { await subscribed(); return invoke('settings_get'); },
    set: (key, value) => invoke('settings_set', { key, value }),
    action: (action) => invoke('settings_action', { action }),
    onChange: (fn) => on('settings', fn),
    onState: (fn) => on('state', fn),
    // картинка рабочего стола; пусто — её нет
    wallpaper: () => invoke('wallpaper'),
  };

  // своё контекстное меню (menu-preload.js)
  window.menu = {
    onShow: (fn) => { on('menu:show', fn); subscribed().then(() => invoke('menu_cmd', { cmd: 'ready' })); },
    size: (w, h) => invoke('menu_cmd', { cmd: 'size', w, h }),
    pick: (id) => invoke('menu_cmd', { cmd: 'pick', id }),
    close: () => invoke('menu_cmd', { cmd: 'close' }),
  };

  // Перетаскивание мини-плеера. Области -webkit-app-region: drag из widget.html движок WebView2
  // делает «заголовком окна»: правый клик по ним не доходит до страницы и меню не открывается.
  // Поэтому эти области выключаем и перетаскиваем сами — по разметке, как в Electron-версии.
  if (!/widget\.html$/.test(location.pathname)) return;
  const style = document.createElement('style');
  style.textContent = '*{-webkit-app-region:none!important;app-region:none!important}';
  (document.head || document.documentElement).appendChild(style);
  const noDrag = 'button, input, a, .bar, .cbar, .volpop, #art, .art';
  document.addEventListener('mousedown', (e) => {
    if (e.button !== 0 || document.body.classList.contains('locked')) return;
    if (e.target.closest(noDrag) || !e.target.closest('.card')) return;
    T.window.getCurrentWindow().startDragging();
  });
})();
