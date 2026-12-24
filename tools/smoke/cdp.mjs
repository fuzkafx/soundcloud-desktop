// Мини-клиент Chrome DevTools Protocol для проверок в GitHub Actions (порт отладки WebView2 9222).
//   node cdp.mjs targets            — список страниц
//   node cdp.mjs open <url>         — главное окно делает window.open(url), как кнопка «Войти через Google»
//   node cdp.mjs main <js>          — выполнить выражение на странице soundcloud.com и напечатать результат
//   node cdp.mjs close-popup        — окно входа вызывает window.close(), как после успешного входа
//   node cdp.mjs settings <js>      — то же на странице настроек
//   node cdp.mjs shot <файл.png>     — снимок страницы настроек
import { writeFileSync } from 'node:fs';
const PORT = 9222;
const own = (u) => u.startsWith('http://tauri.localhost/') || u.startsWith('https://tauri.localhost/');
const isMain = (u) => /^https:\/\/([a-z0-9-]+\.)?soundcloud\.com\//.test(u);

async function targets() {
  return (await fetch(`http://127.0.0.1:${PORT}/json/list`)).json();
}

async function send(target, method, params, ms = 5000) {
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  const result = await new Promise((r) => {
    ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id === 1) r(d.result ?? d.error); };
    ws.send(JSON.stringify({ id: 1, method, params }));
    setTimeout(() => r(null), ms); // window.close() может закрыть страницу раньше ответа
  });
  ws.close();
  return result;
}
const evaluate = (target, expression) => send(target, 'Runtime.evaluate', { expression, userGesture: true, returnByValue: true, awaitPromise: true });

const pages = async () => (await targets()).filter((t) => t.type === 'page');
const [step, arg] = process.argv.slice(2);
if (step === 'targets') {
  for (const t of await targets()) console.log(t.type, t.url.slice(0, 120));
} else if (step === 'open') {
  const main = (await pages()).find((t) => isMain(t.url));
  if (!main) throw new Error('no soundcloud.com page');
  console.log(JSON.stringify(await evaluate(main, `!!window.open(${JSON.stringify(arg)}, 'login', 'width=500,height=600')`)));
} else if (step === 'settings' || step === 'main' || step === 'shot') {
  const s = (await pages()).find((t) => (step === 'main' ? isMain(t.url) : t.url.includes('/settings.html')));
  if (!s) throw new Error(`no page for ${step}`);
  if (step === 'shot') {
    const r = await send(s, 'Page.captureScreenshot', { format: 'png' }, 15000);
    if (!r?.data) throw new Error('no screenshot');
    writeFileSync(arg, Buffer.from(r.data, 'base64'));
  } else {
    const r = await evaluate(s, arg);
    console.log(r?.result?.value ?? JSON.stringify(r));
  }
} else if (step === 'close-popup') {
  const popup = (await pages()).find((t) => !own(t.url) && !isMain(t.url));
  if (!popup) throw new Error('no popup page');
  console.log('closing', popup.url.slice(0, 80));
  await evaluate(popup, 'window.close()');
}
process.exit(0);
