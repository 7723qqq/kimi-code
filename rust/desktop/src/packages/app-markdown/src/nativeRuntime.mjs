import { createShikiPrimitiveAsync, codeToTokensBase, isPlainLang } from '@shikijs/primitive';
import { createOnigurumaEngine } from '@shikijs/engine-oniguruma';
import wasm from '@shikijs/engine-oniguruma/wasm-inlined';
import { bundledLanguages, bundledLanguagesAlias } from 'shiki/langs';
import dark from '@shikijs/themes/github-dark';
import light from '@shikijs/themes/github-light';
import { tokenizeAnsiWithTheme } from 'kimi-ansi';

const post = value => window.ipc.postMessage(JSON.stringify(value));
const ready = createShikiPrimitiveAsync({ themes: [dark, light], langs: [], engine: createOnigurumaEngine(wasm) });
let pending = Promise.resolve();
window.kimiHighlight = request => {
  pending = pending.then(async () => {
    try {
      const highlighter = await ready;
      const requested = request.language || 'text';
      const language = isPlainLang(requested) || requested === 'ansi' || requested in bundledLanguages || requested in bundledLanguagesAlias ? requested : 'text';
      if (!isPlainLang(language) && language !== 'ansi' && !highlighter.getLoadedLanguages().includes(language)) {
        await highlighter.loadLanguage(bundledLanguages[language] || bundledLanguagesAlias[language]);
      }
      const tokens = language === 'ansi' ? tokenizeAnsiWithTheme(highlighter.setTheme(request.theme).theme, request.text, {}) : codeToTokensBase(highlighter, request.text, { lang: language, theme: request.theme });
      post({ id: request.id, tokens });
    } catch (error) {
      post({ id: request.id, error: error instanceof Error ? error.message : String(error) });
    }
  });
};
ready.then(() => post({ ready: true }), error => post({ failed: error instanceof Error ? error.message : String(error) }));
