// Turns what the person does on the card into orders for Glass. Anything else is ignored.
const NAMED = { Enter: 'return', Backspace: 'backspace', Tab: 'tab', Escape: 'escape', Delete: 'forwarddelete', ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down', Home: 'home', End: 'end', PageUp: 'pageup', PageDown: 'pagedown', ' ': 'space' };
const num = (v, max) => (Number.isFinite(v) ? Math.min(Math.max(v, 0), max) : null);

export function toOrder(m) {
  if (!m || typeof m !== 'object') return null;
  if (['click', 'scroll', 'move', 'down', 'up'].includes(m.t)) {
    const x = num(m.x, 1), y = num(m.y, 1); if (x === null || y === null) return null;
    if (m.t === 'click') return { do: 'click', x, y, right: m.button === 'right', double: m.clicks === 2 };
    if (m.t === 'move') return { do: 'move', x, y };
    if (m.t !== 'scroll') return { do: m.t, x, y, right: m.button === 'right' };
    const d = (v) => (Number.isFinite(v) ? Math.round(Math.max(-2000, Math.min(2000, v))) : 0);
    return { do: 'scroll', x, y, dx: d(m.dx), dy: d(m.dy) };
  }
  if (m.t === 'text') return typeof m.text === 'string' && m.text && m.text.length <= 500 ? { do: 'text', text: m.text } : null;
  if (m.t === 'key') {
    const key = NAMED[m.key] ?? (/^([a-z0-9\-=,./;'[\]\\`]|F([1-9]|1[0-2]))$/i.test(m.key ?? '') ? m.key.toLowerCase() : null); if (!key) return null;
    return { do: 'keys', keys: [m.cmd && 'cmd', m.ctrl && 'ctrl', m.alt && 'alt', m.shift && 'shift', key].filter(Boolean).join('+') };
  }
  return null;
}

/** The same order as a `glass mcp` tool call, for a Glass without live video. */
export function toCall(o, size) {
  if (!o || !size) return null;
  const at = { x: Math.round(o.x * (size.width - 1)), y: Math.round(o.y * (size.height - 1)) };
  switch (o.do) {
    case 'click': return ['click', { ...at, button: o.right ? 'right' : 'left', clicks: o.double ? 2 : 1 }];
    case 'scroll': return ['scroll', { ...at, dx: o.dx, dy: o.dy }];
    case 'text': return ['type_text', { text: o.text }];
    case 'keys': return ['press_keys', { keys: o.keys }];
  }
  return null;
}
