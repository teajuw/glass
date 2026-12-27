// Turns what the person does on the card into Glass tool calls. Anything else is ignored.
const NAMED = { Enter: 'return', Backspace: 'backspace', Tab: 'tab', Escape: 'escape', Delete: 'delete', ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down', Home: 'home', End: 'end', PageUp: 'pageup', PageDown: 'pagedown', ' ': 'space' };
const num = (v, max) => (Number.isFinite(v) ? Math.min(Math.max(v, 0), max) : null);

export function toCall(m, size) {
  if (!m || typeof m !== 'object' || !size) return null;
  if (m.t === 'click' || m.t === 'scroll') {
    const x = num(m.x, 1), y = num(m.y, 1); if (x === null || y === null) return null;
    const at = { x: Math.round(x * (size.width - 1)), y: Math.round(y * (size.height - 1)) };
    if (m.t === 'click') return ['click', { ...at, button: m.button === 'right' ? 'right' : 'left', clicks: m.clicks === 2 ? 2 : 1 }];
    const d = (v) => (Number.isFinite(v) ? Math.round(Math.max(-2000, Math.min(2000, v))) : 0);
    return ['scroll', { ...at, dx: d(m.dx), dy: d(m.dy) }];
  }
  if (m.t === 'text') return typeof m.text === 'string' && m.text && m.text.length <= 500 ? ['type_text', { text: m.text }] : null;
  if (m.t === 'key') {
    const key = NAMED[m.key] ?? (/^[a-z0-9]$/i.test(m.key ?? '') ? m.key.toLowerCase() : null); if (!key) return null;
    return ['press_keys', { keys: [m.cmd && 'cmd', m.ctrl && 'ctrl', m.alt && 'alt', m.shift && 'shift', key].filter(Boolean).join('+') }];
  }
  return null;
}
