# Design scripts

A **script** is a short JavaScript program that builds shapes and text for you: a grid of holes, letters on a circle, a plate with several names. You write it (or receive it from someone else), adjust its values in a form, press **Preview**, see what it would do and decide whether to apply it.

> **Note:** a script **only designs. It never touches the machine:** it cannot connect it, move it, frame or start a job, and it cannot read or write files or use the internet either. That does not depend on a check: those functions simply do not exist inside the script.

## Before you start: what you should know

- **Nothing runs by itself.** Opening the dialog, opening a `.tlakuscript` file or double-clicking one **runs nothing**. The script runs only when you press **Preview**.
- **Read the code of a script you did not write** before running it, as with any program. When you open a file, Tlaku reminds you and **does not even read its parameters** until you press **Read parameters**.
- **It runs isolated:** no internet, no files, with a maximum of **2 seconds** and limited memory. If it goes over or makes a mistake, you see the error with its line and your design does not change.
- **You decide:** the result is shown in the same Before / Proposal window that the MCP server uses. Applying makes **a single step** in the history ("Script: ..."): one **Undo** removes everything. Discarding changes nothing.
- If you change the design while looking at the proposal, it **expires** and you press Preview again. While a job is running from that tab it cannot be applied.

## Step by step

1. Go to **Tools > Design Scripts…**. The first time it comes with a minimal script; the **Examples** buttons load the numbered grid, the text on a circle or the name plates.
2. If the script declares **parameters**, their **form** appears above the code. Change the values you want; Tlaku remembers the ones for each script while the app stays open, and **Original values** puts back the author's.
3. Or type or paste your own script. Line numbers are on the left and the code is colored (keywords, texts, numbers and comments). When you stop typing, the form is read again by itself.
4. If objects are selected, the script sees them (`tlaku.doc.selection`); if not, it sees the whole design.
5. Press **Preview**. The Before / Proposal window appears with what is new highlighted.
6. **Apply**, **Adjust** or **Discard**. When you apply, the dialog closes. **Adjust** discards the proposal and takes you back to the form with your values so you can change them and try again; **Discard** goes back to your code without touching anything.
7. **Save…** writes the code to a `.tlakuscript` file (UTF-8 text) and **Open…** loads it again. To keep your scripts at hand without looking for files, use **My scripts** (below).

If something fails, the message gives the **line and column** and that line is marked in red in the editor. If the code does not even let the parameters be read, it says so under the examples without marking anything as a script error.

## What a script looks like

```js
tlaku.script({
  api: 1,
  name: 'Row of circles',
  description: 'Five 10 mm circles spaced 15 mm apart.',
  params: {
    count: { type: 'integer', label: 'How many', default: 5, min: 1, max: 50 },
    gap:   { type: 'number', label: 'Spacing', unit: 'mm', default: 15, min: 11, max: 100 },
  },
  run(p) {
    const { ops } = tlaku;
    for (let i = 0; i < p.count; i++) {
      ops.addShape({ shape: 'circle', at: [10 + i * p.gap, 10], d_mm: 10 });
    }
  },
});
```

- A file defines **one** script with `tlaku.script({ api, name, description, params, run })`. Without that call, or with two, it is an error. `params` is optional; so are `name_en` and `description_en`, in case the script is shared in English.
- Measures are in **millimetres**; the origin is **bottom-left** and **Y grows upwards**.
- `run(p)` receives the form values in `p`, already validated.
- `tlaku.doc` is the design, **read-only**: `layers`, `objects`, `selection`, `bounds_mm`, the machine bed `bed_mm` and the function `outline(id, tol_mm)` (see below).
- `tlaku.ops.*` are the design operations. They are the same as the MCP server's (`tlaku_apply_ops`): `addShape`, `addText`, `transform`, `boolean`, `offset`, `morph`, `flatten`, `close`, `delete`, `duplicate`, `setLayer`, `simplify`, `removeSmall`, `bridges`, `split`, `fillHoles`, `polarArray`, `rename`, `group`, `ungroup` and `importSvg` (the SVG goes as **text**, see below). Each returns the id of what it creates, to use in the next one.
- Besides `text`, `size_mm`, `at`, `align`, `valign`, `font`, `bold`, `italic`, `letter_spacing_mm` and `line_spacing`, `addText` takes the text **direction** and **manual kerning**, just like the text panel: `direction: 'auto' | 'ltr' | 'rtl'` (Arabic and Hebrew are written in logical order and the engine reorders them) and `kerning: { pairs: [{ pair: 'AV', value: -80 }], gaps: [{ index: 3, value: 25 }] }`, with values in thousandths of an em from -1000 to 1000 (negative brings the letters closer); `pair` is exactly two characters (up to 200 pairs) and `index` is the position of the character after the gap, from 1 on (up to 500 gaps). An out-of-range value or an unknown field is an error on the line of the call. The default (single-stroke) font has no Arabic or Hebrew letters: pick one with `font`.
- The order of operations matters; they are all applied together or none is.

## Parameters

Each parameter has `type`, `label` (the form label), `default` and, optionally, `label_en` (the label when the interface is in English). Up to **24** per script.

