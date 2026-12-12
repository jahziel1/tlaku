# Diseño de «Scripts en sandbox» (JavaScript que solo propone operaciones de diseño)

Continúa la sección 6 de [plan-mejoras-usuarios.md](plan-mejoras-usuarios.md) (114, 79 y 40 votos pedidos en
LightBurn) y se apoya en lo que ya hizo el MCP ([plan-mcp-y-tablet.md](plan-mcp-y-tablet.md),
[manual/06b-servidor-mcp.md](manual/06b-servidor-mcp.md)): el lenguaje de operaciones `apply_ops` y el **modo
propuesta**. Este documento es solo diseño; no hay código todavía.

## 1. Idea y decisiones

Un script en JavaScript corre dentro de un motor embebido y aislado, **no hace nada por sí mismo** y termina
entregando un **lote de las mismas operaciones de `apply_ops`**. La app aplica ese lote sobre una copia del
documento y lo muestra con el diálogo Antes/Propuesta (Aplicar / Descartar), en **un solo paso de deshacer**. La lista
permitida y la vista previa se escriben **una sola vez** y sirven al MCP, a los scripts y, más adelante, a la IA.

| # | Decisión | Resumen |
|---|---|---|
| 1 | Motor | **`rquickjs`** (MIT) detrás de un trait propio; `boa_engine` queda como alternativa si falla la compilación en algún objetivo (sección 2). |
| 2 | Contrato | Un solo objeto global `tlaku` con `script`, `doc` (solo lectura), `ops`, `geo`, `measure` y `rng`. Las operaciones llevan **los mismos campos** que `apply_ops`. |
| 3 | Validación | Cada operación pasa por `ops::parse_ops` (la misma que el MCP) al registrarse: la lista cerrada es el enum `Op`, no una copia. |
| 4 | Límites | 2 s de reloj con interrupción, 32 MiB, pila de 256 KiB, 1000 operaciones por script, sin `eval`/`Function`/módulos/red/archivos/temporizadores. |
| 5 | Dónde corre | Rust: comandos de Tauri `script_inspect` y `script_run`, un cálculo a la vez en un hilo aparte. **No** en el WebView. |
| 6 | Tablet | No en S1 ni S2. En S3, y solo después de aislar el motor en un proceso aparte (sección 5). |
| 7 | Compartir | Archivos `.tlakuscript` locales. Nunca se ejecuta un script al abrir un documento ni al abrir el archivo. |
| 8 | Máquina | Imposible por diseño: no hay operación de máquina y el crate no depende de ningún crate de máquina; se prueba (sección 8). |

Flujo completo:

```
Diálogo «Scripts»  --source, valores, documento, selección-->  script_run (Rust, hilo aparte)
                                                                 |  motor JS aislado: devuelve Vec<Op>
                                                                 |  parse_ops por operación, Batch::run sobre una copia
                                                                 v
Diálogo de propuesta (Antes/Propuesta) <--document propuesto, resumen, notas, ms--
   Aplicar -> UNA entrada de historial «Script: <nombre>»        Descartar -> nada cambia
```

## 2. Motor: `rquickjs` frente a `boa_engine`

Datos verificados el 2026-12-10 (fuentes al final):

| Criterio | `rquickjs` 0.15.0 (QuickJS) | `boa_engine` 0.22.0 |
|---|---|---|
| Licencia | MIT (el envoltorio y QuickJS) | Unlicense OR MIT |
| Última versión | 0.15.0, 2026-11-27 (0.14.0 el 2026-09-18) | 0.22.0, 2026-08-28 (0.21.1 el 2026-03-29) |
| Lenguaje | C (QuickJS) + envoltorio Rust con `unsafe` | Rust puro |
| **Límite de tiempo** | **Sí:** `Runtime::set_interrupt_handler(Box<dyn FnMut() -> bool + Send>)`; si devuelve `true` el intérprete lanza una excepción **no capturable** | **No hay gancho de interrupción ni reloj.** Solo `RuntimeLimits`: límite de iteraciones de bucle, de recursión y de pila |
| **Límite de memoria** | **Sí:** `set_memory_limit(bytes)` | **No hay** |
| Límite de pila | `set_max_stack_size` (256 KiB por omisión) | `RuntimeLimits::set_stack_size_limit` |
| Subproceso / `Send` | El `Runtime` se crea y se usa en un hilo propio | `Context` es `!Send` y `!Sync` |
| Velocidad | Rápida (QuickJS declara +42 % en su versión de 2026-06-04) | Más lenta (sin medir aquí; sobra para scripts de diseño) |
| Conformidad | QuickJS declara casi el 100 % de test262 con ES2025 | «Más del 90 %» según su README |
| Compilación cruzada | Compila C con `cc`. Enlaces ya generados para macOS aarch64/x86_64, Linux aarch64/x86_64, Windows GNU; **Windows MSVC figura como experimental** (x86_64 probado, aarch64 sin probar); `aarch64-apple-darwin` sin estado de prueba en su README | Cualquier objetivo de Rust, sin compilador de C |
| Mantenimiento | Releases cada pocas semanas; el README la llama «casi completa y estable» | Activa (release 0.21 a 0.22 en 2026), se declara «experimental» |

