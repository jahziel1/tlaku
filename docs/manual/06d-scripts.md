# Scripts de diseño

Un **script** es un programa corto en JavaScript que arma figuras y textos por ti: una rejilla de agujeros, letras en círculo, una placa con varios nombres. Lo escribes (o lo recibes de otra persona), ajustas sus valores en un formulario, pulsas **Vista previa**, ves qué haría y decides si lo aplicas.

> **Ojo:** un script **solo diseña. Nunca toca la máquina:** no puede conectarla, moverla, enmarcar ni iniciar un trabajo, y tampoco leer ni escribir archivos ni usar internet. Eso no depende de una revisión: esas funciones simplemente no existen dentro del script.

## Antes de empezar: lo que debes saber

- **Nada se ejecuta solo.** Abrir el diálogo, abrir un archivo `.tlakuscript` o hacerle doble clic **no ejecuta nada**. El script corre únicamente cuando pulsas **Vista previa**.
- **Revisa el código de un script ajeno** antes de ejecutarlo, como con cualquier programa. Al abrir un archivo, Tlaku te lo recuerda y **no lee ni sus parámetros** hasta que pulses **Leer parámetros**.
- **Corre aislado:** sin internet, sin archivos, con un máximo de **2 segundos** y de memoria. Si se pasa o se equivoca, ves el error con su línea y tu diseño no cambia.
- **Tú decides:** el resultado se muestra en la misma ventana Antes / Propuesta que usa el servidor MCP. Aplicar hace **un solo paso** en el historial («Script: …»): un **Deshacer** quita todo. Descartar no cambia nada.
- Si cambias el diseño mientras miras la propuesta, esta **caduca** y vuelves a pulsar Vista previa. Con un trabajo en curso desde esa pestaña no se puede aplicar.

## Paso a paso

1. Ve a **Herramientas > Scripts de diseño…**. La primera vez trae un script mínimo; con los botones de **Ejemplos** cargas la rejilla numerada, el texto en círculo o las placas con nombres.
2. Si el script declara **parámetros**, aparece su **formulario** encima del código. Cambia los valores que quieras; Tlaku recuerda los de cada script mientras la app siga abierta, y **Valores originales** los devuelve a los del autor.
3. O escribe o pega tu propio script. A la izquierda ves los números de línea y el código sale con colores (palabras clave, textos, números y comentarios). Al dejar de escribir, el formulario se vuelve a leer solo.
4. Si hay objetos seleccionados, el script los ve (`tlaku.doc.selection`); si no, ve todo el diseño.
5. Pulsa **Vista previa**. Aparece la ventana Antes / Propuesta con lo nuevo resaltado.
6. **Aplicar**, **Ajustar** o **Descartar**. Al aplicar, el diálogo se cierra. **Ajustar** descarta la propuesta y te devuelve al formulario con tus valores para cambiarlos y probar otra vez; **Descartar** vuelve a tu código sin tocar nada.
7. **Guardar…** deja el código en un archivo `.tlakuscript` (texto UTF-8) y **Abrir…** lo carga de nuevo. Para tener tus scripts a mano sin buscar archivos, usa **Mis scripts** (abajo).

Si algo falla, el mensaje dice la **línea y la columna** y esa línea se marca en rojo en el editor. Si el código ni siquiera deja leer los parámetros, lo avisa bajo los ejemplos sin marcar nada como error del script.

## Cómo es un script

```js
tlaku.script({
  api: 1,
  name: 'Fila de círculos',
  description: 'Cinco círculos de 10 mm separados 15 mm.',
  params: {
    count: { type: 'integer', label: 'Cuántos', default: 5, min: 1, max: 50 },
    gap:   { type: 'number', label: 'Separación', unit: 'mm', default: 15, min: 11, max: 100 },
  },
  run(p) {
    const { ops } = tlaku;
    for (let i = 0; i < p.count; i++) {
      ops.addShape({ shape: 'circle', at: [10 + i * p.gap, 10], d_mm: 10 });
    }
  },
});
```

