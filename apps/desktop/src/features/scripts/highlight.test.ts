import { describe, expect, it } from 'vitest';
import { tokenize, type TokenKind } from './highlight';

const kinds = (src: string, kind: TokenKind) => tokenize(src).filter((t) => t.kind === kind).map((t) => t.text);

describe('resaltado del editor', () => {
  it('une los tokens y devuelve exactamente el código', () => {
    const src = "// uno\ntlaku.script({ name: 'a', run(p) { const x = 1.5e3 + .25; return `t${x}`; /* fin */ } });\n";
    expect(tokenize(src).map((t) => t.text).join('')).toBe(src);
    expect(tokenize('').length).toBe(0);
  });

  it('marca palabras clave, cadenas, números y comentarios', () => {
    const src = "const n = 12; // doce\nif (true) return 'hola' + \"mundo\"; /* otro\ncomentario */ let z = 0x1F;";
    expect(kinds(src, 'keyword')).toEqual(['const', 'if', 'true', 'return', 'let']);
    expect(kinds(src, 'string')).toEqual(["'hola'", '"mundo"']);
    expect(kinds(src, 'number')).toEqual(['12', '0x1F']);
    expect(kinds(src, 'comment')).toEqual(['// doce', '/* otro\ncomentario */']);
  });

  it('una palabra clave dentro de otra palabra o tras un punto no se marca', () => {
    expect(kinds('constante.return = formato; ifx()', 'keyword')).toEqual([]);
  });

  it('una cadena sin cerrar llega hasta el fin de la línea y la siguiente se resalta aparte', () => {
    const t = tokenize("let a = 'sin cerrar\nlet b = 2;");
    expect(t.filter((x) => x.kind === 'string').map((x) => x.text)).toEqual(["'sin cerrar"]);
    expect(t.filter((x) => x.kind === 'keyword').map((x) => x.text)).toEqual(['let', 'let']);
  });

  it('una plantilla puede abarcar varias líneas y un escape no cierra la cadena', () => {
    expect(kinds('`a\nb`', 'string')).toEqual(['`a\nb`']);
    expect(kinds("'it\\'s' 3", 'string')).toEqual(["'it\\'s'"]);
  });

  it('un código largo se recorre sin problema', () => {
    const src = "const x = 'a'; // c\n".repeat(3000);
    expect(tokenize(src).map((t) => t.text).join('')).toBe(src);
  });
});
