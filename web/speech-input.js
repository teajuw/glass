// One spoken message, as text. This one uses the browser's own speech recognition, which may
// send the sound to the browser's maker (Apple, Google) to be written down. Whatever replaces
// it (speech recognized on the computer, say) only has to keep to `createSpeechInput`.

/** Nothing heard for this long once listening: it isn't working here (some browsers never say so). */
const SILENT_MS = 8000;
/** Not listening yet: the first time, the phone may be asking to allow the microphone. */
const START_MS = 60_000;
/** After `stop`, how long the last words may take. */
const STOP_MS = 1500;

/**
 * @param onText   what's been said so far, while it's still being said
 * @param onEnd    it's over: { text } to use, or { text: '', failed } when nothing came of it
 *                 (`failed`: 'blocked' when the browser won't, else 'nothing')
 * @param onStep   for the log: 'start', 'listening', 'words', 'error', 'stop' or 'end', and
 *                 details; never what was said
 */
export function createSpeechInput({ onText, onEnd, onStep = () => {} }) {
  const Recognition = globalThis.SpeechRecognition ?? globalThis.webkitSpeechRecognition;
  let run; // the one under way

  const step = (mine, what, data) => onStep(what, { ...data, ms: Math.round(performance.now() - mine.at) });

  function finish(mine, result) {
    if (run !== mine) return;
    clearTimeout(mine.timer);
    run = undefined;
    try { mine.recognition.abort(); } catch {}
    step(mine, 'end', { heard: Boolean(result.text), listened: mine.started, failed: result.failed });
    onEnd(result);
  }

  return {
    available: Boolean(Recognition),
    get listening() { return Boolean(run); },
    start() {
      if (run || !Recognition) return;
      const recognition = new Recognition();
      const mine = (run = { recognition, text: '', error: undefined, timer: undefined, started: false, at: performance.now() });
      const wait = (ms) => {
        clearTimeout(mine.timer);
        mine.timer = setTimeout(() => finish(mine, mine.text ? { text: mine.text } : { text: '', failed: 'nothing' }), ms);
      };
      mine.wait = wait;
      const started = () => {
        if (run !== mine || mine.started) return;
        mine.started = true;
        step(mine, 'listening');
        wait(SILENT_MS);
      };
      recognition.onstart = recognition.onaudiostart = started;
      recognition.lang = navigator.language || 'en-US';
      recognition.interimResults = true;
      recognition.continuous = false;
      recognition.onresult = (e) => {
        if (run !== mine) return;
        started();
        if (!mine.text) step(mine, 'words');
        mine.text = [...e.results].map((r) => r[0].transcript).join('').trim();
        onText(mine.text);
        wait(mine.stopping ? STOP_MS : SILENT_MS);
      };
      recognition.onerror = (e) => {
        mine.error = e.error;
        if (run === mine) step(mine, 'error', { error: e.error });
      };
      recognition.onend = () => finish(mine, mine.text
        ? { text: mine.text }
        : { text: '', failed: /not-allowed|audio-capture/.test(mine.error ?? '') ? 'blocked' : 'nothing' });
      step(mine, 'start');
      wait(START_MS);
      try {
        recognition.start();
      } catch {
        finish(mine, { text: '', failed: 'blocked' });
      }
    },
    /** Done talking: what was said comes through `onEnd`, soon, whatever the browser does. */
    stop() {
      const mine = run;
      if (!mine) return;
      step(mine, 'stop');
      if (!mine.started || mine.stopping) {
        finish(mine, mine.text ? { text: mine.text } : { text: '', failed: 'nothing' });
        return;
      }
      mine.stopping = true;
      mine.wait(STOP_MS);
      try { mine.recognition.stop(); } catch {}
    },
    /** Never mind: nothing comes of it. */
    cancel() {
      if (!run) return;
      const { recognition, timer } = run;
      clearTimeout(timer);
      step(run, 'end', { cancelled: true });
      run = undefined;
      try { recognition.abort(); } catch {}
    },
  };
}