- Un archivo define **un** script con `tlaku.script({ api, name, description, params, run })`. Sin esa llamada, o con dos, da error. `params` es opcional; `name_en` y `description_en` también, por si el script se comparte en inglés.
- Las medidas van en **milímetros**; el origen está **abajo a la izquierda** y **Y crece hacia arriba**.
- `run(p)` recibe en `p` los valores del formulario, ya validados.
- `tlaku.doc` es el diseño **de solo lectura**: `layers`, `objects`, `selection`, `bounds_mm`, la cama de la máquina `bed_mm` y la función `outline(id, tol_mm)` (ver abajo).
- `tlaku.ops.*` son las operaciones de diseño. Son las mismas del servidor MCP (`tlaku_apply_ops`): `addShape`, `addText`, `transform`, `boolean`, `offset`, `morph`, `flatten`, `close`, `delete`, `duplicate`, `setLayer`, `simplify`, `removeSmall`, `bridges`, `split`, `fillHoles`, `polarArray`, `rename`, `group`, `ungroup` e `importSvg` (el SVG va como **texto**, ver abajo). Cada una devuelve el id de lo que crea, para usarlo en la siguiente.
- `addText` acepta, además de `text`, `size_mm`, `at`, `align`, `valign`, `font`, `bold`, `italic`, `letter_spacing_mm` y `line_spacing`, la **dirección** del texto y el **kerning manual**, igual que el panel de texto: `direction: 'auto' | 'ltr' | 'rtl'` (árabe y hebreo se escriben en orden lógico y el motor los reordena) y `kerning: { pairs: [{ pair: 'AV', value: -80 }], gaps: [{ index: 3, value: 25 }] }`, con valores en milésimas de em de -1000 a 1000 (negativo acerca las letras); `pair` son exactamente dos caracteres (hasta 200 pares) y `index` es la posición del carácter que va después del hueco, de 1 en adelante (hasta 500 huecos). Un valor fuera de rango o un campo desconocido es un error en la línea de la llamada. La fuente por omisión (de un trazo) no trae letras árabes ni hebreas: elige una con `font`.
- El orden de las operaciones importa; todas se aplican juntas o ninguna.

## Parámetros

Cada parámetro tiene `type`, `label` (el rótulo del formulario), `default` y, opcionalmente, `label_en` (el rótulo cuando la interfaz está en inglés). Hasta **24** por script.

| `type` | `run` recibe | Campos propios |
|---|---|---|
| `number` | un número | `min`, `max`, `step`, `unit` (solo una etiqueta, por ejemplo `'mm'`) |
| `integer` | un entero | `min`, `max` |
| `text` | un texto | `max_length` (200 por omisión) |
| `list` | un arreglo de textos (una línea por elemento, sin líneas vacías) | `max_items` (100), `max_length` (200) |
| `bool` | `true` o `false` | |
| `choice` | uno de los `value` de `options` | `options: [{ value, label, label_en }]` |
| `layer` | un nombre de capa (existente o por crear) | `default` es obligatorio |

**Tlaku valida y acota los valores antes de llamar a `run`:** un número fuera de rango se recorta a `min`/`max`, un entero se redondea, un texto se corta a `max_length`, una lista pierde las líneas vacías y se corta a `max_items`, y una capa vacía vale como su `default`. El script nunca ve un valor fuera de lo que declaró. Un error en la declaración (un tipo desconocido, un `default` fuera de rango, un campo mal escrito) se marca en la línea de `tlaku.script`.

## Ayudas que trae el script

Todas son funciones puras: no tocan nada y no cambian entre una vista previa y la siguiente.

| Ayuda | Para qué |
|---|---|
| `tlaku.geo.polar(cx, cy, r, grados)` | `[x, y]` del punto sobre un círculo (grados en sentido antihorario desde +X) |
| `tlaku.geo.grid(cols, filas, dx, dy)` | arreglo de `{ i, col, row, x, y }`; `row` crece hacia arriba (hasta 20 000 celdas) |
| `tlaku.geo.rotate([x, y], grados, [cx, cy])` | gira un punto alrededor de otro (por omisión el origen) |
| `tlaku.geo.lerp(a, b, t)` | interpola entre dos números o dos puntos |
| `tlaku.geo.range(n)`, `range(a, b)`, `range(a, b, paso)` | lista de números (hasta 100 000) |
| `tlaku.geo.round(n, decimales)` | redondea |
| `tlaku.geo.bboxUnion(...cajas)`, `bboxCenter(caja)` | caja que envuelve varias cajas `[x0, y0, x1, y1]` y su centro |
| `tlaku.measure.text(texto, { size_mm, font, bold, italic, letter_spacing_mm, direction, kerning })` | `{ w_mm, h_mm }`: la caja que tendría ese texto con `addText` (el mismo motor de texto; `direction` y `kerning` son los de `addText`; hasta 500 llamadas y 2000 caracteres) |
| `tlaku.rng(semilla)` | generador con semilla: `r()` da un número en [0, 1); `r.int(a, b)`, `r.range(a, b)`, `r.pick(lista)` y `r.shuffle(lista)`. La misma semilla da siempre lo mismo |
| `tlaku.doc.find(id)` | el objeto con ese id, o `null` |
| `tlaku.doc.byLayer(nombre)` | los objetos de una capa (sin distinguir mayúsculas) |
| `tlaku.doc.selectionBounds()` | la caja de lo seleccionado, o `null` si no hay selección |
| `tlaku.doc.outline(id, tol_mm)` | los contornos de un objeto (o de un grupo), en mm y con Y hacia arriba, aplanados con la tolerancia (por omisión 0,1 mm; entre 0,01 y 10): un arreglo de contornos, cada uno un arreglo de puntos `[x, y]` con la propiedad `closed` (`true` si cierra). `null` si el id no existe. Un rectángulo da 4 esquinas. Solo lee: no cambia el diseño |
| `tlaku.doc.bed_mm` | `[ancho, alto]` de la cama del perfil de máquina activo, o `null` si no hay perfil. Solo esos dos números: nada más de la máquina |

