'use strict';
// Color literals in CL++ files, for the editor's color swatches and picker.
// CL++ has no color type: colors are written as text, usually in strings,
// in the CSS forms #RGB, #RGBA, #RRGGBB, #RRGGBBAA, rgb(), rgba(), hsl() and
// hsla(). No VS Code API here, so the module can be tested on its own.

const HEX = /(^|[^\w&#])#([0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3,4})(?![\w])/g;
const FUNC = /\b(rgba?|hsla?)\(\s*([^()]*?)\s*\)/gi;

const clamp = (v, lo, hi) => Math.min(hi, Math.max(lo, v));

/** `50%` -> 0.5 of `scale`, `128` -> 128; NaN when it is not a number. */
function amount(text, scale) {
  const t = text.trim().toLowerCase();
  if (t.endsWith('%')) return (parseFloat(t) / 100) * scale;
  if (!/^[-+]?(\d+\.?\d*|\.\d+)(e[-+]?\d+)?(deg)?$/.test(t)) return NaN;
  return parseFloat(t);
}

/** Splits `255, 0, 0, 0.5` or `255 0 0 / 50%` into its parts. */
function parts(args) {
  const [main, slash] = args.split('/');
  const list = main.split(/[\s,]+/).filter(Boolean);
  if (slash !== undefined) list.push(slash.trim());
  return list;
}

function hslToRgb(h, s, l) {
  h = (((h % 360) + 360) % 360) / 360;
  if (s === 0) return [l, l, l];
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const channel = (t) => {
    if (t < 0) t += 1;
    if (t > 1) t -= 1;
    if (t < 1 / 6) return p + (q - p) * 6 * t;
    if (t < 1 / 2) return q;
    if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
    return p;
  };
  return [channel(h + 1 / 3), channel(h), channel(h - 1 / 3)];
}

function rgbToHsl(r, g, b) {
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h;
  if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
  else if (max === g) h = (b - r) / d + 2;
  else h = (r - g) / d + 4;
  return [h * 60, s, l];
}

/** Parses one color literal; null when it is not a valid color. */
function parseColor(text) {
  const t = text.trim();
  if (t.startsWith('#')) {
    let hex = t.slice(1);
    if (!/^([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(hex)) return null;
    if (hex.length <= 4) hex = hex.split('').map((c) => c + c).join('');
    const byte = (i) => parseInt(hex.slice(i, i + 2), 16) / 255;
    return { red: byte(0), green: byte(2), blue: byte(4), alpha: hex.length === 8 ? byte(6) : 1, format: 'hex' };
  }
  const m = /^(rgba?|hsla?)\(\s*([^()]*?)\s*\)$/i.exec(t);
  if (!m) return null;
  const kind = m[1].toLowerCase();
  const p = parts(m[2]);
  if (p.length < 3 || p.length > 4) return null;
  const alpha = p.length === 4 ? amount(p[3], 1) : 1;
  if (Number.isNaN(alpha)) return null;
  let rgb;
  if (kind.startsWith('rgb')) {
    rgb = p.slice(0, 3).map((v) => amount(v, 255) / 255);
  } else {
    const h = amount(p[0], 360);
    const s = amount(p[1].endsWith('%') ? p[1] : p[1] + '%', 1);
    const l = amount(p[2].endsWith('%') ? p[2] : p[2] + '%', 1);
    if ([h, s, l].some(Number.isNaN)) return null;
    rgb = hslToRgb(h, clamp(s, 0, 1), clamp(l, 0, 1));
  }
  if (rgb.some(Number.isNaN)) return null;
  const [red, green, blue] = rgb.map((v) => clamp(v, 0, 1));
  return { red, green, blue, alpha: clamp(alpha, 0, 1), format: kind };
}

/** Every color literal in `text`: [{ start, end, color }] with offsets. */
function findColors(text) {
  const found = [];
  let m;
  HEX.lastIndex = 0;
  while ((m = HEX.exec(text))) {
    const start = m.index + m[1].length;
    const literal = '#' + m[2];
    const color = parseColor(literal);
    if (color) found.push({ start, end: start + literal.length, color });
  }
  FUNC.lastIndex = 0;
  while ((m = FUNC.exec(text))) {
    const color = parseColor(m[0]);
    if (color) found.push({ start: m.index, end: m.index + m[0].length, color });
  }
  return found.sort((a, b) => a.start - b.start);
}

const round = (v, digits) => {
  const f = 10 ** digits;
  return String(Math.round(v * f) / f);
};

/** Ways to write `color`, the format of `original` (if any) first. */
function presentations(color, original) {
  const { red, green, blue } = color;
  const alpha = color.alpha === undefined ? 1 : color.alpha;
  const opaque = alpha >= 0.999;
  const to255 = (v) => Math.round(clamp(v, 0, 1) * 255);
  const hexByte = (v) => to255(v).toString(16).padStart(2, '0');
  const parsed = original ? parseColor(original) : null;
  const upper = original ? /[A-F]/.test(original) && !/[a-f]/.test(original) : true;

  let hex = '#' + hexByte(red) + hexByte(green) + hexByte(blue) + (opaque ? '' : hexByte(alpha));
  if (upper) hex = hex.toUpperCase();
  const a = round(alpha, 2);
  const rgb = opaque ? `rgb(${to255(red)}, ${to255(green)}, ${to255(blue)})` : `rgba(${to255(red)}, ${to255(green)}, ${to255(blue)}, ${a})`;
  const rgba = `rgba(${to255(red)}, ${to255(green)}, ${to255(blue)}, ${a})`;
  const [h, s, l] = rgbToHsl(red, green, blue);
  const hslBody = `${Math.round(h)}, ${Math.round(s * 100)}%, ${Math.round(l * 100)}%`;
  const hsl = opaque ? `hsl(${hslBody})` : `hsla(${hslBody}, ${a})`;
  const hsla = `hsla(${hslBody}, ${a})`;

  const byFormat = { hex, rgb, rgba, hsl, hsla };
  const order = ['hex', 'rgb', 'hsl'];
  const first = parsed ? parsed.format : 'hex';
  const labels = [byFormat[first], ...order.map((f) => byFormat[f])];
  return labels.filter((v, i) => labels.indexOf(v) === i);
}

module.exports = { findColors, parseColor, presentations };
