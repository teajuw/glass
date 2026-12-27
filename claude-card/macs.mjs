// Which Mac is meant. One default, for the picture and for everything Claude does.

/** The default from the extension's settings: empty, or left unfilled by the app, is this computer. */
export const setting = (v) => (!v || /^\$\{.*\}$/.test(v.trim()) ? undefined : named(v));

/** A Mac by name; `undefined` is this computer. */
export function named(v) {
  const name = String(v).trim();
  return !name || /^(this|my) (computer|mac|laptop)$/i.test(name) ? undefined : name;
}

const short = (name) => (name ?? '').toLowerCase().split('.')[0];
export const same = (a, b) => short(a) === short(b);
export const title = (name) => name ?? 'This Mac';

// Glass's tools Claude gets here. Left out: finding and linking computers (this has its own,
// and new ones are the person's to add), and links that let other devices in.
const LEFT_OUT = new Set(['list_machines', 'connect', 'app_link']);
const LOOKS = new Set(['screenshot', 'list_displays', 'list_apps', 'snapshot', 'wait_for_change', 'record', 'check_answer', 'request_help', 'confirm']);
export const offered = (name) => !LEFT_OUT.has(name);
export const looks = (name) => LOOKS.has(name);