| `type` | `run` receives | Own fields |
|---|---|---|
| `number` | a number | `min`, `max`, `step`, `unit` (only a label, for example `'mm'`) |
| `integer` | a whole number | `min`, `max` |
| `text` | a text | `max_length` (200 by default) |
| `list` | an array of texts (one line per item, no empty lines) | `max_items` (100), `max_length` (200) |
| `bool` | `true` or `false` | |
| `choice` | one of the `value`s in `options` | `options: [{ value, label, label_en }]` |
| `layer` | a layer name (existing or to be created) | `default` is required |

**Tlaku validates and bounds the values before calling `run`:** a number out of range is clipped to `min`/`max`, a whole number is rounded, a text is cut to `max_length`, a list loses its empty lines and is cut to `max_items`, and an empty layer counts as its `default`. The script never sees a value outside what it declared. A mistake in the declaration (an unknown type, a `default` out of range, a misspelled field) is marked on the line of `tlaku.script`.

## Helpers a script has

All are pure functions: they touch nothing and do not change from one preview to the next.

| Helper | What for |
|---|---|
| `tlaku.geo.polar(cx, cy, r, degrees)` | `[x, y]` of the point on a circle (degrees counter-clockwise from +X) |
| `tlaku.geo.grid(cols, rows, dx, dy)` | array of `{ i, col, row, x, y }`; `row` grows upwards (up to 20,000 cells) |
| `tlaku.geo.rotate([x, y], degrees, [cx, cy])` | rotates a point around another (the origin by default) |
| `tlaku.geo.lerp(a, b, t)` | interpolates between two numbers or two points |
| `tlaku.geo.range(n)`, `range(a, b)`, `range(a, b, step)` | list of numbers (up to 100,000) |
| `tlaku.geo.round(n, decimals)` | rounds |
| `tlaku.geo.bboxUnion(...boxes)`, `bboxCenter(box)` | box that wraps several `[x0, y0, x1, y1]` boxes, and its center |
| `tlaku.measure.text(text, { size_mm, font, bold, italic, letter_spacing_mm, direction, kerning })` | `{ w_mm, h_mm }`: the box that text would have with `addText` (the same text engine; `direction` and `kerning` are the ones of `addText`; up to 500 calls and 2000 characters) |
| `tlaku.rng(seed)` | seeded generator: `r()` gives a number in [0, 1); `r.int(a, b)`, `r.range(a, b)`, `r.pick(list)` and `r.shuffle(list)`. The same seed always gives the same values |
| `tlaku.doc.find(id)` | the object with that id, or `null` |
| `tlaku.doc.byLayer(name)` | the objects of a layer (case-insensitive) |
| `tlaku.doc.selectionBounds()` | the box of what is selected, or `null` if nothing is |
| `tlaku.doc.outline(id, tol_mm)` | the contours of an object (or a group), in mm with Y up, flattened with the tolerance (0.1 mm by default; between 0.01 and 10): an array of contours, each one an array of `[x, y]` points with a `closed` property (`true` if it closes). `null` if the id does not exist. A rectangle gives 4 corners. Read-only: it does not change the design |
| `tlaku.doc.bed_mm` | `[width, height]` of the active machine profile's bed, or `null` if there is no profile. Only those two numbers: nothing else about the machine |

## Outlines, SVG and the bed

**`tlaku.doc.outline(id, tol_mm)`** returns the outline points of an object already in the design, so a script can measure it, walk it or copy it:

```js
const [contour] = tlaku.doc.outline(tlaku.doc.selection[0], 0.1);
contour.closed;         // true if the contour closes
contour[0];             // [x, y] of the first point, in mm
```

The cap is **100,000 points per call and 200,000 per run**; if it is exceeded, the error tells you to raise `tol_mm`. A smaller tolerance gives more points and a larger one fewer. A group id gives the contours of all its objects.

**`tlaku.ops.importSvg({ svg, id, at, layer, one_object_per_element })`** imports an SVG that **lives inside the script as text** (up to 4 MB). A script does not touch the disk, so `path` is not accepted (an error on the line of the call) and images the SVG links by path (`<image href="...">`) are ignored: only embedded ones count, and an SVG that has **only** embedded images cannot be imported from a script. It returns the id (or the group id, if the SVG has several colors) so you can chain `transform`, `polarArray`, etc. To give it a size use `transform` with `fit_into`.

**`tlaku.doc.bed_mm`** is the width and height of the bed of the **active machine profile** (on the tablet, the one it already knows from the design), or `null` if there is no profile. It is for centering or laying things out on the bed; a script receives nothing else about the machine.

## My scripts

In the dialog, the **My scripts** section lists what you saved in Tlaku's own folder (`scripts`, inside the app's data folder, on this computer only).

- **Save to My scripts:** keeps a copy of the editor code under the name you type. The name is cleaned (no folders or characters some systems reject) and the code can be up to **64 KiB**. If one with that name already exists, it asks for a second press to replace it.
- **Open:** press the name. It is treated as **code from somebody else**: it loads with the reminder to review it, without reading its parameters or running it, until you press **Read parameters** (just like opening a file from disk).
- **Import…:** copies a `.tlakuscript` file you choose into My scripts; it does **not** load or run it. **Export…** (next to each name) saves it wherever you choose.
- **Delete:** removes the file (there is no trash) and asks for a second press.

