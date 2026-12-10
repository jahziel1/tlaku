/** Arranque de `/diag.html`: página de diagnóstico de la tablet, aparte de la app (no carga React ni `src/i18n`). */
import './diag.css';
import { browserEnvSource } from './diagCore';
import { pickLang, text } from './diagText';
import { mountDiag } from './diagView';

const root = document.getElementById('app');
if (root) {
  const lang = pickLang(navigator.language);
  document.documentElement.lang = lang;
  document.title = text(lang, 'title');
  mountDiag(root, {
    lang,
    envSource: browserEnvSource,
    openSocket: (url) => new WebSocket(url),
  });
}