## Contornos, SVG y la cama

**`tlaku.doc.outline(id, tol_mm)`** devuelve los puntos del contorno de un objeto ya dibujado, para que un script lo mida, lo recorra o lo copie:

```js
const [contorno] = tlaku.doc.outline(tlaku.doc.selection[0], 0.1);
contorno.closed;        // true si el contorno cierra
contorno[0];            // [x, y] del primer punto, en mm
```

El tope es de **100 000 puntos por llamada y 200 000 por corrida**; si se pasa, el error dice que subas `tol_mm`. Una tolerancia menor da más puntos y una más alta, menos. Un id de grupo da los contornos de todos sus objetos.

**`tlaku.ops.importSvg({ svg, id, at, layer, one_object_per_element })`** importa un SVG que **va dentro del script como texto** (hasta 4 MB). Un script no toca el disco, así que `path` no se acepta (error en la línea de la llamada) y las imágenes que el SVG enlace por ruta (`<image href="...">`) se ignoran: solo valen las incrustadas, y un SVG que **solo** trae imágenes incrustadas no se puede importar desde un script. Devuelve el id (o el id del grupo, si el SVG trae varios colores) para encadenar `transform`, `polarArray`, etc. Para darle un tamaño usa `transform` con `fit_into`.

**`tlaku.doc.bed_mm`** es el ancho y el alto de la cama del **perfil de máquina activo** (en la tablet, el que ya conoce del diseño), o `null` si no hay perfil. Sirve para centrar o repartir sobre la cama; un script no recibe ninguna otra cosa de la máquina.

## Mis scripts

En el diálogo, la sección **Mis scripts** lista lo que guardaste en la carpeta propia de Tlaku (`scripts`, dentro de la carpeta de datos de la app, solo en esta computadora).

- **Guardar en Mis scripts:** deja una copia del código del editor con el nombre que escribas. El nombre se limpia (sin carpetas ni caracteres que algún sistema rechace) y el código puede pesar hasta **64 KiB**. Si ya existe uno con ese nombre, pide una segunda pulsación para reemplazarlo.
- **Abrir:** pulsa el nombre. Se trata como **código ajeno**: se carga con el aviso de revisarlo, sin leer sus parámetros ni ejecutarlo, hasta que pulses **Leer parámetros** (igual que al abrir un archivo del disco).
- **Importar…:** copia un archivo `.tlakuscript` que elijas a Mis scripts; **no** lo carga ni lo ejecuta. **Exportar…** (junto a cada nombre) lo guarda donde elijas.
- **Borrar:** quita el archivo (no hay papelera) y pide una segunda pulsación.

La lista solo muestra nombres: la descripción de un script aparece cuando lo abres y lees sus parámetros.

## Scripts en la tablet

Si usas Tlaku desde una tablet (**Más → Scripts**), puedes abrir los tres ejemplos, abrir un archivo `.tlakuscript` del dispositivo o uno guardado en él (hasta 20 scripts de 64 KiB, guardados solo en la tablet), ajustar los parámetros y pulsar **Vista previa**. El script **corre en la computadora**, aislado y con los mismos límites, y la tablet muestra la propuesta; al aplicar, queda un solo paso de historial. El código se ve pero **no se edita** en la tablet, y como en la computadora, abrir un archivo no ejecuta nada. Si tu diseño es muy grande para correr un script desde la tablet, te pide hacerlo en la computadora. Ver «Diseñar desde una tablet».

## Los tres ejemplos incluidos

