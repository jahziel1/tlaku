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
7. **Guardar…** deja el código en un archivo `.tlakuscript` (texto UTF-8) y **Abrir…** lo carga de nuevo.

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
- `tlaku.doc` es el diseño **de solo lectura**: `layers`, `objects`, `selection` y `bounds_mm`.
- `tlaku.ops.*` son las operaciones de diseño. Son las mismas del servidor MCP (`tlaku_apply_ops`): `addShape`, `addText`, `transform`, `boolean`, `offset`, `close`, `delete`, `duplicate`, `setLayer`, `simplify`, `removeSmall`, `bridges`, `split`, `fillHoles` y `polarArray`. Cada una devuelve el id de lo que crea, para usarlo en la siguiente.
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
| `tlaku.measure.text(texto, { size_mm, font, bold, italic, letter_spacing_mm })` | `{ w_mm, h_mm }`: la caja que tendría ese texto con `addText` (el mismo motor de texto; hasta 500 llamadas y 2000 caracteres) |
| `tlaku.rng(semilla)` | generador con semilla: `r()` da un número en [0, 1); `r.int(a, b)`, `r.range(a, b)`, `r.pick(lista)` y `r.shuffle(lista)`. La misma semilla da siempre lo mismo |
| `tlaku.doc.find(id)` | el objeto con ese id, o `null` |
| `tlaku.doc.byLayer(nombre)` | los objetos de una capa (sin distinguir mayúsculas) |
| `tlaku.doc.selectionBounds()` | la caja de lo seleccionado, o `null` si no hay selección |

## Los tres ejemplos incluidos

- **Rejilla numerada:** columnas × filas de cuadrados con su número grabado al centro (hasta 20 × 20 = 800 operaciones).
- **Texto en círculo:** reparte las letras de un texto sobre un arco, cada una girada hacia el centro, con su aro opcional.
- **Placas con nombres:** una placa por cada nombre de la lista, tan ancha como lo pida el texto (usa `tlaku.measure.text`), con su agujero para colgar.

Son archivos `.tlakuscript` normales: cárgalos, mira cómo están hechos y cámbialos.

## Límites

| Qué | Límite |
|---|---|
| Tiempo de la vista previa | 2 segundos |
| Memoria | 32 MiB |
| Operaciones | 1000 por script |
| Parámetros | 24 por script |
| Tamaño del código | 64 KiB |

No existen `eval`, `import`, `fetch`, temporizadores, `Date`, `Math.random` ni nada asíncrono: una misma vista previa da siempre el mismo resultado (para el azar repetible, usa `tlaku.rng(semilla)`).

## Problemas comunes

- **«El archivo no llama a tlaku.script»:** falta la llamada que define el script.
- **«La definición del script no es válida»:** un parámetro está mal declarado; el mensaje dice cuál y la línea apunta a `tlaku.script`.
- **«El script tardó más de 2 s»:** hay un bucle muy largo o infinito; revisa la condición de salida.
- **«El script crea más de 1000 operaciones»:** divide el trabajo en varios scripts o junta formas con una sola operación (por ejemplo `path` con datos SVG).
- **No aparece el formulario:** el script no declara `params`, o su código tiene un error (se avisa bajo los ejemplos). Si el código viene de un archivo, pulsa **Leer parámetros**.
- **La vista previa no se abre:** hay un trabajo en curso desde esa pestaña, o ya hay otra propuesta abierta.
- **Qué viene después:** «Mis scripts» en una carpeta propia está planeado y todavía no existe. Desde la tablet ya puedes abrir, guardar en el dispositivo y ejecutar scripts (**Más → Scripts**; solo se ajustan los parámetros, el código no se edita ahí: ver «Diseñar desde una tablet»).

Para el detalle técnico y el diseño de la seguridad, ver `docs/diseno-scripts.md` en el repositorio.
