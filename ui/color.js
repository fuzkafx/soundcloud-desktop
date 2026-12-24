// Цвет человек выбирает любой, а читаться он должен везде: на тёмной и светлой карточке, со значком поверх.
(() => {
  const parse = (hex) => {
    const n = parseInt(String(hex || '').replace('#', ''), 16);
    return Number.isNaN(n) ? [255, 85, 0] : [n >> 16 & 255, n >> 8 & 255, n & 255];
  };
  const hex = (c) => '#' + c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('');
  // яркость и контраст по WCAG
  const lum = (c) => {
    const [r, g, b] = c.map((v) => { v /= 255; return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; });
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const contrast = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
  const mix = (a, b, k) => a.map((v, i) => v + (b[i] - v) * k);

  window.color = {
    // значок на кнопке этого цвета: белый, а на жёлтом и светло-зелёном — тёмный
    on: (accent) => (contrast(parse(accent), [255, 255, 255]) < 2.5 ? '#171717' : '#ffffff'),
    // тот же цвет для линий и значков на фоне bg: темнее или светлее ровно настолько, чтобы его было видно
    ink: (accent, bg) => {
      const a = parse(accent), to = lum(bg) > 0.4 ? [0, 0, 0] : [255, 255, 255];
      let k = 0;
      while (k < 1 && contrast(mix(a, to, k), bg) < 3) k += 0.05;
      return hex(mix(a, to, Math.min(k, 1)));
    },
  };
})();