- **Rejilla numerada:** columnas × filas de cuadrados con su número grabado al centro (hasta 20 × 20 = 800 operaciones).
- **Texto en círculo:** reparte las letras de un texto sobre un arco, cada una girada hacia el centro, con su aro opcional.
- **Placas con nombres:** una placa por cada nombre de la lista, tan ancha como lo pida el texto (usa `tlaku.measure.text`), con su agujero para colgar.

Son archivos `.tlakuscript` normales: cárgalos, mira cómo están hechos y cámbialos.

## Galería de recetas

Ocho scripts cortos, **probados** (cada uno corre en las pruebas de Tlaku con sus valores por omisión). Copia el que te sirva en el diálogo de Scripts, ajusta los valores y pulsa **Vista previa**; los comentarios del código están en español. Las recetas que usan la selección piden que selecciones algo antes.

### 1. Caja abierta con encastres

Base y cuatro paredes con dedos que encajan, a partir de las medidas **exteriores** y el grosor del material. Cada borde se calcula con una cantidad impar de dedos; en cada unión, lo que es hueco en una pieza es dedo en la otra. Las piezas salen en fila, separadas, listas para cortar. Enseña a armar contornos con `polygon` y `points`.

```js
tlaku.script({
  api: 1,
  name: 'Caja abierta con encastres',
  name_en: 'Open box with finger joints',
  description: 'Base y cuatro paredes con dedos que encajan, a partir de las medidas exteriores.',
  description_en: 'A base and four walls with interlocking fingers, from the outer measurements.',
  params: {
    width:  { type: 'number', label: 'Ancho', label_en: 'Width', unit: 'mm', default: 80, min: 30, max: 400 },
    depth:  { type: 'number', label: 'Fondo', label_en: 'Depth', unit: 'mm', default: 60, min: 30, max: 400 },
    height: { type: 'number', label: 'Alto', label_en: 'Height', unit: 'mm', default: 40, min: 20, max: 300 },
    thick:  { type: 'number', label: 'Grosor del material', label_en: 'Material thickness', unit: 'mm', default: 3, min: 1, max: 12 },
    finger: { type: 'number', label: 'Ancho aproximado de cada dedo', label_en: 'Approximate finger width', unit: 'mm', default: 10, min: 4, max: 40 },
    gap:    { type: 'number', label: 'Separación entre piezas', label_en: 'Space between pieces', unit: 'mm', default: 4, min: 1, max: 30 },
    layer:  { type: 'layer', label: 'Capa de corte', label_en: 'Cut layer', default: 'Corte' },
  },
  run(p) {
    const { ops, geo } = tlaku;
    const t = p.thick;
    // Cantidad impar de dedos para que las dos puntas de cada borde queden iguales.
    const cells = (len) => Math.max(3, 2 * Math.round((len / p.finger - 1) / 2) + 1);
    // Puntos de un borde que va de a a b. `inward` apunta hacia el interior de la pieza.
    // 'E': macizo en las posiciones pares; 'O': macizo en las impares (el hueco se corta t de profundidad).
    const edge = (a, b, inward, kind) => {
      if (kind === null) return [a];
      const n = cells(Math.hypot(b[0] - a[0], b[1] - a[1]));
      const out = [];
      for (let i = 0; i < n; i++) {
        const s = geo.lerp(a, b, i / n);
        const e = geo.lerp(a, b, (i + 1) / n);
        const notch = kind === 'E' ? i % 2 === 1 : i % 2 === 0;
        if (notch) out.push(s, [s[0] + inward[0] * t, s[1] + inward[1] * t], [e[0] + inward[0] * t, e[1] + inward[1] * t], e);
        else out.push(s, e);
      }
      return out;
    };
    let x = 0;
    const panel = (id, w, h, kinds) => {
      const pts = [
        ...edge([0, 0], [w, 0], [0, 1], kinds[0]),
        ...edge([w, 0], [w, h], [-1, 0], kinds[1]),
        ...edge([w, h], [0, h], [0, -1], kinds[2]),
        ...edge([0, h], [0, 0], [1, 0], kinds[3]),
      ];
      // Sin puntos repetidos seguidos.
      const clean = pts.filter((q, i) => i === 0 || Math.hypot(q[0] - pts[i - 1][0], q[1] - pts[i - 1][1]) > 1e-9);
      ops.addShape({ id, shape: 'polygon', points: clean, at: [x, 0], layer: p.layer });
      x += w + p.gap;
    };
    panel('base', p.width, p.depth, ['E', 'E', 'E', 'E']);
    panel('frente', p.width, p.height, ['O', 'E', null, 'E']);
    panel('fondo', p.width, p.height, ['O', 'E', null, 'E']);
    panel('izquierda', p.depth, p.height, ['O', 'O', null, 'O']);
    panel('derecha', p.depth, p.height, ['O', 'O', null, 'O']);
  },
});
```

