/**
 * Resaltado mínimo de JavaScript para el editor de scripts (sin CodeMirror): palabras clave, cadenas, comentarios y
 * números. Es un recorrido de una pasada, no un analizador: no distingue una expresión regular de una división ni
 * entiende `${}` dentro de una plantilla (toda la plantilla va como cadena). Lo que no reconoce queda como texto
 * normal. El texto de los tokens, unido, es siempre el código original.
 */
export type TokenKind = 'keyword' | 'string' | 'comment' | 'number' | 'plain';

export interface Token {
  kind: TokenKind;
  text: string;
}

const KEYWORDS = new Set([
  'async', 'await', 'break', 'case', 'catch', 'class', 'const', 'continue', 'default', 'delete', 'do', 'else', 'false',
  'finally', 'for', 'function', 'if', 'in', 'instanceof', 'let', 'new', 'null', 'of', 'return', 'switch', 'this', 'throw',
  'true', 'try', 'typeof', 'undefined', 'var', 'void', 'while', 'yield',
]);

const NUMBER = /^(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|(?:\d[\d_]*\.?\d*|\.\d[\d_]*)(?:[eE][+-]?\d+)?)/;
const WORD = /^[A-Za-z_$][\w$]*/;

/** Hasta dónde llega una cadena que abre `quote` en `from` (incluye la comilla de cierre; si no cierra, hasta el fin de línea o del texto). */
function stringEnd(src: string, from: number): number {
  const quote = src[from]!;
  let i = from + 1;
  while (i < src.length) {
    const c = src[i]!;
    if (c === '\\') i += 2;
    else if (c === quote) return i + 1;
    else if (c === '\n' && quote !== '`') return i;
    else i++;
  }
  return src.length;
}

export function tokenize(src: string): Token[] {
  const out: Token[] = [];
  const push = (kind: TokenKind, text: string) => {
    if (text === '') return;
    const last = out[out.length - 1];
    if (last && last.kind === kind && kind === 'plain') last.text += text;
    else out.push({ kind, text });
  };
  let i = 0;
  while (i < src.length) {
    const c = src[i]!;
    const rest = src.slice(i, i + 64);
    if (c === '/' && src[i + 1] === '/') {
      const end = src.indexOf('\n', i);
      const to = end < 0 ? src.length : end;
      push('comment', src.slice(i, to));
      i = to;
    } else if (c === '/' && src[i + 1] === '*') {
      const end = src.indexOf('*/', i + 2);
      const to = end < 0 ? src.length : end + 2;
      push('comment', src.slice(i, to));
      i = to;
    } else if (c === '"' || c === "'" || c === '`') {
      const to = Math.min(stringEnd(src, i), src.length);
      push('string', src.slice(i, to));
      i = to;
    } else if (/[\d]/.test(c) || (c === '.' && /\d/.test(src[i + 1] ?? ''))) {
      const m = NUMBER.exec(rest);
      const len = m ? m[0].length : 1;
      push('number', src.slice(i, i + len));
      i += len;
    } else if (/[A-Za-z_$]/.test(c)) {
      const word = WORD.exec(rest)?.[0] ?? c;
      // Una palabra más larga que la ventana: se completa buscando su final.
      let end = i + word.length;
      while (end < src.length && /[\w$]/.test(src[end]!)) end++;
      const full = src.slice(i, end);
      push(KEYWORDS.has(full) && src[i - 1] !== '.' ? 'keyword' : 'plain', full);
      i = end;
    } else {
      push('plain', c);
      i++;
    }
  }
  return out;
}