**Decisión: `rquickjs`.** Razón central: el plan exige *tiempo por reloj y memoria*, y solo QuickJS los trae. En Boa,
un `while(true){}` se corta con el límite de iteraciones (que es una cifra difícil de elegir, ver la discusión
#3238 de Boa), pero `"x".repeat(2**30)`, un arreglo gigante o una expresión regular patológica no tienen tope de
tiempo ni de memoria, y el hilo no se puede matar con seguridad. Con QuickJS el límite lo impone el motor.

Lo que se acepta a cambio:

- **C con `unsafe` dentro del proceso.** Se mitiga con límites del motor (sección 4), un contexto con solo los
  intrínsecos que se usan y, en S3, ejecutarlo en un **proceso hijo** que se puede matar y cuyo cuelgue no tumba la
  app (la app ya se lanza a sí misma con `mcp` como primer argumento: `main.rs`).
- **Compilar C en cada objetivo.** El repo ya compila C (el crate `cc` está en `Cargo.lock`), pero no se ha probado
  con QuickJS en Windows MSVC, macOS universal, Linux ARM64 ni Flatpak.
- **Se aísla el motor detrás de un trait** (`ScriptEngine::run(source, input, limits) -> Result<Output, ScriptError>`)
  para poder cambiar a Boa sin tocar la API ni la interfaz. Con Boa los límites de tiempo y memoria pasarían a
  depender del proceso hijo (matarlo), que de todos modos es la red de seguridad de S3.

**Paso previo obligatorio (S1-0, medio día, antes de escribir la API):** compilar un «hola» con `rquickjs` en los
cinco objetivos de `release.yml` (macOS universal, Windows x86_64 MSVC, Linux x86_64, Linux aarch64 nativo y el
Flatpak), **medir el aumento del binario** (`cargo bloat` o diferencia del instalador; en este documento **no hay
medida**: solo la cifra de QuickJS, 367 KiB de código x86 para un «hola» según su sitio, contra una estimación sin
medir de varios MiB para Boa), correr `cargo deny check licenses sources` y confirmar qué QuickJS empaqueta el
`rquickjs-sys` (el original o el fork `quickjs-ng`, ambos MIT). **Si algún objetivo no compila, se cambia a Boa y se
sigue** (sección 9, riesgos).

## 3. API para el script

### 3.1 Formato y versión

Un archivo `.tlakuscript` es **texto JavaScript UTF-8**, de hasta 64 KiB, que llama una sola vez a `tlaku.script`:

```js
tlaku.script({
  api: 1,                      // versión del contrato; si es mayor que la de la app, no corre
  name: 'Nombre visible',
  description: 'Una línea.',
  params: { /* ver 3.4; opcional */ },
  run(p) { /* construye operaciones con tlaku.ops */ },
});
```

Dos fases, cada una en un contexto nuevo (nada se conserva entre corridas):

1. **Inspeccionar** (`script_inspect`): se evalúa el archivo con tope de 500 ms; `tlaku.script` solo **registra** el
   nombre, la descripción y los parámetros, y `run` no se llama. La interfaz arma el formulario con eso.
2. **Ejecutar** (`script_run`): se evalúa de nuevo y se llama `run(valores)` con los valores ya validados.

Un archivo sin `tlaku.script`, o que lo llama dos veces, es un error con mensaje claro.

### 3.2 `tlaku.doc` (solo lectura)

Objeto **congelado** (`Object.freeze` profundo) armado en Rust con los mismos tipos que ya usa el MCP
(`describe::object_info` y `describe::layer_infos`); en milímetros, Y hacia arriba:

| Miembro | Contenido |
|---|---|
| `layers` | `[{ index, name, color, mode, speed_mm_min, power_pct, passes, output, visible, objects }]` |
| `objects` | `[{ id, kind, layer, layer_color, bbox_mm: [x0,y0,x1,y1], closed, contours, nodes, group, hidden, locked, text }]` (tope 20 000, el mismo `MAX_OBJECTS`) |
| `selection` | ids de la selección al pulsar «Ejecutar» (la interfaz los manda con el documento) |
| `bounds_mm` | caja de todo el documento, o `null` |
| `find(id)`, `byLayer(nombre)`, `selectionBounds()` | ayudas puras sobre lo anterior |

**No incluye puntos ni trayectorias** en S1 ni S2 (solo cajas). Desde S3 (etapa C) hay `tlaku.doc.outline(id, tol_mm)`
(puntos, con tope) y `tlaku.doc.bed_mm` (la cama del perfil activo): ver «Resultado S3, etapa C».

### 3.3 `tlaku.ops.*` (las mismas operaciones de `apply_ops`)

Una función por variante de `Op` (`crates/tlaku-mcp/src/ops/mod.rs`), con **los mismos nombres de campo** (snake_case)
y objetos de parámetros idénticos al JSON de `apply_ops`; así el manual del MCP documenta las dos cosas. Los nombres de
función van en camelCase, como en JavaScript:

| Función | Operación | Notas |
|---|---|---|
| `addShape({...})` | `add_shape` | rect, rounded_rect, circle, ellipse, polygon y `path` (datos SVG `d`: cualquier forma) |
| `addText({...})` | `add_text` | hasta 2000 caracteres; fuente por omisión «Hershey Roman Simplex»; `direction` (`auto`/`ltr`/`rtl`) y `kerning` (`pairs` de dos caracteres y `gaps` por posición, milésimas de em de -1000 a 1000, hasta 200 y 500) como en el panel de texto |
| `transform({...})` | `transform` | mover, escalar, girar, espejo, ajustar a recuadro |
| `boolean`, `offset`, `close`, `delete`, `duplicate`, `setLayer` | las del mismo nombre | |
| `importSvg` | `import_svg` | **Desde S3-C**, solo con `svg` (texto, hasta 4 MB) y desde la memoria: sin archivo temporal y sin leer el disco; `path` es un error en la línea de la llamada. (En S1 y S2 estaba fuera: pasaba por un temporal y su `path` leía el disco.) |

Reglas:

- **Cada función devuelve el id** del objeto que crea (o la lista de ids). Si el script no da `id`, el constructor
  asigna uno propio (`s_1`, `s_2`...) que no choca con los ids de `tlaku.doc` ni con los que el mismo script ya usó, porque
  el script corre **antes** de aplicar el lote y no puede esperar los ids que inventaría Rust. Así
  `const a = ops.addShape(...); ops.transform({ ids: a, rotate_deg: 15 })` funciona.
- `duplicate` con `count` mayor que 1 devuelve `null` (los ids de las copias los fija Rust al aplicar); para encadenar,
  usar `count: 1` (el constructor da `new_ids`) o crear en un bucle.
- **Validación inmediata:** al llamar a la función, el constructor pasa esa operación por `parse_ops` (campos
  desconocidos, tipos, `MAX_OPS` propio) y, si falla, **lanza el error en esa línea del script**. Los errores
  semánticos (un id que no existe, una unión de contornos abiertos) aparecen al aplicar el lote sobre la copia
  (`Batch::run`, todo o nada) y se asocian a la línea de la llamada que generó esa operación (se guarda al registrarla).
- Para scripts se usa un tope de **1000 operaciones** (el MCP queda en `MAX_OPS` = 200). Hace falta que `parse_ops` reciba
  el tope como parámetro; el valor se confirma midiendo en S1 (rejilla de 20×20 son 800 operaciones). El tope de objetos
  del documento (`MAX_OBJECTS`, 20 000) se mantiene.

### 3.4 `params`: el formulario

Cada parámetro es un objeto con `type`, `label` (texto en el idioma del autor; opcional `label_en`), `default`, y los
campos de su tipo:

| `type` | Valor que recibe `run` | Campos extra |
|---|---|---|
| `number` | número finito | `min`, `max`, `step`, `unit` (solo etiqueta, p. ej. `'mm'`) |
| `integer` | entero | `min`, `max` |
| `text` | texto | `max_length` (por omisión 200) |
| `list` | arreglo de textos (una línea por elemento, sin vacías) | `max_items` (por omisión 100), `max_length` |
| `bool` | `true` o `false` | |
| `choice` | uno de `options` | `options: [{ value, label }]` |
| `layer` | nombre de capa | existente o por crear; `default` obligatorio |

Rust **valida y acota** los valores contra la declaración (rango, longitud, opción conocida) antes de llamar a
`run`; el script nunca ve un valor fuera de lo declarado. Si falta un parámetro, se usa su `default`. Hasta 24
parámetros por script.

### 3.5 Ayudas puras

Sin estado y sin acceso a nada; se escriben una vez en un preludio de JavaScript que va dentro del binario:

| Miembro | Para qué |
|---|---|
| `tlaku.geo.polar(cx, cy, r, grados)` | `[x, y]` del punto sobre un círculo (grados antihorarios desde +X) |
| `tlaku.geo.grid(cols, filas, dx, dy)` | arreglo de `{ i, col, row, x, y }`, `row` crece hacia arriba |
| `tlaku.geo.rotate([x,y], grados, [cx,cy])`, `lerp`, `range`, `round(n, dec)`, `bboxUnion`, `bboxCenter` | cuentas habituales |
| `tlaku.measure.text(texto, { font, size_mm, bold, italic, letter_spacing_mm, direction, kerning })` | `{ w_mm, h_mm }` con el **mismo motor de texto** que `add_text` (`tlaku-text`); es lectura pura; tope de 500 llamadas y 2000 caracteres |
| `tlaku.rng(semilla)` | generador pseudoaleatorio determinista (el script no tiene `Math.random` ni `Date`, para que una vista previa se pueda repetir idéntica) |

### 3.6 Tres scripts reales

**Rejilla de N×M con numeración** (800 operaciones en el peor caso, 20×20):

```js
tlaku.script({
  api: 1,
  name: 'Rejilla numerada',
  description: 'Rejilla de columnas x filas de cuadrados con su número grabado al centro.',
  params: {
    cols:   { type: 'integer', label: 'Columnas', default: 4, min: 1, max: 20 },
    rows:   { type: 'integer', label: 'Filas', default: 3, min: 1, max: 20 },
    size:   { type: 'number', label: 'Lado', unit: 'mm', default: 20, min: 2, max: 200 },
    gap:    { type: 'number', label: 'Separación', unit: 'mm', default: 4, min: 0, max: 50 },
    start:  { type: 'integer', label: 'Primer número', default: 1, min: 0, max: 9999 },
    x:      { type: 'number', label: 'Origen X', unit: 'mm', default: 0 },
    y:      { type: 'number', label: 'Origen Y', unit: 'mm', default: 0 },
    cut:    { type: 'layer', label: 'Capa de corte', default: 'Corte' },
    engrave:{ type: 'layer', label: 'Capa del número', default: 'Grabado' },
  },
  run(p) {
    const { ops, geo } = tlaku;
    for (const c of geo.grid(p.cols, p.rows, p.size + p.gap, p.size + p.gap)) {
      const x = p.x + c.x, y = p.y + c.y;
      const n = p.start + (p.rows - 1 - c.row) * p.cols + c.col;   // se numera de arriba hacia abajo
      ops.addShape({ shape: 'rect', at: [x, y], w_mm: p.size, h_mm: p.size, layer: p.cut });
      ops.addText({ text: String(n), size_mm: p.size * 0.4, at: [x + p.size / 2, y + p.size / 2],
                    align: 'center', valign: 'middle', layer: p.engrave });
    }
  },
});
```

**Texto en círculo** (una letra por posición, girada a la tangente):

```js
tlaku.script({
  api: 1,
  name: 'Texto en círculo',
  description: 'Reparte las letras sobre un arco, de izquierda a derecha por la parte de arriba.',
  params: {
    text:   { type: 'text', label: 'Texto', default: 'GRACIAS POR VENIR', max_length: 100 },
    radius: { type: 'number', label: 'Radio', unit: 'mm', default: 30, min: 5, max: 300 },
    size:   { type: 'number', label: 'Altura de letra', unit: 'mm', default: 6, min: 1, max: 60 },
    arc:    { type: 'number', label: 'Arco', unit: 'grados', default: 240, min: 20, max: 360 },
    ring:   { type: 'bool', label: 'Dibujar el aro', default: true },
    layer:  { type: 'layer', label: 'Capa', default: 'Grabado' },
  },
  run(p) {
    const { ops, geo } = tlaku;
    const chars = Array.from(p.text);
    const step = chars.length > 1 ? p.arc / (chars.length - 1) : 0;
    const first = 90 + p.arc / 2;                       // arranca a la izquierda de la cima
    chars.forEach((ch, i) => {
      if (ch.trim() === '') return;
      const a = first - i * step;
      const [x, y] = geo.polar(0, 0, p.radius, a);
      const id = ops.addText({ text: ch, size_mm: p.size, at: [x, y], align: 'center',
                               valign: 'bottom', layer: p.layer });
      ops.transform({ ids: id, rotate_deg: a - 90, pivot_mm: [x, y] });
    });
    if (p.ring) ops.addShape({ shape: 'circle', at: [0, 0], d_mm: 2 * (p.radius - 3), layer: p.layer });
  },
});
```

**Placas con nombres desde una lista** (ancho de cada placa según su texto, con un agujero de colgar):

```js
tlaku.script({
  api: 1,
  name: 'Placas con nombres',
  description: 'Una placa por nombre, tan ancha como lo pida el texto, con un agujero a la izquierda.',
  params: {
    names:  { type: 'list', label: 'Nombres (uno por línea)', default: ['Ana', 'Luis', 'Marta'], max_items: 40 },
    height: { type: 'number', label: 'Alto de la placa', unit: 'mm', default: 18, min: 8, max: 80 },
    text:   { type: 'number', label: 'Altura del texto', unit: 'mm', default: 7, min: 2, max: 40 },
    margin: { type: 'number', label: 'Margen', unit: 'mm', default: 4, min: 1, max: 20 },
    gap:    { type: 'number', label: 'Separación', unit: 'mm', default: 3, min: 0, max: 30 },
    cut:    { type: 'layer', label: 'Capa de corte', default: 'Corte' },
    engrave:{ type: 'layer', label: 'Capa del texto', default: 'Grabado' },
  },
  run(p) {
    const { ops, measure } = tlaku;
    const hole = 3.5;                                   // diámetro del agujero, mm
    let y = 0;
    for (const name of p.names) {
      const tw = measure.text(name, { size_mm: p.text }).w_mm;
      const w = tw + 3 * p.margin + hole;
      ops.addShape({ shape: 'rounded_rect', at: [0, y], w_mm: w, h_mm: p.height,
                     r_mm: Math.min(3, p.height / 3), layer: p.cut });
      ops.addShape({ shape: 'circle', at: [p.margin + hole / 2, y + p.height / 2], d_mm: hole, layer: p.cut });
      ops.addText({ text: name, size_mm: p.text, at: [2 * p.margin + hole, y + p.height / 2],
                    valign: 'middle', layer: p.engrave });
      y += p.height + p.gap;
    }
  },
});
```

Estos tres son los ejemplos incluidos en la app (S2) **y** pruebas: cada uno corre con sus valores por omisión y se
comprueba su conteo de operaciones y que el lote se aplica sin error.

## 4. Aislamiento y límites

**Principio: lista blanca, no lista negra.** El contexto se crea **solo con los intrínsecos que hacen falta**
(objetos base, `Array`, `Map`/`Set`, `JSON`, `RegExp`, `Math` sin `random`, `String`, `Number`, `Symbol`, arreglos tipados).
**No** se cargan `Eval` (sin él no existen `eval` ni el constructor `Function`), `Date`, `Proxy`, `Promise` ni
`BigInt`, ni se registra cargador de módulos. Los nombres exactos de los intrínsecos de `rquickjs` se confirman en
S1-0. Lo único que se agrega son las funciones de `tlaku`, que son «registrar» y «leer»; ninguna toca el
sistema.

| Límite | Valor por omisión | Cómo se impone | Qué ve el usuario |
|---|---|---|---|
| Tiempo de `run` | 2 s de reloj (500 ms en «inspeccionar») | `set_interrupt_handler` compara contra la hora límite y una bandera de cancelar | «El script tardó más de 2 s y se detuvo (línea N)». La excepción **no es capturable** con `try/catch` |
| Memoria | 32 MiB | `set_memory_limit` | «El script usó demasiada memoria y se detuvo» |
| Pila | 256 KiB | `set_max_stack_size` | Error de recursión con línea |
| Operaciones | 1000 | contador en el constructor | «Más de 1000 operaciones: divide el trabajo» |
| Texto de entrada | script 64 KiB; operaciones serializadas 4 MiB; `measure.text` 500 llamadas | Rust | mensaje con el tope |
| Tiempo de aplicar el lote | 10 s, comprobado **entre** operaciones | `Batch::run` por pasos con bandera | «El lote tardó demasiado» |
| Un cálculo a la vez | 1 | semáforo (igual que `design_cut_preview`) | «Hay otro script en curso» |

**Bucle infinito:** `while (true) {}` cae en el gancho de interrupción a los pocos milisegundos de pasar los 2 s; la
corrida se cancela, el documento **no cambia** (el lote nunca llegó a aplicarse), se muestra el error con la línea
donde estaba y se pueden seguir usando la app y el diálogo. Las excepciones por memoria y pila también cancelan toda la
corrida (no se permite al script «recuperarse» de un tope).

**Lo que el gancho de tiempo no cubre** (hay que decirlo): una operación nativa larga dentro del motor (por ejemplo
una expresión regular con retroceso catastrófico) y una operación de geometría de Rust muy pesada (una booleana
enorme) no se interrumpen a mitad. Se mitigan con los topes de memoria, de puntos y de objetos, y se **prueban** en S1
(sección 9, fase S1); si una de esas pruebas no corta a tiempo, el proceso hijo con muerte forzada de S3 pasa a ser requisito
de S1.

**Proceso hijo (S3, etapa A).** Desde S3 el motor y el aplicar el lote **no corren en el proceso de la app**: `script_inspect` y
`script_run` lanzan el mismo ejecutable con el primer argumento `script-worker` (`crates/tlaku-script/src/worker.rs`), le
mandan una petición JSON por stdin y leen una respuesta JSON de stdout. Si el hijo no contesta a tiempo, el padre lo mata
(`Child::kill` + `wait`, sin zombis). Plazos totales: `inspect` 1,5 s (500 ms del motor + 1 s de margen) y `run` 13 s (2 s del
motor + 10 s del lote + 1 s de margen); el motor sigue cortando con su propio gancho a los 2 s y esa respuesta llega con su
línea, y el plazo del padre es la red de seguridad para lo que el gancho no corta. Qué cubre:

| Cae en el hijo | Qué ve la persona |
|---|---|
| Cuelgue nativo (regex catastrófica, booleana enorme) | «El script tardó más de N s y se detuvo a la fuerza» |
| Caída o fallo de memoria del C de QuickJS (señal, código distinto de 0) | «El proceso del script terminó de forma inesperada (señal 6)» |
| Respuesta vacía, basura o de más de 64 MiB | «El proceso del script dio una respuesta que no se entiende» |
| No se pudo lanzar el hijo | Un error claro; **no** se corre el motor en la app como plan B |

En todos los casos el diseño no cambia y la app sigue viva. Topes: petición y respuesta de 64 MiB cada una. **Lo que no es:** no
es un sandbox del sistema operativo (el hijo tiene los permisos de la app; lo que impide tocar archivos o la máquina sigue
siendo el motor sin E/S y la regla de dependencias); el tope de memoria del sistema es solo una defensa extra: `RLIMIT_AS` de
1 GiB en Linux y un Job Object de 1 GiB en Windows, y **ninguno en macOS** (`RLIMIT_AS` no se respeta ahí: solo valen los 32 MiB
del motor y la muerte por tiempo). Un hijo cuyo padre desapareció se termina solo a los 30 s.

**Sin acceso:** no existen `fetch`, `XMLHttpRequest`, `WebSocket`, `setTimeout`, `setInterval`, `require`, `import()`,
`process`, `window`, `document`, `localStorage`, `__TAURI__` ni `invoke`; una prueba compara los nombres propios de
`globalThis` con una **lista exacta** y falla si aparece uno más. El script no recibe preferencias, perfil de la máquina,
rutas del disco ni datos de conexión: el documento que se le pasa va sin las rutas del disco (la interfaz usa la
misma limpieza que `docsync.rs`).

## 5. Dónde corre

| Pieza | Decisión |
|---|---|
| Crate | `crates/tlaku-script` (nuevo). Depende de `tlaku-mcp` para `ops::{Op, Batch, parse_ops}` y del documento (`tlaku-doc`), y de `tlaku-text` para `measure.text`. **No depende de ningún crate de máquina.** La app ya enlaza `tlaku-mcp`, así que no suma peso; si `rmcp`/`axum` estorban a las pruebas de `tlaku-script`, se extrae `ops/` a un `tlaku-ops` (pendiente a medir, no bloquea S1) |
| Comando `script_inspect` | `{ source }` → `{ meta: { api, name, description, params[] } }` o `{ error: { message, line, column } }` |
| Comando `script_run` | `{ source, values, document, selection }` → `{ ops[], document, summary, notes[], stats: { ms, ops } }` o `{ error }`. Devuelve el **documento ya aplicado** (para la vista previa) y el lote (para el resumen) |
| Hilo y proceso | Semáforo de un cálculo a la vez; el comando de Tauri espera sin bloquear la ventana (`spawn_blocking`) a un **proceso hijo** (`<ejecutable> script-worker`, ver sección 4) que corre el motor y aplica el lote |
| Archivos de la app | `apps/desktop/src-tauri/src/script/{mod,inspect,run}.rs` (comandos finos sobre `tlaku-script`) |
| Argumentos | Llegan en snake_case desde `api.ts`: los dos comandos llevan `#[tauri::command(rename_all = "snake_case")]` (regla del proyecto: el modo mock no detecta este error). El `mock` los simula con un intérprete mínimo o resultados fijos de los ejemplos |

**Tablet.** La tablet no corre Rust local: usa la lista blanca `ALLOWED` de `design_remote/dispatch.rs`. `script_run`
cumple los cuatro criterios de entrada (no recibe rutas, no toca estado global, no habla con la máquina ni la red, devuelve
lo que calcula), así que **podría** entrar. Decisión:

- **No en S1 ni S2.** Primero se prueba el motor en la PC.
- **En S3, después de aislar el motor en un proceso hijo** (muerte forzada a los 2 s, memoria acotada por el sistema, un
  cuelgue no tumba la app). Razón: el emparejamiento ya permite editar, pero **ejecutar código** en la PC desde un
  dispositivo remoto agrega superficie; con el proceso hijo y sus topes el riesgo queda en un costo de CPU acotado.
- Entonces cumple lo mismo que `design_cut_preview`: un cálculo a la vez, tope de tamaño, sin disco; y se agrega a
  `ALLOWED`, a su brazo en `dispatch` y a la lista fija de la prueba `the_list_is_exactly_this` (tres sitios, a propósito).
- La interfaz de la tablet reutiliza el diálogo con el editor en `textarea`; un teclado táctil para JavaScript es
  incómodo, así que la tablet **abre y ejecuta** scripts guardados y solo edita los parámetros, no el código (S3).

## 6. Interfaz

Comando del registro `script.open` (como `help.mcp`) que abre el diálogo **«Scripts»** (`apps/desktop/src/features/scripts/`).

| Zona | Contenido |
|---|---|
| Lista | Ejemplos incluidos (los tres de arriba) y, en S3, «Mis scripts» (carpeta propia de la app) |
| Editor | `textarea` con números de línea y marca en la línea del error. Resaltado mínimo propio (palabras clave, cadenas, comentarios, números; menos de 100 líneas, S2). **Sin CodeMirror por ahora**: es una dependencia grande y nueva, se pierde la accesibilidad ya probada del `textarea` nativo (el repo corre `axe` y `jsx-a11y`); se reconsidera si hay demanda (sus paquetes son MIT, licencia y tamaño **sin verificar aquí**) |
| Parámetros | Formulario armado con `script_inspect` (en S2; se vuelve a leer, con retardo, al editar el código) |
| Acciones | **Abrir** y **Guardar** `.tlakuscript` (diálogo de archivos de Tauri), **Vista previa** |
| Resultado | Resumen («Crea 24 objetos; 37 ms»), avisos y errores |

**Vista previa = el diálogo de propuesta que ya existe.** `ProposalHost.tsx` muestra el diseño actual y el propuesto
lado a lado; `proposalStore.ts` y `proposalHost` están hechos para el puente del MCP (llevan un `settle` de la respuesta
del agente). Cambios previstos:

- `Proposal` gana `source: 'agent' | 'script'`. Una propuesta de **script** se abre en local (sin puente, sin `timeout_s`
  de reloj: la persona está en la pantalla) y su `settle` solo cierra el diálogo.
- Aplicar sigue pasando por `resolveProposal` / `applyDocumentResult(..., true)`: **una sola entrada de historial**, con la
  etiqueta nueva `history.script` = «Script: {nombre}» (el MCP usa «Agente: {label}»); un Deshacer la quita entera.
- Siguen valiendo la caducidad por cambio de revisión o por cerrar la pestaña, y que **Aplicar** quede desactivado si la
  pestaña tiene un trabajo en curso (`job_running`).
- Un botón **«Ajustar»** en la propuesta de script descarta y vuelve al diálogo con los valores conservados (S2).
- Textos nuevos siempre en `es` y `en` (no idénticos), en `src/i18n/{es,en}/scripts.ts`.

**Errores con línea y columna.** El motor da el mensaje y la pila del error (la línea siempre; la columna cuando QuickJS
la entrega: se verifica en S1 con un caso de sintaxis y otro en ejecución). Formato: «Línea 12, columna 5: ...».
Los errores de `parse_ops` y de `Batch::run` llevan la línea de la llamada a `tlaku.ops.*` que generó esa operación
(el constructor guarda `new Error().stack` al registrar cada operación). Si la columna no existe, solo la línea.

## 7. Compartir scripts

- **Solo archivos locales** (`.tlakuscript`, texto plano). Nada de tienda, biblioteca en línea ni descarga automática.
- **Nunca se ejecuta un script al abrir un documento.** Los scripts **no** se guardan dentro del `.tlaku` (el plan
  dejaba esa opción apagada de fábrica: queda **descartada** para no abrir la puerta a «abro un diseño y corre código»).
  Tampoco viajan en `.tlakuprefs`.
- Abrir un `.tlakuscript` desde el sistema (`app://open-files`, `externalOpen.tsx`) **solo carga el texto en el diálogo**, sin
  inspeccionarlo ni ejecutarlo, con un aviso: «Revisa el código antes de ejecutarlo». Ejecutar siempre es una acción
  explícita de la persona, y aun así el resultado pasa por la vista previa antes de tocar el diseño.
- Un script ajeno es código ajeno: por eso el sandbox y la vista previa son la defensa, no la confianza en el autor.

## 8. Seguridad de la máquina

Un script **no puede** arrancar, mover ni conectar la máquina, por construcción y no por una verificación:

1. Su única salida es un `Vec<Op>`, y `Op` no tiene ninguna variante de máquina (diseño de `tlaku-mcp`).
2. `tlaku-script` no depende de `tlaku-grbl`, `tlaku-ruida`, `tlaku-lhymicro`, `tlaku-galvo`, `tlaku-emu` ni del módulo de
   conexión de la app; el motor no tiene objetos `machine` ni acceso a `invoke`.
3. Aplicar o descartar la propuesta nunca abre el diálogo de trabajo ni envía nada (igual que el modo propuesta del MCP).
4. Las rutas de aplicar son las del documento; el preflight de la máquina sigue siendo la única puerta para enviar.

**Cómo se prueba** (sin hardware):

| Prueba | Qué garantiza |
|---|---|
| `deps_have_no_machine_crates` | lee `cargo metadata` de `tlaku-script` y falla si aparece un crate de máquina, de red o de `tauri` |
| `ops_match_op_enum` | la lista de funciones de `tlaku.ops` es **igual** a las variantes de `Op` (desde S3-C también `importSvg`); agregar una variante al enum falla la prueba hasta decidir si se expone |
| `globals_are_exactly_this` | los nombres propios de `globalThis` y de `tlaku` son una lista fija |
| `no_dynamic_code` | `eval('1')`, `new Function('return 1')`, `(()=>{}).constructor('return 1')()`, el constructor de `async function` y `[].constructor.constructor(...)` fallan |
| `no_io_names` | `fetch`, `require`, `import('x')`, `setTimeout`, `process`, `globalThis.process`, `Date`, `Math.random` no existen |
| Frontend | aplicar una propuesta de script no llama a ningún comando de máquina (el mock cuenta las llamadas) |

## 9. Fases

| Fase | Alcance | Esfuerzo |
|---|---|---|
| **S1** | Motor, API mínima y diálogo | M a L |
| **S2** | Parámetros, ayudas y ejemplos | M |
| **S3** | Tablet, proceso aislado, «Mis scripts» y lo demás | M |

### S1: motor, API mínima y diálogo

**Resultado S1-0 y S1 (hecho).**

- `rquickjs` 0.15 compila y pasa `cargo deny check licenses sources`. `rquickjs-sys` empaqueta **quickjs-ng 0.18.0** (MIT).
  En macOS aarch64 (esta máquina) compila y pasa todas las pruebas; **no se pudo verificar aquí** Windows MSVC, Linux
  ARM64, el universal de macOS ni el Flatpak: los cubre la CI del PR (si alguno falla, el fallback es Boa detrás del
  mismo trait).
- **Tamaño medido** (binario de prueba en `release`, perfil por omisión, con `tlaku-mcp` en ambos): 10,91 MB sin motor
  y 12,30 MB con `tlaku-script` (**+1,38 MB**; sin símbolos, 9,14 MB frente a 10,36 MB, **+1,23 MB**). El instalador
  crece algo menos por la compresión.
- Intrínsecos que se cargan: `Eval`, `RegExpCompiler`, `RegExp`, `Json`, `MapSet`, `TypedArrays` y `Promise`. **`Eval` y
  `Promise` hay que cargarlos** (el anfitrión usa `JS_Eval` y la sintaxis `async` exige `Promise`); el preludio los
  neutraliza: borra `eval`, `Function`, `Promise` y reemplaza `constructor` en los cuatro prototipos de función. Una
  prueba (`no_dynamic_code`) lo comprueba.
- Cada corrida usa un `Runtime` y un `Context` nuevos en su propio hilo (pila de 8 MiB). El tiempo (también el de una
  expresión regular) y la cancelación salen del manejador de interrupción y **no se pueden atrapar con `try/catch`**.
- Diferencias con el diseño: (1) la prueba «sin máquina» comprueba las dependencias **directas**, porque `tlaku-mcp`
  trae `tlaku-pipeline` y este arrastra crates de máquina de forma transitiva (pendiente: extraer `tlaku-ops` para que
  sea también transitivo); (2) un error de memoria o de pila **sí** se puede atrapar con `try/catch` dentro del
  script (el motor deja de ejecutar igual); (3) la línea de un bucle que se corta por tiempo es aproximada; (4) `import()`
  no hace nada; (5) `params` y `values` no están en S1 (`run` recibe `{}`); (6) `script_run` recibe
  `{ source, document, selection }`.

- **S1-0:** el paso previo de la sección 2 (compilar en los cinco objetivos, medir tamaño, `cargo deny`, nombres de intrínsecos,
  `cargo bloat`). Resultado escrito en este documento. Sin pasar esto no se escribe más.
- Crate `tlaku-script`: trait `ScriptEngine`, implementación con `rquickjs`, límites, `tlaku.script` (sin `params`
  todavía), `tlaku.doc` mínimo (`layers`, `objects`, `selection`), `tlaku.ops.*` con validación por `parse_ops` y la línea
  del error.
- `parse_ops` con tope de operaciones como parámetro; la ruta del MCP no cambia.
- Comando `script_run` (y `script_inspect` solo devuelve nombre y descripción). Diálogo con `textarea`, abrir/guardar
  `.tlakuscript`, vista previa con el diálogo de propuesta local y una sola entrada de historial.
- **Pruebas de Rust:** bucle infinito se corta a los 2 s y el documento queda intacto; `"x".repeat(2**30)` y un arreglo de mil
  millones se cortan por memoria; recursión sin fin se corta por pila; expresión regular patológica corta a tiempo (o se
  documenta que no y se sube el proceso hijo a S1); todas las de la sección 8; 1000 operaciones pasan y 1001 fallan; un error
  de `parse_ops` y uno de `Batch::run` traen la línea correcta; el lote produce el **mismo documento** que `apply_ops`
  con las mismas operaciones; un script que no llama a `tlaku.script` o lo llama dos veces da error claro.
- **Pruebas de interfaz (`vitest`):** abrir propuesta de script, Aplicar crea **una** entrada de historial y Deshacer la
  quita; Descartar no cambia nada; cambiar el diseño la caduca; con trabajo en curso Aplicar está desactivado; errores con
  línea marcados en el editor; abrir un `.tlakuscript` no ejecuta nada.
- Documentar en `docs/app-api/` (archivo nuevo `scripts.md` y fila en el `README.md`), `docs/mapa.md` y un capítulo corto del manual.

### S2: parámetros, ayudas y ejemplos

**Resultado S2 (hecho).** Decisiones y diferencias con lo escrito arriba:

- **Declaración validada en Rust al llamar a `tlaku.script`:** el preludio pasa `params` a una función nativa
  (`params::parse_decls`), así un parámetro mal declarado falla **en la línea de `tlaku.script`** y sale con columna. Rechaza
  campos desconocidos, tipos ajenos, `min > max`, `default` fuera de rango y más de 24 parámetros.
- **Valores:** `script_run` gana `values` (opcional); `params::resolve_values` los valida y acota (número recortado, entero
  redondeado, texto y lista cortados, lista sin líneas vacías —también acepta un texto con una línea por elemento—, capa vacía
  = `default`, clave no declarada ignorada). Un tipo equivocado o una opción desconocida es `ErrorKind::BadParam` (sin línea).
  `run(p)` recibe el objeto congelado.
- **Etiquetas en inglés:** `label_en` por parámetro y por opción, y además `name_en` y `description_en` en `tlaku.script`
  (no estaban en el diseño: sin ellos el historial y el formulario salían siempre en el idioma del autor).
- **Ayudas** como en 3.5, con detalles que 3.5 no fijaba: `grid` numera `i` por filas desde abajo; `range` copia a Python
  (`range(n)`, `range(a, b)`, `range(a, b, paso)`); `lerp` también interpola puntos; `rng(semilla)` es `mulberry32` y devuelve una
  función con `.int`, `.range`, `.pick` y `.shuffle` (valores fijados por una prueba). `measure.text` devuelve la caja de los
  contornos (`w_mm`, `h_mm`) con `tlaku_mcp::design_ops::measure_text`, que comparte `to_spec` con `add_text`; una prueba
  comprueba que coincide con el ancho real a 0,01 mm. `doc.byLayer` no distingue mayúsculas.
- **La declaración no se lee sola en un archivo ajeno.** `script_inspect` evalúa el archivo (sin llamar a `run`) en el motor
  aislado; para no contradecir «abrir nunca ejecuta», un `.tlakuscript` abierto desde el disco espera a que la persona pulse
  «Leer parámetros» (o «Vista previa»). El código escrito en el editor o cargado de un ejemplo se lee solo, con retardo de 350 ms.
- **Valores recordados:** por nombre de script, en memoria, mientras la app esté abierta (`scriptsStore.remembered`). Al releer
  la declaración se conservan los que aún sirven (mismo tipo, opción existente).
- **«Ajustar»:** descarta la propuesta y devuelve el foco al formulario; «Descartar» sigue volviendo al diálogo con el código.
  Los dos conservan los valores, porque el diálogo solo se esconde mientras decides.
- **Ejemplos:** son archivos `apps/desktop/src/features/scripts/examples/*.tlakuscript` (una sola fuente: la interfaz los importa
  con `?raw` y `crates/tlaku-script/tests/examples.rs` los incluye). Cargar uno sobre un código con cambios pide una segunda pulsación.
- **Resaltado:** `highlight.ts` (una pasada, ~90 líneas) pinta una capa decorativa `aria-hidden` detrás del `textarea`, que queda
  nativo con el texto transparente; en modo de contraste forzado la capa se oculta y el campo se ve normal.
- **Modo simulado:** `api/mock/scriptDecl.ts` lee `params` como un literal (no ejecuta JavaScript) y valida como Rust.
- Pendiente de S2 que no se pudo verificar aquí: probar el formulario y el editor con un lector de pantalla real y en una
  tablet (S3); `axe` corre en jsdom sin contraste (los colores del resaltado usan tokens ya medidos en `contrast.test.ts`).

Alcance original de S2:

- `params` completo (7 tipos, validación y acotado en Rust, formulario en la interfaz, valores recordados por script en la sesión).
- `tlaku.geo`, `tlaku.measure.text`, `tlaku.rng`, `tlaku.doc.find/byLayer/selectionBounds`; el botón «Ajustar».
- Los tres ejemplos incluidos, resaltado mínimo del editor, columna en los errores si el motor la da.
- **Pruebas:** cada tipo de parámetro (rango, longitud, opción inválida, lista con vacías, default); rechazo de más de 24 parámetros;
  los **tres ejemplos** como pruebas con sus valores por omisión (rejilla 4×3 = 24 operaciones, texto en círculo, placas) y con
  valores máximos (rejilla 20×20 dentro del tope); `measure.text` coincide con el ancho real de `add_text` (misma fuente,
  tolerancia de 0,01 mm); `rng` con la misma semilla da lo mismo; formulario accesible (`axe`).

### S3: lo demás

- ~~**Proceso hijo** para ejecutar el motor (la propia app con un primer argumento nuevo, como `mcp`): muerte forzada, memoria
  acotada por el sistema, cuelgue sin tumbar la app. Pruebas: un script que cuelga el motor se mata y la app sigue; el hijo
  muerto no deja archivos.~~ **Hecho en la etapa A** (abajo).
- ~~**Tablet:** `script_run` y `script_inspect` en `ALLOWED` (tres sitios), la hoja de scripts en la tablet (abre, guarda en el
  dispositivo y ejecuta; no edita código). Pruebas de `dispatch`: está en la lista y el resto sigue prohibido; un cálculo a la vez.~~
  **Hecho en la etapa B** (abajo).
- ~~«Mis scripts» (carpeta propia de la app, con importar y exportar), `tlaku.doc.outline`, `importSvg` desde memoria, tamaño de la
  cama como dato de lectura (`tlaku.doc.bed_mm`), manual completo con una galería de recetas.~~ **Hecho en la etapa C** (abajo).
- Fuera de alcance incluso aquí: asincronía, módulos, persistencia entre corridas, red y archivos.

**Resultado S3, etapa A: el motor en un proceso hijo (hecho).** Decisiones y diferencias con lo pedido:

- **`worker.rs`** en `tlaku-script`: `Request`/`Response` (JSON, enum externo para no pasar el documento por un búfer
  intermedio), `serve` (el hijo), `run_in_child` y `run_in_child_cancellable` (el padre; la cancelación es una bandera
  `AtomicBool`, la app todavía no la usa) y `WorkerError`. `serve_unhardened` existe para probar la lógica dentro del proceso de pruebas
  (el `serve` real aplica las defensas y arma un temporizador que mata el proceso). El padre escribe y lee en hilos propios, así
  un hijo que no lee o no escribe no lo cuelga, y limita la respuesta a 64 MiB (si pasa, mata al hijo).
- **Ida y vuelta por JSON:** `ScriptMeta`, `ParamDecl`, `ErrorKind`, `ScriptError`, `Summary` y `ScriptRun` ganaron `Deserialize`.
  `ErrorKind` y `ScriptError` se leen a mano (`TooBig::what` es un `&'static str` y con `derive` obligaba a `'de: 'static`).
  `serde_json` con `float_roundtrip` en este crate: sin él los decimales volvían con un ulp de diferencia y el hijo no daba **lo
  mismo** que el motor en proceso (la prueba lo detectó).
- **Binario de pruebas `tlaku-script-worker`** (`src/bin/`): el mismo `serve` más modos de fallo que se eligen con el primer argumento
  (`hang`, `abort`, `exit7`, `garbage`, `huge`, `hang_after_reply`, `slow_ok`, `alloc`). No lo usa la app. **No se encontró** un
  script real que cuelgue el motor más allá del gancho: la regex catastrófica `/(a+)+$/` también la corta el gancho de
  QuickJS (prueba en `tests/limits.rs` y `tests/worker.rs`), así que el cuelgue nativo se simula con `hang`.
- **App:** `main.rs` reconoce `script-worker` (antes de `run()`: sin Tauri, sin ventana, sin instancia única). `script/run.rs` usa
  `current_exe()`; `compute_with` e `inspect_with` reciben el ejecutable y los argumentos (para las pruebas) y `script` pasó a
  `pub mod` para que `tests/script_worker.rs` lance el binario real de la app. Los textos nuevos
  (`desktop.script.worker_*`) están en `es` y `en`. La interfaz no cambia: mismas respuestas `ok`/`error`; los fallos del hijo
  vuelven como `error` sin línea.
- **Pruebas:** `tests/worker.rs` (14; 15 en Linux, con el tope de memoria), `tests/worker_files.rs` (el hijo no deja archivos con
  `TMPDIR` propio, ni respondiendo ni muerto), `src-tauri/tests/script_worker.rs` (6, contra el ejecutable de la app) y las de
  `script/tests.rs` (traducción de los fallos del hijo y que `run.rs` no llama al motor).
- **Sin verificar aquí:** el tope de memoria de Linux (`setrlimit`) y el Job Object de Windows (el de Windows se comprobó solo que
  compila para `x86_64-pc-windows-msvc` en un crate aparte; el del Linux no se compiló: no hay objetivo instalado); la ventana de consola de
  Windows (se pide `CREATE_NO_WINDOW`) y las tuberías de un ejecutable de subsistema «windows» como hijo; el comportamiento
  empaquetado (macOS .app, Flatpak, MSI). La prueba `the_system_memory_cap_stops_a_runaway_child` solo corre en Linux.

**Resultado S3, etapa B: scripts en la tablet (hecho).** Decisiones y diferencias con lo pedido:

- **Rust.** `script_inspect` y `script_run` entran a `ALLOWED` (los tres sitios: la lista, el brazo de `dispatch` y
  `the_list_is_exactly_this`) y a `REMOTE_COMMANDS` de `api/remote.ts`. Los atiende `script/remote.rs`, que **primero**
  revisa el tamaño (código ≤ 64 KiB, ≤ 5000 objetos con el mismo peso de curvas que `design_cut_preview`, ≤ 5000 ids de
  selección, ≤ 64 valores) y devuelve `status: "error"` con `desktop.script.remote_too_big`; después llama a las mismas
  funciones de la app, así que comparte el semáforo `BUSY` con la ventana de la PC (la segunda corrida recibe «Ya hay otro
  script en curso»). No hay rutas ni disco: no se tocó el motor, que no lee imágenes ni archivos.
- **Idioma (corrección de paso).** Los textos de `view`/`worker_view` se armaban dentro del `spawn_blocking`, donde el
  idioma por conexión de la tablet (`with_locale` es por hilo) no existe: un «se detuvo a la fuerza» habría salido en el
  idioma de la PC. `script_inspect` y `script_run` ahora capturan el idioma antes y lo reponen dentro del hilo (también
  beneficia a la PC: no cambia nada si no hay un idioma por conexión).
- **Pruebas de `dispatch`** (`design_remote/tests.rs`): una corrida con el turno tomado responde «en curso» en español y en
  inglés según el saludo de la tablet (también `script_inspect`); una petición demasiado grande (código, objetos) se rechaza
  sin lanzar el hijo; argumentos que no encajan o con `path` dan `bad_args`; otros nombres de scripts siguen `forbidden`.
  `the_list_is_exactly_this`, `every_registered_command_outside_the_list_is_rejected` y la regla de nombres sospechosos
  cubren el resto. **No hay prueba de la corrida feliz por el WebSocket**: ahí `current_exe` es el binario de pruebas y no
  sabe ser el hijo; el camino real del hijo ya lo prueba `src-tauri/tests/script_worker.rs`.
- **Interfaz** (`features/tablet/ScriptsSheet.tsx`, `tabletScripts.ts`): hoja «Scripts» en **Más** (icono `FileCode`).
  Reutiliza el estado de `features/scripts` (`useScripts`), `ScriptParams` (el mismo formulario, con controles de 44 px por
  CSS de `tablet.css`), `loadExample`/`inspectScript`, `diffDocuments`, `summarizeDiff` y `ProposalPreview`. Los ejemplos leen
  su formulario al elegirse (vienen con la app); un archivo **o uno guardado** solo carga el texto y pide «Leer parámetros»
  (un guardado pudo venir de un archivo ajeno: se trata igual). El código es un `textarea` de solo lectura.
- **Guardado en el dispositivo:** `localStorage` (`tlaku.tablet.scripts.v1`), máx. 20 scripts de 64 KiB y 512 KiB en total;
  guardar con el mismo nombre reemplaza; sin almacenamiento (modo privado) lo dice. «Borrar» pide una segunda pulsación.
  Nada de esto viaja a la computadora.
- **Vista previa y aplicar:** `script_run` por el canal de la tablet con el documento del almacén de la tablet, su
  selección y los valores; la propuesta se muestra con Ahora/Propuesta dentro de la hoja (no con `ProposalHost`, que es de la
  PC). **Aplicar** = `applyAgentDocument(doc, nombre, 'script')`, una sola entrada «Script: nombre»; si la revisión del
  diseño cambió mientras se miraba (la PC mandó un cambio), no se toca nada y se avisa que caducó; **Descartar** vuelve al
  formulario sin tocar nada. La sincronización con la PC es la de cualquier gesto.
- **Pruebas** (`ScriptsSheet.test.tsx`, 13): lista y `axe`, abrir un ejemplo/archivo no ejecuta (contadores del motor
  simulado), archivo demasiado grande, guardar/reabrir/reemplazar/borrar, vista previa con `values`, aplicar = una entrada
  y deshacer, caducidad, error con su línea, inglés y apertura desde «Más»; topes y almacenamiento corrupto de `tabletScripts`.
- **Sin verificar:** un iPad o Android reales (táctil, `<input type=file>` con `.tlakuscript`: iOS puede no ofrecer la
  extensión desconocida, por eso el filtro también acepta `.js`/`.txt`/texto), el diseño visual de la hoja en pantalla
  chica (solo CSS, sin captura) y la corrida real por el WebSocket de un diseño grande.

**Resultado S3, etapa C: «Mis scripts», `outline`, `importSvg`, `bed_mm` y la galería (hecho).** Decisiones y diferencias con lo pedido:

- **«Mis scripts»** (`src-tauri/src/script/mine.rs`): `<app_data_dir>/scripts/<nombre>.tlakuscript` (la de datos, como `autosave` y el
  historial de trabajos; las plantillas usan la de configuración). Cuatro comandos: `script_mine_list` (nombre, fecha y tamaño;
  **no** lee el contenido), `script_mine_load`, `script_mine_save` y `script_mine_delete`. **Importar y exportar no son
  comandos:** la interfaz combina el diálogo de archivos con `read_settings_backup` / `write_settings_backup` (que ya existían
  y ya tienen tope) y los comandos de arriba; así no hay comandos nuevos que reciban una ruta. El nombre se **sanea** (no se
  rechaza: `../../x` queda `_.._x`; vacío, error), 80 caracteres, nombres reservados de Windows con un `_` delante, 64 KiB de
  código (el tope del motor), 500 scripts, escritura atómica; un enlace simbólico o una carpeta dentro de la carpeta no cuenta
  (ni se lista, ni se lee, ni se borra). **Borrado normal con confirmación en la interfaz** (la app no tiene papelera). Abrir uno es
  como abrir del disco: `loadScriptText` (`fromFile`, sin inspeccionar) y espera a «Leer parámetros». Guardar sobre un nombre que ya
  existe (y no es el que se abrió de ahí) pide una segunda pulsación. Los cuatro **no** están en la lista de la tablet (la tablet
  tiene sus guardados en el dispositivo).
- **`tlaku.doc.outline(id, tol_mm)`** se calcula en Rust (`quickjs.rs::outline`) con `DesignObject::curves().flatten(tol)`, el mismo
  aplanado de la vista previa y de la salida a la máquina; el motor guarda un `Arc<Document>` (`EngineInput::document`; `None` al
  inspeccionar, donde todo da `null`). Devuelve un arreglo de contornos; **cada contorno es un arreglo de puntos `[x, y]` con la
  propiedad `closed`** (no `{ closed, points }`: así `outline(id)[0][0]` es un punto y `outline(id)[0].closed` dice si cierra; ojo
  que `JSON.stringify` no guarda esa propiedad). Redondeado a 0,0001 mm, en mm y Y hacia arriba, con el `transform` del objeto
  ya aplicado. Un contorno cerrado no repite el primer punto (un rectángulo da 4). Un id de grupo da los contornos de todos sus
  objetos; **un id desconocido da `null`** (como `find`). Tolerancia: 0,1 mm por omisión, se acota a 0,01–10 mm (por debajo se sube
  al mínimo); un valor que no es número positivo es error en la línea de la llamada. **Topes:** 100 000 puntos por llamada y
  200 000 por corrida, con un mensaje que dice que subas `tol_mm`; se comprueba contorno a contorno, antes de armar la respuesta.
  Es pura: no registra operaciones ni toca el documento (una prueba lo comprueba).
- **`importSvg` desde memoria.** Se agregó `tlaku_pipeline::import_svg_bytes_untrusted(&[u8], …)` (importa con `import_svg_sandboxed`, sin
  tocar el disco) y `tlaku_mcp::project::import_svg_text_named` + `svg_names::name_objects_bytes`; la rama `svg` de `ops/svg.rs`
  (que también usa el MCP) dejó de escribir un temporal. Lo que **cambia** para el MCP: un SVG recibido como texto que **solo** trae
  imágenes incrustadas ahora es un error claro (antes escribía las imágenes junto al temporal, que vivía en la carpeta temporal
  del sistema); con `path` sigue igual. Lo demás se conserva (curvas, un objeto por color, nombres por elemento, `at`, `layer`).
  Las imágenes que el SVG enlaza por ruta o `file:` se ignoran (no se leen). Desde el script, `path` es `BadOp` en la línea de la
  llamada (se rechaza en `register_op`, de Rust, no en el preludio); `svg` es obligatorio y de tipo texto; el tope de 4 MB es el del
  MCP, y el de 4 MiB de operaciones serializadas del motor corta antes. Devuelve el id (se inventa `s_N` si no lo da; con varios colores
  es el id del grupo, que vale para `transform`, `polarArray`, etc.). **No existen** `width_mm`/`height_mm` (el encargo los nombraba): para
  un tamaño se usa `transform` con `fit_into`, como hace la receta de la matriz polar.
- **`tlaku.doc.bed_mm`**: `[ancho, alto]` o `null`; solo esos dos números (nada del perfil). La interfaz lo saca del perfil activo del
  almacén (`features/scripts/bedMm.ts`; sin perfil, `null`; **no** cae en el perfil de reserva). La cama cruza al hijo en **su propio
  campo**: `Request::Run` ganó `#[serde(default)] bed_mm: Option<[f64; 2]>` (aditivo: un mensaje sin el campo se sigue entendiendo) y
  `handle` lo pasa a `run_script_full` (como `run_script_with` más la cama; `run_script_with` la llama con `None`). Nada viaja dentro
  de `values`: una clave `$tlaku_bed_mm` en `values` es una clave no declarada más. `EngineInput::with_bed` sanea: un valor no finito,
  cero, negativo o fuera de 1 mm–100 m se ignora y el script ve `null`. En la tablet sale del perfil que la tablet ya trae con el documento (`get_document` → `device`) y
  `script_run` por el canal acepta `bed_mm` opcional.
- **Galería** (`docs/manual/recetas/*.tlakuscript`, la única copia del código): 8 recetas (caja con encastres, rejilla de llaveros, marco
  que sigue el contorno, centrar en la cama, etiquetas numeradas, SVG en matriz polar, cruces de registro, puntos sobre el contorno).
  `tests/recipes.rs` corre las ocho con sus valores por omisión sobre un diseño de prueba, comprueba su resultado concreto (la caja:
  tamaños y que los dedos de cada unión son **complementarios** por punto dentro del contorno; el marco: caja ampliada en
  `separación + ancho`; el centrado: centro de la cama; los puntos: cantidad por perímetro) y que **los dos manuales traen cada
  receta tal cual** (copiada del archivo). La caja es abierta (sin tapa); su ajuste se razonó y se probó por geometría (dedos complementarios), no cortada ni armada en material.
- **Manual** (`06d-scripts.md`, es y en): contornos/SVG/cama, «Mis scripts», «Scripts en la tablet» (la etapa B solo lo tenía como una viñeta
  de «Problemas comunes»), la galería, límites nuevos y problemas comunes.
- **Pruebas nuevas:** `tests/s3c.rs` (23: rectángulo = 4 esquinas, círculo respeta la tolerancia, id desconocido/grupo, topes por llamada y
  por corrida, pura, cama, `importSvg` con `path`/imágenes enlazadas/solo imágenes incrustadas/4 MB/sin temporal, igual que el MCP),
  `tests/safety.rs` (`ops_match_op_enum` ya incluye `importSvg`, `tlaku_doc_is_exactly_this`), `tests/recipes.rs` (12),
  `script/mine.rs` (6: nombres raros, tope, enlaces, 500), `tests/script_worker.rs` (la cama por el hijo real),
  `ScriptsMine.test.tsx` (12) y una en `ScriptsSheet.test.tsx`.
- **Sin verificar:** «Mis scripts» con el diálogo nativo de archivos en una app empaquetada (el modo simulado reutiliza el último
  archivo); nombres con caracteres raros en Windows de verdad (solo el saneado en macOS); una caja de la galería cortada en material;
  la interfaz en una pantalla estrecha (solo CSS, sin captura).

## 10. Riesgos y qué se queda fuera

| Riesgo | Mitigación |
|---|---|
| `rquickjs` no compila en un objetivo (Windows MSVC figura como experimental; macOS aarch64 sin estado de prueba en su README) | S1-0 lo averigua **antes** de escribir código; fallback a Boa detrás del mismo trait, con los límites de tiempo y memoria pasando al proceso hijo |
| Un error de memoria en el C de QuickJS tumba la app | Contexto mínimo, límites, y proceso hijo en S3; si las pruebas de S1 muestran un corte que no responde, el proceso hijo sube a S1 |
| Una operación de Rust (booleana enorme) no se interrumpe | Tope de objetos y puntos, comprobación entre operaciones, proceso hijo |
| El contrato se vuelve público y se rompe | `api: 1` desde el principio; un script con una versión mayor no corre y avisa; los cambios solo suman |
| `Batch` fuerza el tope de 200 del MCP | `parse_ops` recibe el tope; se mide el costo de 1000 operaciones en S1 |
| Scripts de terceros con mala intención | Nunca se ejecutan solos, sandbox, vista previa obligatoria y un solo Deshacer |

**Fuera de este diseño:** que el agente del MCP ejecute scripts (ya tiene `apply_ops`), una tienda de scripts, scripts dentro
del documento, edición de código en la tablet, depurador paso a paso.

## Fuentes

- crates.io `boa_engine`: <https://crates.io/api/v1/crates/boa_engine> (0.22.0, 2026-08-28, Unlicense OR MIT).
- crates.io `rquickjs`: <https://crates.io/api/v1/crates/rquickjs> (0.15.0, 2026-11-27, MIT).
- `RuntimeLimits` de Boa (iteraciones, recursión, pila; sin tiempo ni memoria): <https://docs.rs/boa_engine/latest/boa_engine/vm/struct.RuntimeLimits.html>; `Context` de Boa 0.22 (`!Send`, sin gancho de interrupción): <https://docs.rs/boa_engine/0.22.0/boa_engine/context/struct.Context.html>; discusión de un tope por segundos: <https://github.com/boa-dev/boa/discussions/3238>; README: <https://github.com/boa-dev/boa>.
- `Runtime` de rquickjs (`set_memory_limit`, `set_max_stack_size`, `set_interrupt_handler`): <https://docs.rs/rquickjs/latest/rquickjs/runtime/struct.Runtime.html>; README y objetivos: <https://github.com/DelSkayn/rquickjs>.
- QuickJS (licencia MIT, versión 2026-06-04, 367 KiB de «hola», test262): <https://bellard.org/quickjs/>.
- Sin verificar y a medir en S1-0: tamaño del binario con cada motor, compilación en cada objetivo de `release.yml`, entrega de columna en los errores de QuickJS, nombres exactos de los intrínsecos de `rquickjs`.