### 2. Rejilla de llaveros con nombres de una lista

Un llavero por nombre, todos del tamaño del nombre más largo (con `tlaku.measure.text`) y acomodados con `tlaku.geo.grid`. Enseña los parámetros de tipo `list` y la rejilla.

```js
tlaku.script({
  api: 1,
  name: 'Rejilla de llaveros',
  name_en: 'Key-tag grid',
  description: 'Un llavero por nombre de la lista, todos del mismo tamaño y acomodados en una rejilla.',
  description_en: 'One key tag per name in the list, all the same size, laid out on a grid.',
  params: {
    names:  { type: 'list', label: 'Nombres (uno por línea)', label_en: 'Names (one per line)', default: ['Ana', 'Luis', 'Marta', 'Pedro', 'Sofía'], max_items: 60 },
    cols:   { type: 'integer', label: 'Columnas', label_en: 'Columns', default: 3, min: 1, max: 10 },
    text:   { type: 'number', label: 'Altura del texto', label_en: 'Text height', unit: 'mm', default: 7, min: 2, max: 30 },
    gap:    { type: 'number', label: 'Separación', label_en: 'Gap', unit: 'mm', default: 4, min: 1, max: 30 },
    cut:    { type: 'layer', label: 'Capa de corte', label_en: 'Cut layer', default: 'Corte' },
    engrave: { type: 'layer', label: 'Capa del texto', label_en: 'Text layer', default: 'Grabado' },
  },
  run(p) {
    const { ops, geo, measure } = tlaku;
    if (p.names.length === 0) throw new Error('Escribe al menos un nombre. / Type at least one name.');
    const hole = 4;
    const margin = 4;
    // Todos del ancho del nombre más largo, para que la rejilla quede pareja.
    const widest = Math.max(...p.names.map((n) => measure.text(n, { size_mm: p.text }).w_mm));
    const w = widest + hole + 3 * margin;
    const h = Math.max(p.text + 2 * margin, hole + 2 * margin);
    const rows = Math.ceil(p.names.length / p.cols);
    const cells = geo.grid(p.cols, rows, w + p.gap, h + p.gap);
    p.names.forEach((name, i) => {
      const c = cells[i];
      ops.addShape({ shape: 'rounded_rect', at: [c.x, c.y], w_mm: w, h_mm: h, r_mm: Math.min(3, h / 3), layer: p.cut });
      ops.addShape({ shape: 'circle', at: [c.x + margin + hole / 2, c.y + h / 2], d_mm: hole, layer: p.cut });
      ops.addText({ text: name, size_mm: p.text, at: [c.x + 2 * margin + hole, c.y + h / 2], valign: 'middle', layer: p.engrave });
    });
  },
});
```

### 3. Marco que sigue el contorno de la selección

Selecciona **un objeto cerrado** y el script lee su contorno con `tlaku.doc.outline`, lo copia como un polígono y calcula dos desfases (`offset`); el marco es la diferencia entre ambos (`boolean`). Sigue la forma real, no su caja. La tolerancia del contorno es un parámetro.

```js
tlaku.script({
  api: 1,
  name: 'Marco que sigue el contorno',
  name_en: 'Frame that follows the outline',
  description: 'Rodea el primer objeto seleccionado con un marco del mismo contorno, separado y con el ancho que elijas.',
  description_en: 'Surrounds the first selected object with a frame that follows its outline, spaced and as wide as you choose.',
  params: {
    gap:   { type: 'number', label: 'Separación al objeto', label_en: 'Distance to the object', unit: 'mm', default: 2, min: 0.2, max: 50 },
    width: { type: 'number', label: 'Ancho del marco', label_en: 'Frame width', unit: 'mm', default: 3, min: 0.5, max: 50 },
    tol:   { type: 'number', label: 'Tolerancia del contorno', label_en: 'Outline tolerance', unit: 'mm', default: 0.1, min: 0.02, max: 2 },
    layer: { type: 'layer', label: 'Capa del marco', label_en: 'Frame layer', default: 'Corte' },
  },
  run(p) {
    const { ops, doc } = tlaku;
    const id = doc.selection[0];
    if (id === undefined) throw new Error('Selecciona un objeto cerrado primero. / Select a closed object first.');
    const contours = (doc.outline(id, p.tol) || []).filter((c) => c.closed && c.length >= 3);
    if (contours.length === 0) throw new Error('El objeto no tiene un contorno cerrado. / The object has no closed outline.');
    // Una copia plana del contorno (con la tolerancia pedida) sobre la que se calculan los dos desfases.
    const copies = contours.map((c) => ops.addShape({ shape: 'polygon', points: c.map((q) => [q[0], q[1]]), layer: p.layer }));
    const outer = ops.offset({ ids: copies, distance_mm: p.gap + p.width, join: 'round', keep_inputs: true });
    const inner = ops.offset({ ids: copies, distance_mm: p.gap, join: 'round', keep_inputs: true });
    ops.boolean({ kind: 'difference', a: [outer], b: [inner], layer: p.layer });
    ops.delete({ ids: copies });
  },
});
```