The list shows names only: a script's description appears when you open it and read its parameters.

## Scripts on the tablet

If you use Tlaku from a tablet (**More → Scripts**), you can open the three examples, open a `.tlakuscript` file from the device or one saved on it (up to 20 scripts of 64 KiB, kept only on the tablet), adjust the parameters and press **Preview**. The script **runs on the computer**, isolated and with the same limits, and the tablet shows the proposal; applying leaves a single history step. The code can be read but **not edited** on the tablet, and as on the computer, opening a file runs nothing. If your design is too big to run a script from the tablet, it asks you to do it on the computer. See "Design from a tablet".

## The three included examples

- **Numbered grid:** columns × rows of squares with their number engraved in the middle (up to 20 × 20 = 800 operations).
- **Text on a circle:** spreads the letters of a text along an arc, each turned toward the center, with an optional ring.
- **Name plates:** one plate per name in the list, as wide as the text needs (it uses `tlaku.measure.text`), with a hole to hang it.

They are normal `.tlakuscript` files: load them, see how they are made and change them.

## Recipe gallery

Eight short, **tested** scripts (each one runs in Tlaku's tests with its default values). Copy the one you need into the Scripts dialog, adjust the values and press **Preview**; the comments in the code are in Spanish. The recipes that use the selection ask you to select something first.

### 1. Open box with finger joints

A base and four walls with interlocking fingers, from the **outer** measurements and the material thickness. Each edge is computed with an odd number of fingers; at every joint, what is a gap in one piece is a finger in the other. The pieces come out in a row, spaced, ready to cut. It shows how to build outlines with `polygon` and `points`.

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

### 2. Key-tag grid from a list of names

One key tag per name, all as big as the longest name (with `tlaku.measure.text`) and placed with `tlaku.geo.grid`. It shows the `list` parameter type and the grid.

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

### 3. Frame that follows the outline of the selection

Select **one closed object** and the script reads its outline with `tlaku.doc.outline`, copies it as a polygon and computes two offsets (`offset`); the frame is the difference between them (`boolean`). It follows the real shape, not its box. The outline tolerance is a parameter.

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

### 4. Center on the bed

Moves the selection (or the whole design) to the center of the active machine bed, or to its bottom-left corner, using `tlaku.doc.bed_mm`. With no machine profile, `bed_mm` is `null` and the script says so instead of inventing a bed.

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

### 5. Numbered label series

A prefix and a zero-padded number (`PART-001`, `PART-002`…), with the first number, the count and the digits you choose. It shows `String.padStart` and how to measure the longest text before drawing.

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

### 6. Import an SVG and repeat it in a polar array

Imports an SVG that lives **inside the script** (`tlaku.ops.importSvg`), fits it to a size and repeats it around the origin with `polarArray`. Replace the `svg` text with yours.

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

### 7. Registration crosses at the corners

Puts a small cross at each corner of the selection (or design) box using `tlaku.doc.selectionBounds()` and `tlaku.doc.bounds_mm`. Useful to line up a piece that goes back into the machine.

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

### 8. Dots along an outline

Spreads small circles at equal intervals along the outline of the first selected object, walking the points of `tlaku.doc.outline`. If more than 900 dots would come out, it says so instead of going over the operations cap.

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

## Limits

| What | Limit |
|---|---|
| Preview time | 2 seconds |
| Memory | 32 MiB |
| Operations | 1000 per script |
| Parameters | 24 per script |
| Code size | 64 KiB |
| `outline` points | 100,000 per call and 200,000 per run |
| SVG text (`importSvg`) | 4 MB |
| My scripts | 500 scripts of 64 KiB |

`eval`, `import`, `fetch`, timers, `Date`, `Math.random` and anything asynchronous do not exist: the same preview always gives the same result (for repeatable randomness, use `tlaku.rng(seed)`).

## Common problems

- **"The file does not call tlaku.script":** the call that defines the script is missing.
- **"The script definition is not valid":** a parameter is declared wrongly; the message says which one and the line points at `tlaku.script`.
- **"The script took more than 2 s":** there is a very long or infinite loop; check the exit condition.
- **"The script creates more than 1000 operations":** split the work into several scripts or join shapes with a single operation (for example `path` with SVG data).
- **The form does not appear:** the script does not declare `params`, or its code has an error (it is reported under the examples). If the code comes from a file, press **Read parameters**.
- **The preview does not open:** a job is running from that tab, or another proposal is already open.
- **"`path` is not allowed in a script":** `importSvg` from a script only takes the SVG as text in `svg`; paste the file's content inside the script.
- **`bed_mm` is `null`:** there is no active machine profile; create or pick one in the machine panel.
- **From the tablet** the code is not edited; if you need to change it, do it on the computer and save it in My scripts or in a file.

For the technical detail and the security design, see `docs/diseno-scripts.md` in the repository.
