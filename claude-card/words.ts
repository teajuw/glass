// What Claude just did, in the person's words.
const cut = (s: string, n = 80) => (s.length > n ? s.slice(0, n - 1) + '…' : s);
export function words(kind: string, detail = ''): string {
  switch (kind) {
    case 'screenshot': case 'snapshot': return 'Looked at the screen';
    case 'click': return 'Clicked';
    case 'double-click': return 'Double-clicked';
    case 'triple-click': return 'Selected a line';
    case 'right-click': return 'Right-clicked';
    case 'press': return cut(`Pressed ${detail}`);
    case 'fill': return cut(`Filled in ${detail}`);
    case 'move': return 'Moved the pointer';
    case 'drag': return 'Dragged';
    case 'scroll': return 'Scrolled';
    case 'type': return cut(`Typed ${detail}`);
    case 'key': return cut(`Pressed ${detail}`);
    case 'open': return cut(`Opened ${detail}`);
    case 'run_command': return cut(`Ran ${detail}`);
    case 'waiting': return 'Waiting while you use the Mac';
    default: return cut(`${kind} ${detail}`.trim());
  }
}
export const ago = (ms: number) => (ms < 4000 ? '' : ms < 60_000 ? `, ${Math.round(ms / 1000)} s ago` : `, ${Math.round(ms / 60_000)} min ago`);