### 4. Centrar en la cama

Mueve la selección (o todo el diseño) al centro de la cama de la máquina activa, o a su esquina inferior izquierda, con `tlaku.doc.bed_mm`. Sin perfil de máquina, `bed_mm` es `null` y el script lo dice en vez de inventar una cama.

```js
tlaku.script({
  api: 1,
  name: 'Centrar en la cama',
  name_en: 'Center on the bed',
  description: 'Mueve la selección (o todo el diseño) al centro de la cama de la máquina activa.',
  description_en: 'Moves the selection (or the whole design) to the center of the active machine bed.',
  params: {
    where: {
      type: 'choice', label: 'Dónde', label_en: 'Where', default: 'center',
      options: [
        { value: 'center', label: 'Al centro', label_en: 'To the center' },
        { value: 'corner', label: 'A la esquina inferior izquierda', label_en: 'To the bottom-left corner' },
      ],
    },
  },
  run(p) {
    const { ops, doc, geo } = tlaku;
    if (doc.bed_mm === null) throw new Error('No hay un perfil de máquina activo, no se conoce la cama. / No active machine profile, the bed size is unknown.');
    const box = doc.selection.length > 0 ? doc.selectionBounds() : doc.bounds_mm;
    if (box === null) throw new Error('No hay nada que mover. / Nothing to move.');
    const ids = doc.selection.length > 0 ? doc.selection : doc.objects.map((o) => o.id);
    const [w, h] = doc.bed_mm;
    const [cx, cy] = geo.bboxCenter(box);
    const move = p.where === 'center' ? [w / 2 - cx, h / 2 - cy] : [-box[0], -box[1]];
    ops.transform({ ids, move_mm: [geo.round(move[0], 3), geo.round(move[1], 3)] });
  },
});
```

### 5. Etiquetas numeradas en serie

Un prefijo y un número con ceros a la izquierda (`PIEZA-001`, `PIEZA-002`…), con el primer número, la cantidad y las cifras que elijas. Enseña `String.padStart` y cómo medir el texto más largo antes de dibujar.

```js
tlaku.script({
  api: 1,
  name: 'Etiquetas numeradas en serie',
  name_en: 'Numbered label series',
  description: 'Etiquetas con un prefijo y un número con ceros a la izquierda (PIEZA-001, PIEZA-002...).',
  description_en: 'Labels with a prefix and a zero-padded number (PART-001, PART-002...).',
  params: {
    prefix: { type: 'text', label: 'Prefijo', label_en: 'Prefix', default: 'PIEZA-', max_length: 20 },
    start:  { type: 'integer', label: 'Primer número', label_en: 'First number', default: 1, min: 0, max: 99999 },
    count:  { type: 'integer', label: 'Cuántas', label_en: 'How many', default: 12, min: 1, max: 100 },
    digits: { type: 'integer', label: 'Cifras', label_en: 'Digits', default: 3, min: 1, max: 6 },
    cols:   { type: 'integer', label: 'Columnas', label_en: 'Columns', default: 4, min: 1, max: 10 },
    text:   { type: 'number', label: 'Altura del texto', label_en: 'Text height', unit: 'mm', default: 5, min: 2, max: 30 },
    cut:    { type: 'layer', label: 'Capa de corte', label_en: 'Cut layer', default: 'Corte' },
    engrave: { type: 'layer', label: 'Capa del texto', label_en: 'Text layer', default: 'Grabado' },
  },
  run(p) {
    const { ops, geo, measure } = tlaku;
    const label = (i) => p.prefix + String(p.start + i).padStart(p.digits, '0');
    const w = measure.text(label(p.count - 1), { size_mm: p.text }).w_mm + 8;
    const h = p.text + 6;
    const cells = geo.grid(p.cols, Math.ceil(p.count / p.cols), w + 3, h + 3);
    geo.range(p.count).forEach((i) => {
      const c = cells[i];
      ops.addShape({ shape: 'rounded_rect', at: [c.x, c.y], w_mm: w, h_mm: h, r_mm: 1.5, layer: p.cut });
      ops.addText({ text: label(i), size_mm: p.text, at: [c.x + w / 2, c.y + h / 2], align: 'center', valign: 'middle', layer: p.engrave });
    });
  },
});
```

