// A call with Claude, for phones: Glass opens to the live screen with the conversation under
// it, and talking or typing to Claude is the main thing. It's a layout over what's already
// here: the messages, questions and answers are the Claude chat's (chats.js), the cards of
// `glass mcp` are the agent's (agent.js), and the picture is the viewer's own. Taking over
// goes back to the full viewer with Claude paused.
//
// Owner only, like the chat. A chat started here asks before acting unless this person picks
// Auto on this screen, whatever the chat panel is set to; a call never sends to one with full
// access without taking that away first.

import { createSpeechInput } from './speech-input.js';

const STYLE = 'claude-call.css';
/** Where this tab left the call: 'full' (the whole viewer) or 'away' (taken over). */
const PLACE_KEY = 'glass.claudeCall';
/** What Claude may do without asking, until chosen otherwise here. */
const DEFAULT_MODE = 'default';
const MODES = [['default', 'Asks first'], ['auto', 'Auto']];
/** Modes a chat may have from the full viewer: said, not offered. */
const OTHER_MODES = { acceptEdits: 'Accepts edits', plan: 'Plans only', bypassPermissions: 'Full access' };
/** Goes to Claude with each message of a call, and isn't shown: a call is quick back and forth. */
const BRIEF = '[Sent from Glass’s call screen on a phone. Reply in one or two short, plain sentences, without headings or lists, unless asked for more. Skip narrating routine steps. Always say if something failed, or needs a decision.]';
const BRIEF_SHOWN = /\n\n\[Sent from Glass’s call screen [^\]]*\]$/;
/** The visible area shrinks at least this much when an on-screen keyboard is up. */
const KEYBOARD_MIN_PX = 120;

