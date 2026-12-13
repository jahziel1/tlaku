// Preludio de los scripts de Tlaku. Lo evalúa el motor (src/quickjs.rs) ANTES del código del usuario,
// en el mismo contexto. Es una función que recibe `native` (las dos funciones de Rust: `op` y `doc`)
// y devuelve las funciones internas que usa Rust. `native` solo vive en este cierre: el script no
// lo alcanza.
(function (native) {
  'use strict';

  const API = 1;

  // Error con un código que Rust traduce (los demás errores se muestran tal cual).
  function fail(code, message, data) {
    const e = new Error(message);
    e.code = code;
    if (data !== undefined) e.data = data;
    throw e;
  }

  // --- Sin código dinámico -------------------------------------------------------------
  // El motor necesita su propia evaluación para leer el script, así que `eval` y los constructores
  // de funciones existen por dentro. Aquí se cierran todos los caminos que un script podría usar:
  // la propiedad global y la propiedad `constructor` de los cuatro prototipos de función (normal,
  // async, generadora y async generadora). Sin esas referencias no hay forma de llegar a ellos.
  const denied = function () {
    throw new TypeError('Dynamic code (eval, Function) is disabled in Tlaku scripts.');
  };
  const seal = (proto) =>
    Object.defineProperty(proto, 'constructor', { value: denied, writable: false, configurable: false, enumerable: false });
  seal(Function.prototype);
  seal(Object.getPrototypeOf(async function () {}));
  seal(Object.getPrototypeOf(function* () {}));
  seal(Object.getPrototypeOf(async function* () {}));
  delete globalThis.eval;
  delete globalThis.Function;
  // `Promise` se carga solo porque el motor lo exige para la sintaxis `async`; aquí se quita y nunca
  // se ejecutan trabajos pendientes: nada es asíncrono.
  delete globalThis.Promise;
  // Superficie mínima: nada que programe trabajo (`queueMicrotask`), comparta memoria entre hilos
  // (no hay hilos) ni sea enteros de 64 bits (el contrato de operaciones usa números de JavaScript).
  for (const name of [
    'queueMicrotask',
    'SharedArrayBuffer',
    'Atomics',
    'BigInt',
    'BigInt64Array',
    'BigUint64Array',
    'AsyncDisposableStack',
  ]) {
    delete globalThis[name];
  }
  // Una vista previa debe poder repetirse idéntica: sin azar (hay `tlaku.rng`, con semilla) ni reloj.
  delete Math.random;

  const deepFreeze = (o) => {
    if (o !== null && (typeof o === 'object' || typeof o === 'function') && !Object.isFrozen(o)) {
      Object.freeze(o);
      for (const k of Object.keys(o)) deepFreeze(o[k]);
    }
    return o;
  };

  // --- tlaku.script --------------------------------------------------------------------
  let def = null;
  let calls = 0;
  function script(d) {
    calls += 1;
    if (calls > 1) fail('script_twice', 'tlaku.script was called more than once: a file defines a single script.');
    if (d === null || typeof d !== 'object') fail('bad_script', 'tlaku.script needs an object: { api, name, description, run }.');
    const api = d.api === undefined ? 1 : d.api;
    if (!Number.isInteger(api) || api < 1) fail('bad_script', '`api` must be a whole number from 1.');
    if (api > API) fail('api_too_new', 'This script needs API ' + api + ' and this Tlaku supports up to ' + API + '.', { api, max: API });
    if (typeof d.name !== 'string' || d.name.trim() === '' || d.name.length > 120) {
      fail('bad_script', '`name` must be a text of 1 to 120 characters.');
    }
    const description = d.description === undefined ? '' : d.description;
    if (typeof description !== 'string' || description.length > 400) fail('bad_script', '`description` must be a text of up to 400 characters.');
    if (typeof d.run !== 'function') fail('bad_script', '`run` must be a function: run(p) { ... }.');
    const optText = (field, max) => {
      const v = d[field];
      if (v === undefined || v === null) return undefined;
      if (typeof v !== 'string' || v.trim() === '' || v.length > max) fail('bad_script', '`' + field + '` must be a text of 1 to ' + max + ' characters.');
      return v;
    };
    const name_en = optText('name_en', 120);
    const description_en = optText('description_en', 400);
    // `params`: Rust valida la declaración aquí mismo (el error sale en la línea de `tlaku.script`).
    if (d.params !== undefined && d.params !== null) {
      if (typeof d.params !== 'object' || Array.isArray(d.params)) {
        fail('bad_script', '`params` must be an object: { name: { type, label, default } }.');
      }
      const entries = Object.keys(d.params).map((key) => {
        const p = d.params[key];
        if (p === null || typeof p !== 'object' || Array.isArray(p)) fail('bad_script', 'Parameter `' + key + '` must be an object: { type, label, default }.');
        return Object.assign({ key }, p);
      });
      native.params(JSON.stringify(entries));
    }
    def = { api, name: d.name, description, name_en, description_en, run: d.run };
  }

  // --- tlaku.ops.* ---------------------------------------------------------------------
  // Una función por variante de `Op` (Rust). Cada llamada valida la operación en ese instante: si es
  // inválida, el error se lanza en la línea del script. Devuelve el id que crea (o `null`).
  const op = (name) => (o) => {
    if (o === null || typeof o !== 'object' || Array.isArray(o)) {
      fail('bad_op', 'tlaku.ops needs an object with the fields of the operation.');
    }
    const json = JSON.stringify(Object.assign({}, o, { op: name }));
    return JSON.parse(native.op(name, json, new Error().stack));
  };
  const ops = Object.freeze({
    addShape: op('add_shape'),
    addText: op('add_text'),
    transform: op('transform'),
    boolean: op('boolean'),
    offset: op('offset'),
    morph: op('morph'),
    flatten: op('flatten'),
    close: op('close'),
    delete: op('delete'),
    duplicate: op('duplicate'),
    setLayer: op('set_layer'),
    simplify: op('simplify'),
    removeSmall: op('remove_small'),
    bridges: op('bridges'),
    split: op('split'),
    fillHoles: op('fill_holes'),
    polarArray: op('polar_array'),
    rename: op('rename'),
    group: op('group'),
    ungroup: op('ungroup'),
    // El SVG va como texto en `svg`; `path` no se acepta (Rust lo rechaza): un script no lee archivos.
    importSvg: op('import_svg'),
  });

  // --- Ayudas puras: tlaku.geo, tlaku.measure, tlaku.rng ---------------------------------
  const num = (v, what) => {
    if (typeof v !== 'number' || !Number.isFinite(v)) throw new TypeError(what + ' must be a finite number.');
    return v;
  };
  const point = (v, what) => {
    if (!Array.isArray(v) || v.length !== 2) throw new TypeError(what + ' must be a point [x, y].');
    return [num(v[0], what + '[0]'), num(v[1], what + '[1]')];
  };
  const box = (v, what) => {
    if (!Array.isArray(v) || v.length !== 4) throw new TypeError(what + ' must be a box [x0, y0, x1, y1].');
    return v.map((n, i) => num(n, what + '[' + i + ']'));
  };
  const MAX_GRID = 20000;
  const geo = Object.freeze({
    // [x, y] del punto sobre un círculo; los grados van en sentido antihorario desde +X.
    polar(cx, cy, r, deg) {
      const a = (num(deg, 'deg') * Math.PI) / 180;
      return [num(cx, 'cx') + num(r, 'r') * Math.cos(a), num(cy, 'cy') + r * Math.sin(a)];
    },
    // `cols` x `rows` celdas: { i, col, row, x, y }. `row` crece hacia arriba (Y hacia arriba), `i` va por filas.
    grid(cols, rows, dx, dy) {
      if (!Number.isInteger(cols) || !Number.isInteger(rows) || cols < 0 || rows < 0) throw new TypeError('cols and rows must be whole numbers from 0.');
      if (cols * rows > MAX_GRID) throw new RangeError('The grid has more than ' + MAX_GRID + ' cells.');
      num(dx, 'dx');
      num(dy, 'dy');
      const out = [];
      for (let row = 0; row < rows; row++) {
        for (let col = 0; col < cols; col++) out.push({ i: row * cols + col, col, row, x: col * dx, y: row * dy });
      }
      return out;
    },
    // Gira el punto `p` alrededor de `c` (por omisión el origen), grados antihorarios.
    rotate(p, deg, c) {
      const [x, y] = point(p, 'p');
      const [cx, cy] = c === undefined ? [0, 0] : point(c, 'c');
      const a = (num(deg, 'deg') * Math.PI) / 180;
      const dx = x - cx;
      const dy = y - cy;
      return [cx + dx * Math.cos(a) - dy * Math.sin(a), cy + dx * Math.sin(a) + dy * Math.cos(a)];
    },
    // Interpolación: entre dos números o, elemento a elemento, entre dos arreglos (puntos).
    lerp(a, b, t) {
      num(t, 't');
      if (Array.isArray(a) && Array.isArray(b)) {
        if (a.length !== b.length) throw new TypeError('lerp: the two arrays must have the same length.');
        return a.map((v, i) => num(v, 'a[' + i + ']') + (num(b[i], 'b[' + i + ']') - v) * t);
      }
      return num(a, 'a') + (num(b, 'b') - a) * t;
    },
    // range(n) = 0..n-1; range(a, b) = a..b-1; range(a, b, paso). Como mucho 100000 elementos.
    range(a, b, step) {
      let from = 0;
      let to = num(a, 'a');
      if (b !== undefined) {
        from = to;
        to = num(b, 'b');
      }
      const st = step === undefined ? 1 : num(step, 'step');
      if (st === 0) throw new RangeError('range: step cannot be 0.');
      const n = Math.max(0, Math.ceil((to - from) / st));
      if (n > 100000) throw new RangeError('range: more than 100000 elements.');
      const out = [];
      for (let i = 0; i < n; i++) out.push(from + i * st);
      return out;
    },
    round(n, dec) {
      const d = dec === undefined ? 0 : dec;
      if (!Number.isInteger(d) || d < 0 || d > 12) throw new RangeError('round: the decimals must be a whole number from 0 to 12.');
      const k = Math.pow(10, d);
      return Math.round(num(n, 'n') * k) / k;
    },
    // Caja que envuelve varias cajas [x0, y0, x1, y1] (o un solo arreglo de cajas); ignora `null`.
    bboxUnion(...boxes) {
      const spread = boxes.length === 1 && Array.isArray(boxes[0]) && (boxes[0].length === 0 || Array.isArray(boxes[0][0]));
      const list = (spread ? boxes[0] : boxes).filter((b) => b !== null && b !== undefined);
      if (list.length === 0) return null;
      const bs = list.map((b, i) => box(b, 'box ' + i));
      return [Math.min(...bs.map((b) => b[0])), Math.min(...bs.map((b) => b[1])), Math.max(...bs.map((b) => b[2])), Math.max(...bs.map((b) => b[3]))];
    },
    bboxCenter(b) {
      const [x0, y0, x1, y1] = box(b, 'box');
      return [(x0 + x1) / 2, (y0 + y1) / 2];
    },
  });

  // Mide un texto con el MISMO motor que `addText` (Rust). Solo lee; hasta 500 llamadas y 2000 caracteres.
  const measure = Object.freeze({
    text(text, opts) {
      if (typeof text !== 'string') throw new TypeError('measure.text needs a text.');
      const o = opts === undefined || opts === null ? {} : opts;
      if (typeof o !== 'object' || Array.isArray(o)) throw new TypeError('measure.text: the options must be an object.');
      if (o.size_mm === undefined) throw new TypeError('measure.text: `size_mm` is required.');
      return JSON.parse(native.measure(JSON.stringify({ text, font: o.font, size_mm: o.size_mm, bold: o.bold, italic: o.italic, letter_spacing_mm: o.letter_spacing_mm, direction: o.direction, kerning: o.kerning })));
    },
  });

  // Generador determinista (mulberry32): la misma semilla da siempre la misma secuencia.
  // `r()` da un número en [0, 1); `r.int(a, b)` un entero entre a y b (ambos incluidos); `r.range(a, b)` un
  // número en [a, b); `r.pick(lista)` un elemento; `r.shuffle(lista)` una copia mezclada.
  function rng(seed) {
    let s = Math.floor(num(seed, 'seed')) >>> 0;
    const next = () => {
      s = (s + 0x6d2b79f5) >>> 0;
      let t = s;
      t = Math.imul(t ^ (t >>> 15), t | 1);
      t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
    const r = () => next();
    r.range = (a, b) => num(a, 'a') + next() * (num(b, 'b') - a);
    r.int = (a, b) => {
      if (!Number.isInteger(a) || !Number.isInteger(b) || b < a) throw new RangeError('rng.int needs two whole numbers with a <= b.');
      return a + Math.floor(next() * (b - a + 1));
    };
    r.pick = (list) => {
      if (!Array.isArray(list) || list.length === 0) throw new TypeError('rng.pick needs a non-empty list.');
      return list[Math.floor(next() * list.length)];
    };
    r.shuffle = (list) => {
      if (!Array.isArray(list)) throw new TypeError('rng.shuffle needs a list.');
      const out = list.slice();
      for (let i = out.length - 1; i > 0; i--) {
        const j = Math.floor(next() * (i + 1));
        const tmp = out[i];
        out[i] = out[j];
        out[j] = tmp;
      }
      return out;
    };
    return Object.freeze(r);
  }

  // --- tlaku.doc: los datos del diseño y sus ayudas de solo lectura --------------------------
  function buildDoc() {
    const d = JSON.parse(native.doc());
    const lower = (v) => String(v).trim().toLowerCase();
    d.find = (id) => d.objects.find((o) => o.id === id) || null;
    d.byLayer = (name) => {
      const key = lower(name);
      return d.objects.filter((o) => lower(o.layer) === key);
    };
    // Contornos de un objeto (o de un grupo) aplanados con la tolerancia, en mm y Y hacia arriba:
    // un arreglo de contornos; cada contorno es un arreglo de puntos [x, y] con la propiedad `closed`.
    // `null` si el id no existe. Rust lo calcula con lo que hay en el diseño; no cambia nada.
    d.outline = (id, tol_mm) => {
      if (typeof id !== 'string') throw new TypeError('outline: the id must be a text.');
      const tol = tol_mm === undefined || tol_mm === null ? 0.1 : num(tol_mm, 'tol_mm');
      const raw = JSON.parse(native.outline(id, tol));
      if (raw === null) return null;
      return Object.freeze(
        raw.map((c) => {
          const pts = c.points;
          pts.closed = c.closed;
          return Object.freeze(pts);
        }),
      );
    };
    d.bed_mm = JSON.parse(native.bed());
    d.selectionBounds = () => {
      const ids = new Set(d.selection);
      return geo.bboxUnion(d.objects.filter((o) => ids.has(o.id)).map((o) => o.bbox_mm));
    };
    return deepFreeze(d);
  }

  // --- tlaku ---------------------------------------------------------------------------
  const tlaku = {};
  Object.defineProperty(tlaku, 'script', { value: script, enumerable: true });
  Object.defineProperty(tlaku, 'ops', { value: ops, enumerable: true });
  Object.defineProperty(tlaku, 'geo', { value: geo, enumerable: true });
  Object.defineProperty(tlaku, 'measure', { value: measure, enumerable: true });
  Object.defineProperty(tlaku, 'rng', { value: rng, enumerable: true });
  let docCache = null;
  Object.defineProperty(tlaku, 'doc', {
    enumerable: true,
    get() {
      if (docCache === null) docCache = buildDoc();
      return docCache;
    },
  });
  Object.freeze(tlaku);
  Object.defineProperty(globalThis, 'tlaku', { value: tlaku, writable: false, configurable: false, enumerable: false });

  // --- lo que usa Rust -----------------------------------------------------------------
  return {
    // `null` si el archivo no llamó a tlaku.script.
    def() {
      return def === null ? null : JSON.stringify({ api: def.api, name: def.name, description: def.description, name_en: def.name_en, description_en: def.description_en });
    },
    // `values` ya viene validado y acotado por Rust contra lo que el script declaró en `params`.
    run(values) {
      const out = def.run(deepFreeze(JSON.parse(values)));
      if (out !== null && typeof out === 'object' && typeof out.then === 'function') {
        fail('bad_script', '`run` must be synchronous: async functions are not supported.');
      }
    },
  };
})