### 6. Importar un SVG y repetirlo en matriz polar

Importa un SVG que va **dentro del script** (`tlaku.ops.importSvg`), lo ajusta a un tamaño y lo repite alrededor del origen con `polarArray`. Cambia el texto de `svg` por el tuyo.

```js
tlaku.script({
  api: 1,
  name: 'SVG repetido en matriz polar',
  name_en: 'SVG repeated in a polar array',
  description: 'Importa un SVG que va dentro del script (cámbialo por el tuyo) y lo repite alrededor de un centro.',
  description_en: 'Imports an SVG that lives inside the script (replace it with yours) and repeats it around a center.',
  params: {
    count:  { type: 'integer', label: 'Cuántas copias en total', label_en: 'Copies in total', default: 8, min: 2, max: 60 },
    radius: { type: 'number', label: 'Distancia al centro', label_en: 'Distance to the center', unit: 'mm', default: 30, min: 5, max: 300 },
    size:   { type: 'number', label: 'Tamaño de cada pieza', label_en: 'Size of each piece', unit: 'mm', default: 20, min: 3, max: 200 },
    layer:  { type: 'layer', label: 'Capa', label_en: 'Layer', default: 'Grabado' },
  },
  run(p) {
    const { ops } = tlaku;
    // Un pétalo de ejemplo. Pega aquí tu propio SVG (hasta unos 60 KiB junto con el resto del script).
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="40mm" viewBox="0 0 20 40">' +
      '<path d="M10 0 C20 12 20 28 10 40 C0 28 0 12 10 0 Z" fill="#000000"/></svg>';
    const id = ops.importSvg({ svg, id: 'pieza', layer: p.layer, at: [0, 0] });
    // La pieza se ajusta al tamaño pedido y se coloca a `radius` del origen; luego se gira todo alrededor del origen.
    ops.transform({ ids: id, fit_into: [-p.size / 4, p.radius, p.size / 2, p.size] });
    ops.polarArray({ ids: id, count: p.count, center_mm: [0, 0] });
  },
});
```

### 7. Cruces de registro en las esquinas

Pone una cruz pequeña en cada esquina de la caja de la selección (o del diseño) con `tlaku.doc.selectionBounds()` y `tlaku.doc.bounds_mm`. Sirve para alinear una pieza que vuelve a la máquina.

```js
tlaku.script({
  api: 1,
  name: 'Cruces de registro en las esquinas',
  name_en: 'Registration crosses at the corners',
  description: 'Pone una cruz pequeña en cada esquina de la caja de la selección (o del diseño), a una distancia que eliges.',
  description_en: 'Puts a small cross at each corner of the selection (or design) box, at a distance you choose.',
  params: {
    offset: { type: 'number', label: 'Distancia a la caja', label_en: 'Distance to the box', unit: 'mm', default: 5, min: 0, max: 100 },
    size:   { type: 'number', label: 'Largo de cada cruz', label_en: 'Length of each cross', unit: 'mm', default: 6, min: 1, max: 30 },
    layer:  { type: 'layer', label: 'Capa', label_en: 'Layer', default: 'Marcas' },
  },
  run(p) {
    const { ops, doc } = tlaku;
    const box = doc.selection.length > 0 ? doc.selectionBounds() : doc.bounds_mm;
    if (box === null) throw new Error('No hay nada que enmarcar. / Nothing to frame.');
    const k = p.size / 2;
    const [x0, y0, x1, y1] = [box[0] - p.offset, box[1] - p.offset, box[2] + p.offset, box[3] + p.offset];
    for (const [x, y] of [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]) {
      ops.addShape({ shape: 'polygon', points: [[x - k, y], [x + k, y]], closed: false, layer: p.layer });
      ops.addShape({ shape: 'polygon', points: [[x, y - k], [x, y + k]], closed: false, layer: p.layer });
    }
  },
});
```

### 8. Puntos a lo largo de un contorno

Reparte círculos pequeños a intervalos iguales sobre el contorno del primer objeto seleccionado, recorriendo los puntos de `tlaku.doc.outline`. Si saldrían más de 900 puntos, avisa en vez de pasarse del tope de operaciones.

