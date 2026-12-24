// Встраивается в soundcloud.com (initialization_script главного окна).
// Сам следит за нижней панелью плеера и отправляет изменения в Rust (push-модель),
// принимает команды через window.__scd.cmd(name, arg).
(() => {
  if (window.top !== window || !/(^|\.)soundcloud\.com$/.test(location.hostname) || window.__scd) return;

  const invoke = (cmd, args) => {
    const t = window.__TAURI_INTERNALS__;
    return t ? t.invoke(cmd, args) : Promise.reject(new Error('no tauri ipc'));
  };
  const q = (s) => document.querySelector(s);

  const PLAY = '.playControls__play, .playControl';
  const isPlaying = () => !!q('.playControls__play.playing, .playControl.playing');

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  const label = (el) => (el ? (el.getAttribute('title') || el.textContent || '').trim() : '');

  // Обложка: у нижней панели она мелкая, зато всегда от этого трека; крупная есть в Media Session, но сайт
  // обновляет её позже названия — берём, только если она уже от того же трека.
  function readArt(title) {
    const m = navigator.mediaSession && navigator.mediaSession.metadata;
    let art = m && m.artwork && m.artwork.length && (!title || m.title === title) ? m.artwork[0].src : '';
    if (!art) {
      const s = q('.playbackSoundBadge .sc-artwork span');
      const mm = (s ? getComputedStyle(s).backgroundImage : '').match(/url\("?(.*?)"?\)/);
      art = mm ? mm[1] : '';
    }
    return art.replace(/-(large|original|t\d+x\d+)\./, '-t200x200.');
  }

  function readState() {
    const m = navigator.mediaSession && navigator.mediaSession.metadata;
    const t = q('.playbackSoundBadge__titleLink'), a = q('.playbackSoundBadge__lightLink');
    const title = label(t) || (m && m.title) || '';
    const bar = q('.playbackTimeline__progressWrapper');
    const lk = q('.playbackSoundBadge__like');
    const vol = q('.volume__sliderWrapper');
    const volBox = q('.volume');
    const sh = q('.shuffleControl'), rp = q('.repeatControl');
    const rpCls = rp ? rp.className : '';
    return {
      // плеер на месте и понимает команды
      ready: !!q(PLAY),
      title,
      artist: label(a) || (m && m.artist) || '',
      url: t ? t.href : '',
      art: readArt(title),
      playing: isPlaying(),
      pos: +(bar && bar.getAttribute('aria-valuenow')) || 0,
      dur: +(bar && bar.getAttribute('aria-valuemax')) || 0,
      liked: !!(lk && lk.classList.contains('sc-button-selected')),
      hasLike: !!lk,
      volume: vol ? Math.round((+vol.getAttribute('aria-valuenow') || 0) * 100) : 100,
      muted: !!(volBox && (volBox.classList.contains('muted') || volBox.getAttribute('data-level') === '0')),
      shuffle: !!(sh && sh.classList.contains('m-shuffling')),
      repeat: /m-one/.test(rpCls) ? 'one' : /m-all/.test(rpCls) ? 'all' : 'none',
      hasExtra: !!(sh && rp),
      // сайт открывается и без сети (из кэша), поэтому об обрыве говорит сам браузер. Если Wi-Fi есть, а интернета
      // за ним нет, браузер этого не видит, но сайт показывает свою заглушку с кнопкой Reload
      online: navigator.onLine && !q('#app button.reload-button'),
    };
  }

  // ---------- Отправка состояния ----------
  // diag: признаки фоновой работы (для проверки, что скрытая страница не засыпает)
  const startedAt = Date.now();
  let lastKey = '', lastSent = 0, beat = 0, lastTick = Date.now(), maxGap = 0;

  function push(force) {
    const s = readState();
    keepMute(s);
    const now = Date.now();
    // позиция меняется каждую секунду во время игры — тогда и шлём раз в секунду, на паузе только изменения
    const key = JSON.stringify(s);
    if (!force && key === lastKey && now - lastSent < 5000) return;
    lastKey = key; lastSent = now;
    const diag = { beat: ++beat, uptime: now - startedAt, hidden: document.hidden, maxGap };
    maxGap = 0;
    invoke('player_event', { state: { ...s, pageTitle: document.title, diag } }).catch(() => {});
  }

  // Выключенный звук сайт после перезагрузки забывает, и музыка внезапно играет вслух: помним сами
  const MUTED = 'scd-muted';
  let muteRestored = false;
  function keepMute(s) {
    if (!s.ready || !q('.volume__button')) return;
    try {
      const saved = localStorage.getItem(MUTED) === '1';
      if (!muteRestored) {
        muteRestored = true;
        if (saved && !s.muted) click('.volume__button');
      } else if (saved !== s.muted) {
        localStorage.setItem(MUTED, s.muted ? '1' : '0');
      }
    } catch { /* хранилище запрещено — обойдёмся */ }
  }

  let pushTimer = 0;
  const schedule = () => { if (!pushTimer) pushTimer = setTimeout(() => { pushTimer = 0; push(false); }, 100); };

  let observed = null;
  const observer = new MutationObserver(schedule);
  setInterval(() => {
    const now = Date.now();
    maxGap = Math.max(maxGap, now - lastTick);
    lastTick = now;
    const target = q('.playControls');
    if (target && target !== observed) {
      observer.disconnect();
      observer.observe(target, { subtree: true, attributes: true, childList: true, characterData: true });
      observed = target;
    }
    push(false);
  }, 1000);

  // ---------- Команды ----------
  const click = (sel) => { const b = q(sel); if (b) b.click(); return !!b; };
  const after = (ms) => setTimeout(() => push(true), ms);

  // Shift+↑/↓ на сайте меняет громкость на 10%
  function volumeSteps(n) {
    const key = n > 0 ? 'ArrowUp' : 'ArrowDown', code = n > 0 ? 38 : 40;
    for (let i = 0; i < Math.abs(n); i++) {
      for (const type of ['keydown', 'keyup']) {
        document.dispatchEvent(new KeyboardEvent(type, { key, code: key, keyCode: code, which: code, shiftKey: true, bubbles: true }));
      }
    }
    const v = q('.volume'); if (v) v.classList.remove('expanded', 'hover');
  }

  // Пока идёт одна установка, новые запросы только меняют цель: перетаскивание по шкале
  // не выстраивает очередь, а сразу идёт к последнему значению.
  let volTarget = null, volRunning = false;
  async function setVolume(target) {
    volTarget = Math.round(Math.min(Math.max(+target || 0, 0), 100) / 10) * 10;
    if (volRunning) return;
    volRunning = true;
    try {
      let s = readState();
      if (s.muted && volTarget > 0) { click('.volume__button'); await sleep(40); s = readState(); }
      for (let guard = 0; guard < 24 && s.volume !== volTarget; guard++) {
        // сайт меняет громкость шагами по 10. Если её поставили ползунком сайта (скажем, 34), ровно в цель
        // не попасть: останавливаемся на ближайшем шаге, иначе громкость качалась 34 → 44 → 34 и не менялась
        const diff = volTarget - s.volume;
        const edge = volTarget === 0 || volTarget === 100 ? Math.sign(diff) : 0;
        const steps = Math.round(diff / 10) || edge;
        if (!steps) break;
        volumeSteps(steps);
        await sleep(40);
        const a = readState();
        if (a.volume === s.volume) break; // упёрлись в 0 или 100
        s = a;
      }
    } finally {
      volRunning = false;
      push(true);
    }
  }

  // «Громче» и «Тише»: ровно на деление от нынешней громкости
  async function volumeBy(d) {
    const n = Math.round((+d || 0) / 10);
    if (!n) return;
    if (volRunning) { volTarget = Math.min(Math.max(volTarget + n * 10, 0), 100); return; }
    if (n > 0 && readState().muted) { click('.volume__button'); await sleep(40); }
    volumeSteps(n);
    after(60);
  }

  // Переход внутри сайта, как по обычной ссылке: музыка не прерывается
  function go(href) {
    const a = document.createElement('a');
    a.href = href;
    a.style.display = 'none';
    (q('#content') || document.body).appendChild(a);
    a.click();
    setTimeout(() => a.remove(), 1000);
  }

  function seek(frac) {
    const el = q('.playbackTimeline__progressWrapper');
    if (!el) return;
    const r = el.getBoundingClientRect();
    const x = r.left + r.width * Math.min(Math.max(+frac || 0, 0), 1), y = r.top + r.height / 2;
    const o = { bubbles: true, cancelable: true, clientX: x, clientY: y, button: 0, view: window };
    el.dispatchEvent(new MouseEvent('mousedown', o));
    document.dispatchEvent(new MouseEvent('mouseup', o));
    el.dispatchEvent(new MouseEvent('click', o));
  }

  const signal = (kind) => invoke('page_signal', { kind }).catch(() => {});
  // Без входа сайт в ответ на play / like открывает окно входа на скрытой странице — просим показать окно.
  // Окно входа (2026): div.modal.auth-modal с iframe secure.soundcloud.com/web-auth.
  // offsetParent для него всегда null (position: fixed), поэтому видимость — по размеру и стилям.
  // Только окно входа: общий класс .modal есть и у других окон сайта (поделиться, плейлист),
  // и из-за него главное окно выскакивало бы при обычном нажатии «играть».
  const LOGIN_MODAL = '.auth-modal, .webAuthContainerWrapper, iframe[src*="secure.soundcloud.com/web-auth"]';
  const isShown = (el) => {
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) return false;
    const cs = getComputedStyle(el);
    return cs.display !== 'none' && cs.visibility !== 'hidden' && +cs.opacity > 0.05;
  };
  const loginModalOpen = () => [...document.querySelectorAll(LOGIN_MODAL)].some(isShown);
  // окно появляется с анимацией прозрачности: проверяем дважды, сигналим один раз
  const checkLoginModal = () => {
    let sent = false;
    for (const ms of [600, 1500]) {
      setTimeout(() => {
        if (!sent && loginModalOpen()) { sent = true; signal('show'); }
        push(true);
      }, ms);
    }
  };

  window.__scd = {
    cmd(name, arg) {
      switch (name) {
        case 'play': click(PLAY); after(150); checkLoginModal(); break;
        case 'resume': if (!isPlaying()) { click(PLAY); checkLoginModal(); } after(150); break;
        case 'pause': if (isPlaying()) click(PLAY); after(150); break;
        case 'next': click('.skipControl__next'); after(400); checkLoginModal(); break;
        case 'prev': click('.skipControl__previous'); after(400); checkLoginModal(); break;
        case 'shuffle': click('.shuffleControl'); after(150); break;
        case 'repeat': click('.repeatControl'); after(150); break;
        case 'mute': click('.volume__button'); after(150); break;
        case 'volume': setVolume(arg); break;
        case 'volumeBy': volumeBy(arg); break;
        case 'seek': seek(arg); after(250); checkLoginModal(); break;
        case 'like':
          click('.playbackSoundBadge__like');
          checkLoginModal();
          break;
        case 'go': go(arg); break;
        case 'sync': push(true); break;
      }
    },
  };

  // Сочетания главного окна, которые WebView2 не обрабатывает сам
  window.addEventListener('keydown', (e) => {
    if (!e.ctrlKey || e.altKey) return;
    // по месту клавиши — для русской раскладки, где на этих клавишах «б» и «й»; на французской на месте Q стоит A
    if (e.key === ',' || (e.code === 'Comma' && !/^[a-z]$/i.test(e.key))) { e.preventDefault(); signal('settings'); }
    else if (e.key.toLowerCase() === 'q' || (e.code === 'KeyQ' && !/^[a-z]$/i.test(e.key))) { e.preventDefault(); signal('quit'); }
  }, true);
})();