const $ = (id) => document.getElementById(id);
/** A message as the person wrote it, without what a call adds. */
export const asWritten = (text) => text.replace(BRIEF_SHOWN, '');
const icon = (path) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${path}</svg>`;
const ICONS = {
  mic: icon('<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3"/>'),
  keyboard: icon('<rect x="2" y="6" width="20" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>'),
};
function button(id, label, svg = '') {
  const b = document.createElement('button');
  b.type = 'button';
  b.id = id;
  b.innerHTML = svg;
  const text = document.createElement('span');
  text.textContent = label;
  b.append(text);
  return b;
}
const setLabel = (b, label) => { b.querySelector('span').textContent = label; };

/**
 * @param prefs         the chat panel's, for this machine (`get()`, `set(patch)`)
 * @param chats         the chat panel, once it exists
 * @param keyboard      brings up the keyboard for the computer (inside a tap)
 * @param wholePicture  undoes any zoom: it was for the picture's other size
 * @param opensItself   whether this page may open to the call (not one opened for something else)
 */
export function createClaudeCall({ control, prefs, chats, keyboard, wholePicture, toast, log = () => {}, opensItself = true, session = globalThis.sessionStorage }) {
  const panel = $('chats');
  const form = $('chats-compose');
  const input = form.querySelector('textarea');
  const asks = $('agent-asks');
  const dock = asks.parentElement;

  let available = false; // the owner's phone, on a computer that has chats
  let ready = false; // Claude Code is there and signed in
  let active = false; // the call is what's showing
  let settled = false; // it has opened, or this person went elsewhere: it doesn't open by itself again
  let list = [];
  let status = { paused: false, stopped: false };
  let place = read();
  let deaf = 0; // times in a row that listening came to nothing

  function read() {
    try { return session.getItem(PLACE_KEY); } catch { return null; }
  }
  function setPlace(v) {
    place = v;
    try { v ? session.setItem(PLACE_KEY, v) : session.removeItem(PLACE_KEY); } catch {}
  }

  // ---- What's added to the page ----

  const css = document.createElement('link');
  css.rel = 'stylesheet';
  css.href = STYLE;
  document.head.append(css);

  const top = document.createElement('div');
  top.id = 'cc-top';
  const name = document.createElement('span');
  name.id = 'cc-name';
  const full = button('cc-full', 'Full Glass');
  top.append(name, full);

  const note = button('cc-note', '');
  note.className = 'hidden';
  note.setAttribute('role', 'status');
  const controls = document.createElement('div');
  controls.id = 'cc-controls';
  const takeOver = button('cc-take-over', 'Take over');
  const history = button('cc-history', 'See everything so far');
  controls.append(takeOver);
  // In place of Send until there's something to send.
  const mic = button('cc-mic', 'Talk', ICONS.mic);
  form.before(note, history, controls);
  form.append(mic);

  const modeSelect = document.createElement('select');
  modeSelect.id = 'cc-mode';
  modeSelect.setAttribute('aria-label', 'When Claude asks');
  modeSelect.title = 'Asks first: before it acts. Auto: only when a step is risky.';
  // Stop is beside Take over in the call, and in the panel's header otherwise.
  const stop = $('chats-stop').parentElement;
  const stopPlace = stop.nextElementSibling;
  stop.before(modeSelect);

  // Over the full viewer: the way back.
  const back = document.createElement('div');
  back.id = 'cc-back';
  back.className = 'glass hidden';
  const keys = button('cc-keyboard', 'Keyboard', ICONS.keyboard);
  const ret = button('cc-return', 'Talk to Claude');
  back.append(keys, ret);
  document.body.append(top, back);

  // ---- The call and the full viewer ----

  const current = () => list.find((c) => c.id === chats().current);
  const busy = (c) => c.state === 'working' || c.state === 'asking';

  const mode = () => (MODES.some(([v]) => v === prefs.get().callMode) ? prefs.get().callMode : DEFAULT_MODE);
  modeSelect.addEventListener('change', () => {
    prefs.set({ callMode: modeSelect.value });
    const c = current();
    if (c) control({ t: 'chats', op: 'configure', id: c.id, mode: modeSelect.value });
  });

  function render() {
    // The chat's own, which it may have from elsewhere; else what a new one gets.
    const now = current()?.mode ?? mode();
    // Only when it changes: it may be open under a thumb.
    if (modeSelect.value !== now || modeSelect.options.length !== MODES.length + (now in OTHER_MODES)) {
      modeSelect.replaceChildren(...MODES.map(([v, label]) => new Option(label, v)));
      if (now in OTHER_MODES) modeSelect.append(new Option(OTHER_MODES[now], now));
      modeSelect.value = now;
    }
    document.body.classList.toggle('claude-call', active);
    back.classList.toggle('hidden', active || !available || !ready);
    keys.classList.toggle('hidden', place !== 'away');
    setLabel(ret, place === 'away' ? 'Hand back to Claude' : 'Talk to Claude');
    setLabel(takeOver, status.paused ? 'Hand back' : 'Take over');

    // Another chat that wants something comes first: its card isn't on this screen.
    const others = list.filter((c) => c.id !== chats().current);
    const other = others.find((c) => c.state === 'asking') ?? (chats().current != null && others.find(busy));
    const text = other
      ? other.state === 'asking' ? `Another chat needs your answer: ${other.title}` : `Also working: ${other.title}`
      : status.stopped ? 'Stopped. Claude can use the screen again when you send a message.'
        : status.paused ? 'Claude is paused. It can use the screen again when you hand back.'
          : '';
    setLabel(note, text);
    note.classList.toggle('hidden', !text);
    note.disabled = !other;
    note.onclick = other ? () => chats().openChat(other.id) : null;
  }

  function enter() {
    if (active || !available) return;
    active = settled = true;
    setPlace(null);
    // The agent's questions sit with the conversation, not over the picture.
    note.before(asks);
    controls.append(stop);
    showHistory(false);
    chats().open(false);
    if (chats().current == null) chats().reopen();
    fit();
    render();
    wholePicture();
    log('info', 'claude call: open');
  }

  function leave(to) {
    if (!active) return;
    speech.cancel();
    showListening(false);
    input.blur();
    chats().close();
    active = false;
    setPlace(to);
    dock.append(asks);
    stopPlace.before(stop);
    render();
    wholePicture();
    log('info', `claude call: ${to ?? 'closed'}`);
  }

  function handBack() {
    control({ t: 'agent', op: 'resume' });
    if (!active) enter();
  }
  full.addEventListener('click', () => leave('full'));
  takeOver.addEventListener('click', () => {
    if (status.paused) {
      handBack();
      return;
    }
    control({ t: 'agent', op: 'pause' });
    leave('away');
  });
  ret.addEventListener('click', () => (place === 'away' ? handBack() : enter()));
  keys.addEventListener('click', () => keyboard());

  function showHistory(on) {
    document.body.classList.toggle('cc-history', on);
    setLabel(history, on ? 'Back to the latest' : 'See everything so far');
    history.setAttribute('aria-pressed', String(on));
    const body = $('chats-body');
    body.scrollTop = body.scrollHeight;
  }
  history.addEventListener('click', () => showHistory(!document.body.classList.contains('cc-history')));

  // Stop ends the turn (chats.js), and keeps Claude's hands off the screen until you say more.
  $('chats-stop').addEventListener('click', () => {
    if (active) control({ t: 'agent', op: 'stop' });
  });
  // Before chats.js sends it.
  panel.addEventListener('submit', () => {
    if (!active || !input.value.trim()) return;
    if (status.stopped) control({ t: 'agent', op: 'allow' });
    const c = current();
    if (c?.mode === 'bypassPermissions') control({ t: 'chats', op: 'configure', id: c.id, mode: mode() });
    showHistory(false);
    deaf = 0;
    showListening(speech.listening);
  }, { capture: true });
  // Which button, for the log: it's how a screen that stops answering is told from one nobody touched.
  addEventListener('click', (e) => {
    const id = active && e.target.closest?.('button')?.id;
    if (id) log('info', 'claude call: tap', { id });
  }, { capture: true });

  // ---- Talking ----

  const speech = createSpeechInput({
    onText: setText,
    onEnd({ text, failed }) {
      showListening(false);
      if (text) {
        deaf = 0;
        setText(text);
        if (!input.disabled) form.requestSubmit();
        return;
      }
      deaf = failed === 'blocked' ? 2 : deaf + 1;
      toast({
        text: deaf > 1
          ? 'Voice isn’t working right now. Type, or use your keyboard’s microphone.'
          : 'I didn’t hear anything. Try again, or type instead.',
      });
      showListening(false);
    },
    onStep: (what, data) => log('info', `claude call: mic ${what}`, data),
  });
  const canListen = () => speech.available && deaf < 2;

  function setText(text) {
    input.value = text;
    input.dispatchEvent(new Event('input'));
  }
  function showListening(on) {
    mic.classList.toggle('listening', on);
    mic.setAttribute('aria-pressed', String(on));
    const label = on ? 'Listening' : canListen() ? 'Talk' : 'Type';
    if (mic.textContent === label) return;
    mic.querySelector('svg').outerHTML = label === 'Type' ? ICONS.keyboard : ICONS.mic;
    setLabel(mic, label);
  }
  mic.addEventListener('click', () => {
    if (speech.listening) {
      speech.stop();
    } else if (input.disabled) {
      // It can't be typed in either: say so, rather than nothing.
      toast({ text: 'Claude is still starting on this computer. Try again in a moment.' });
    } else if (canListen()) {
      input.blur();
      setText('');
      speech.start();
      showListening(speech.listening);
    } else {
      // A phone brings its keyboard up only for a field focused in the tap itself.
      input.focus({ preventScroll: true });
    }
  });
  // Tapping the words stops listening, to put them right before sending.
  input.addEventListener('focus', () => {
    if (!speech.listening) return;
    speech.cancel();
    showListening(false);
  });
  showListening(false);
  // Back from elsewhere, maybe from allowing the microphone: worth another try.
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) return;
    deaf = 0;
    showListening(speech.listening);
    fit();
  });

  // ---- Room for the on-screen keyboard ----

  const vv = globalThis.visualViewport;
  let fitted; // the size it was last laid out for
  /** iOS draws its keyboard over the page: what's left of it is where the call goes. */
  function fit() {
    if (!active) return;
    // With nothing to type in there's no keyboard, though iOS may go on saying the page is
    // shifted or short: then the call would sit away from where taps land.
    const typing = document.activeElement?.matches('input, textarea, select');
    if (!typing && scrollY) scrollTo(0, 0);
    const height = typing ? vv?.height ?? innerHeight : innerHeight;
    const style = document.documentElement.style;
    style.setProperty('--cc-y', `${typing ? vv?.offsetTop ?? 0 : 0}px`);
    style.setProperty('--cc-h', `${height}px`);
    document.body.classList.toggle('cc-typing', document.activeElement === input && height < document.documentElement.clientHeight - KEYBOARD_MIN_PX);
    const size = `${innerWidth}×${height}`;
    if (size !== fitted) wholePicture();
    fitted = size;
  }
  vv?.addEventListener('resize', fit);
  vv?.addEventListener('scroll', fit);
  addEventListener('resize', fit);
  // As the keyboard goes, and once it's gone.
  panel.addEventListener('focusout', () => [50, 500].forEach((ms) => setTimeout(fit, ms)));

  return {
    /** What's sent for `text`: in a call, asking for a short answer (commands go as they are). */
    outgoing: (text) => (active && !text.startsWith('/') ? `${text}\n\n${BRIEF}` : text),
    /** The chat panel's preferences, as a call has them: its own chat, and its own permissions. */
    prefs: {
      get() {
        const p = prefs.get();
        return active ? { ...p, open: true, provider: 'claude', mode: mode(), chat: p.callChat } : p;
      },
      set(patch) {
        if (!active) {
          prefs.set(patch);
          return;
        }
        const { open, provider, mode: _, chat, ...rest } = patch;
        prefs.set('chat' in patch ? { ...rest, callChat: chat } : rest);
      },
    },
    /** A new session, maybe on another computer; before the chat panel starts over. */
    welcome({ can, computer }) {
      available = can;
      list = [];
      name.textContent = computer ?? '';
      ready = can && prefs.get().callReady === true;
      if (!available) leave(null);
      // Claude was ready here last time: no need to wait to hear it again.
      else if (ready && !settled && !place && opensItself) enter();
      render();
    },
    /** After the chat panel has had it. */
    onChats(msg) {
      if (!available) return;
      if (msg.op === 'list') {
        list = msg.chats;
      } else if (msg.op === 'providers') {
        const p = msg.providers.find((q) => q.id === 'claude');
        ready = Boolean(p?.installed && p.signedIn);
        prefs.set({ callReady: ready || undefined });
        if (ready && !settled && !place && opensItself) {
          enter();
        } else if (!ready && active && chats().current == null) {
          leave(null);
          toast({ text: 'Claude Code isn’t signed in on this computer. The Coding agent button has the details.' });
        }
      }
      render();
    },
    onAgent(msg) {
      if (msg.t !== 'agentStatus') return;
      status = msg.status;
      render();
    },
  };
}