```js
tlaku.script({
  api: 1,
  name: 'Puntos a lo largo del contorno',
  name_en: 'Dots along the outline',
  description: 'Reparte círculos pequeños a intervalos iguales sobre el contorno del primer objeto seleccionado.',
  description_en: 'Spreads small circles at equal intervals along the outline of the first selected object.',
  params: {
    step:  { type: 'number', label: 'Separación entre puntos', label_en: 'Distance between dots', unit: 'mm', default: 8, min: 1, max: 100 },
    dot:   { type: 'number', label: 'Diámetro de cada punto', label_en: 'Dot diameter', unit: 'mm', default: 2, min: 0.5, max: 20 },
    layer: { type: 'layer', label: 'Capa', label_en: 'Layer', default: 'Grabado' },
  },
  run(p) {
    const { ops, doc } = tlaku;
    const id = doc.selection[0];
    if (id === undefined) throw new Error('Selecciona un objeto primero. / Select an object first.');
    const contours = doc.outline(id, 0.05);
    if (contours === null) throw new Error('No se encontró el objeto. / Object not found.');
    const dots = [];
    for (const c of contours) {
      const pts = c.closed ? [...c, c[0]] : c;
      const lens = pts.slice(1).map((q, i) => Math.hypot(q[0] - pts[i][0], q[1] - pts[i][1]));
      const total = lens.reduce((a, b) => a + b, 0);
      let seg = 0;                                    // segmento donde cae el punto y dónde empieza
      let start = 0;
      // Un contorno cerrado no repite el primer punto al final.
      for (let d = 0; c.closed ? d < total - 1e-6 : d <= total + 1e-6; d += p.step) {
        while (seg < lens.length - 1 && d > start + lens[seg]) start += lens[seg++];
        const t = lens[seg] > 0 ? Math.min(1, (d - start) / lens[seg]) : 0;
        dots.push([pts[seg][0] + (pts[seg + 1][0] - pts[seg][0]) * t, pts[seg][1] + (pts[seg + 1][1] - pts[seg][1]) * t]);
        if (dots.length > 900) break;
      }
    }
    if (dots.length > 900) throw new Error('Saldrían ' + dots.length + ' puntos (máximo 900): sube la separación. / ' + dots.length + ' dots (max 900): raise the distance.');
    for (const at of dots) ops.addShape({ shape: 'circle', at, d_mm: p.dot, layer: p.layer });
  },
});
```

## Límites

| Qué | Límite |
|---|---|
| Tiempo de la vista previa | 2 segundos |
| Memoria | 32 MiB |
| Operaciones | 1000 por script |
| Parámetros | 24 por script |
| Tamaño del código | 64 KiB |
| Puntos de `outline` | 100 000 por llamada y 200 000 por corrida |
| Texto de un SVG (`importSvg`) | 4 MB |
| Mis scripts | 500 scripts de 64 KiB |

No existen `eval`, `import`, `fetch`, temporizadores, `Date`, `Math.random` ni nada asíncrono: una misma vista previa da siempre el mismo resultado (para el azar repetible, usa `tlaku.rng(semilla)`).

## Problemas comunes

- **«El archivo no llama a tlaku.script»:** falta la llamada que define el script.
- **«La definición del script no es válida»:** un parámetro está mal declarado; el mensaje dice cuál y la línea apunta a `tlaku.script`.
- **«El script tardó más de 2 s»:** hay un bucle muy largo o infinito; revisa la condición de salida.
- **«El script crea más de 1000 operaciones»:** divide el trabajo en varios scripts o junta formas con una sola operación (por ejemplo `path` con datos SVG).
- **No aparece el formulario:** el script no declara `params`, o su código tiene un error (se avisa bajo los ejemplos). Si el código viene de un archivo, pulsa **Leer parámetros**.
- **La vista previa no se abre:** hay un trabajo en curso desde esa pestaña, o ya hay otra propuesta abierta.
- **«`path` no se acepta en un script»:** `importSvg` desde un script solo recibe el SVG como texto en `svg`; pega el contenido del archivo dentro del script.
- **`bed_mm` es `null`:** no hay un perfil de máquina activo; crea o elige uno en el panel de la máquina.
- **Desde la tablet** el código no se edita; si necesitas cambiarlo, hazlo en la computadora y guárdalo en Mis scripts o en un archivo.

Para el detalle técnico y el diseño de la seguridad, ver `docs/diseno-scripts.md` en el repositorio.
