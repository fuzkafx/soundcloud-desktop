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

  // диагностика прототипа: ошибки play() (NotAllowedError = блокировка автовоспроизведения)
  const mediaErrors = [];
  const origPlay = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function (...args) {
    const p = origPlay.apply(this, args);
    if (p && p.catch) p.catch((e) => { mediaErrors.push(`${e.name}: ${e.message}`.slice(0, 160)); });
    return p;
  };
  // диагностика прототипа: ошибки страницы и запросов к медиа
  const pageErrors = [];
  const note = (s) => { pageErrors.push(String(s).slice(0, 200)); if (pageErrors.length > 20) pageErrors.shift(); };
  const origErr = console.error;
  console.error = function (...a) { note('console: ' + a.map((x) => (x && x.message) || x).join(' ')); return origErr.apply(this, a); };
  window.addEventListener('error', (e) => note('error: ' + e.message));
  window.addEventListener('unhandledrejection', (e) => note('rejection: ' + ((e.reason && (e.reason.name + ' ' + e.reason.message)) || e.reason)));
  const origFetch = window.fetch;
  window.fetch = function (input, init) {
    const u = String((input && input.url) || input);
    return origFetch.call(this, input, init).then((r) => {
      if (/media|stream|playback|\.m3u8|cf-hls|sndcdn/.test(u) || !r.ok) note(`fetch ${r.status} ${u.split('?')[0]}`);
      return r;
    }, (e) => { note(`fetch FAIL ${u.split('?')[0]} ${e}`); throw e; });
  };
  const origOpen = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (m, u, ...rest) {
    const url = String(u);
    this.addEventListener('loadend', () => { if (/media|stream|playback|\.m3u8|cf-hls|sndcdn/.test(url) || this.status >= 400 || this.status === 0) note(`xhr ${this.status} ${url.split('?')[0]}`); });
    return origOpen.call(this, m, u, ...rest);
  };
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  function readState() {
    const m = navigator.mediaSession && navigator.mediaSession.metadata;
    const t = q('.playbackSoundBadge__titleLink'), a = q('.playbackSoundBadge__lightLink');
    let art = m && m.artwork && m.artwork.length ? m.artwork[m.artwork.length - 1].src : '';
    if (!art) {
      const s = q('.playbackSoundBadge .sc-artwork span');
      const bg = s ? getComputedStyle(s).backgroundImage : '';
      const mm = bg.match(/url\("?(.*?)"?\)/);
      art = mm ? mm[1] : '';
    }
    const bar = q('.playbackTimeline__progressWrapper');
    const lk = q('.playbackSoundBadge__like');
    const vol = q('.volume__sliderWrapper');
    const volBox = q('.volume');
    const sh = q('.shuffleControl'), rp = q('.repeatControl');
    const rpCls = rp ? rp.className : '';
    return {
      title: (m && m.title) || (t && (t.getAttribute('title') || t.textContent.trim())) || '',
      artist: (m && m.artist) || (a && (a.getAttribute('title') || a.textContent.trim())) || '',
      url: t ? t.href : '',
      art: art.replace(/-t\d+x\d+\./, '-t200x200.'),
      playing: !!q('.playControls__play.playing, .playControl.playing'),
      pos: +(bar && bar.getAttribute('aria-valuenow')) || 0,
      dur: +(bar && bar.getAttribute('aria-valuemax')) || 0,
      liked: !!(lk && lk.classList.contains('sc-button-selected')),
      hasLike: !!lk,
      volume: vol ? Math.round((+vol.getAttribute('aria-valuenow') || 0) * 100) : 100,
      muted: !!(volBox && (volBox.classList.contains('muted') || volBox.getAttribute('data-level') === '0')),
      shuffle: !!(sh && sh.classList.contains('m-shuffling')),
      repeat: /m-one/.test(rpCls) ? 'one' : /m-all/.test(rpCls) ? 'all' : 'none',
      hasExtra: !!(sh && rp),
    };
  }

  // ---------- Отправка состояния ----------
  // diag: признаки фоновой работы (для проверки, что скрытая страница не засыпает)
  const startedAt = Date.now();
  let lastKey = '', lastSent = 0, beat = 0, lastTick = Date.now(), maxGap = 0;

  function push(force) {
    const s = readState();
    const now = Date.now();
    // позиция меняется каждую секунду во время игры — тогда и шлём раз в секунду, на паузе только изменения
    const key = JSON.stringify(s);
    if (!force && key === lastKey && now - lastSent < 5000) return;
    lastKey = key; lastSent = now;
    const diag = { beat: ++beat, uptime: now - startedAt, hidden: document.hidden, maxGap };
    maxGap = 0;
    invoke('player_event', { state: { ...s, pageTitle: document.title, diag } }).catch(() => {});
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
        const diff = volTarget - s.volume;
        volumeSteps(Math.sign(diff) * Math.max(1, Math.round(Math.abs(diff) / 10)));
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
  const LOGIN_MODAL = '.auth-modal, .webAuthContainerWrapper, iframe[src*="secure.soundcloud.com/web-auth"], .modal';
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
        case 'play': {
          const btn = q('.playControls__play, .playControl');
          const before = readState().playing;
          if (btn) btn.click();
          after(150);
          checkLoginModal();
          // диагностика прототипа: нажалась ли кнопка и что с воспроизведением через 1.5 с
          setTimeout(() => signal('diag play ' + JSON.stringify({
            found: !!btn, cls: btn ? btn.className : '', before, after: readState().playing,
            hidden: document.hidden, vis: document.visibilityState, focus: document.hasFocus(),
            activated: !!(navigator.userActivation && navigator.userActivation.hasBeenActive),
            media: [...document.querySelectorAll('audio, video')].map((m) => ({ paused: m.paused, rs: m.readyState, err: m.error && m.error.code })),
            login: loginModalOpen(),
            mediaErrors: mediaErrors.splice(0),
            pageErrors: pageErrors.splice(0),
            mse: typeof MediaSource !== 'undefined' && MediaSource.isTypeSupported('audio/mp4; codecs="mp4a.40.2"'),
            eme: typeof navigator.requestMediaKeySystemAccess === 'function',
          })), 1500);
          break;
        }
        case 'next': click('.skipControl__next'); after(400); checkLoginModal(); break;
        case 'prev': click('.skipControl__previous'); after(400); checkLoginModal(); break;
        case 'shuffle': click('.shuffleControl'); after(150); break;
        case 'repeat': click('.repeatControl'); after(150); break;
        case 'mute': click('.volume__button'); after(150); break;
        case 'volume': setVolume(arg); break;
        case 'volumeBy': setVolume((volRunning ? volTarget : readState().volume) + (+arg || 0)); break;
        case 'seek': seek(arg); after(250); break;
        case 'like':
          click('.playbackSoundBadge__like');
          checkLoginModal();
          break;
        case 'sync': push(true); break;
      }
    },
  };

  // Сочетания главного окна, которые WebView2 не обрабатывает сам
  window.addEventListener('keydown', (e) => {
    if (!e.ctrlKey || e.altKey) return;
    if (e.key === ',') { e.preventDefault(); signal('settings'); }
    else if (e.key.toLowerCase() === 'q' || e.code === 'KeyQ') { e.preventDefault(); signal('quit'); }
  }, true);
})();
