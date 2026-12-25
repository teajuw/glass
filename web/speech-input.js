// One spoken message, as text. This one uses the browser's own speech recognition, which may
// send the sound to the browser's maker (Apple, Google) to be written down. Whatever replaces
// it (speech recognized on the computer, say) only has to keep to `createSpeechInput`.

/** Nothing heard for this long: it isn't working here (some browsers never say so). */
const SILENT_MS = 8000;

/**
 * @param onText   what's been said so far, while it's still being said
 * @param onEnd    it's over: { text } to use, or { text: '', failed } when nothing came of it
 *                 (`failed`: 'blocked' when the browser won't, else 'nothing')
 */
export function createSpeechInput({ onText, onEnd }) {
  const Recognition = globalThis.SpeechRecognition ?? globalThis.webkitSpeechRecognition;
  let run; // the one under way

  function finish(mine, result) {
    if (run !== mine) return;
    clearTimeout(mine.timer);
    run = undefined;
    try { mine.recognition.abort(); } catch {}
    onEnd(result);
  }

  return {
    available: Boolean(Recognition),
    get listening() { return Boolean(run); },
    start() {
      if (run || !Recognition) return;
      const recognition = new Recognition();
      const mine = (run = { recognition, text: '', error: undefined, timer: undefined });
      const wait = () => {
        clearTimeout(mine.timer);
        mine.timer = setTimeout(() => finish(mine, mine.text ? { text: mine.text } : { text: '', failed: 'nothing' }), SILENT_MS);
      };
      recognition.lang = navigator.language || 'en-US';
      recognition.interimResults = true;
      recognition.continuous = false;
      recognition.onresult = (e) => {
        if (run !== mine) return;
        mine.text = [...e.results].map((r) => r[0].transcript).join('').trim();
        onText(mine.text);
        wait();
      };
      recognition.onerror = (e) => { mine.error = e.error; };
      recognition.onend = () => finish(mine, mine.text
        ? { text: mine.text }
        : { text: '', failed: /not-allowed|audio-capture/.test(mine.error ?? '') ? 'blocked' : 'nothing' });
      wait();
      try {
        recognition.start();
      } catch {
        finish(mine, { text: '', failed: 'blocked' });
      }
    },
    /** Done talking: what was said comes through `onEnd`. */
    stop() {
      try { run?.recognition.stop(); } catch {}
    },
    /** Never mind: nothing comes of it. */
    cancel() {
      if (!run) return;
      const { recognition, timer } = run;
      clearTimeout(timer);
      run = undefined;
      try { recognition.abort(); } catch {}
    },
  };
}
