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
  // Una vista previa debe poder repetirse idéntica: sin azar (llega `tlaku.rng` en S2) ni reloj.
  delete Math.random;

  const deepFreeze = (o) => {
    if (o !== null && typeof o === 'object' && !Object.isFrozen(o)) {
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
    def = { api, name: d.name, description, run: d.run };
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
  });

  // --- tlaku ---------------------------------------------------------------------------
  const tlaku = {};
  Object.defineProperty(tlaku, 'script', { value: script, enumerable: true });
  Object.defineProperty(tlaku, 'ops', { value: ops, enumerable: true });
  let docCache = null;
  Object.defineProperty(tlaku, 'doc', {
    enumerable: true,
    get() {
      if (docCache === null) docCache = deepFreeze(JSON.parse(native.doc()));
      return docCache;
    },
  });
  Object.freeze(tlaku);
  Object.defineProperty(globalThis, 'tlaku', { value: tlaku, writable: false, configurable: false, enumerable: false });

  // --- lo que usa Rust -----------------------------------------------------------------
  return {
    // `null` si el archivo no llamó a tlaku.script.
    def() {
      return def === null ? null : JSON.stringify({ api: def.api, name: def.name, description: def.description });
    },
    run() {
      const out = def.run(Object.freeze({}));
      if (out !== null && typeof out === 'object' && typeof out.then === 'function') {
        fail('bad_script', '`run` must be synchronous: async functions are not supported.');
      }
    },
  };
})
