# Contrato app-motor: Edición: curvas, grupos, texto, vectorizado y geometría

Parte de [el contrato app-motor](README.md). Curvas, grupos, texto, vectorizado, operaciones de geometría y de formas y arte; incluye los primeros comandos de cámara de la fase 3 (`detect_board`, `calibrate_lens`, marcas).

## Fase 3: curvas, grupos, texto, vectorizado y cámara

Versión de documento **2**. `load_project` migra la versión 1 (polilíneas) sin pérdida.

```ts
// tlaku_core::bezpath::PathSeg (coordenadas locales del objeto, mm)
type PathSeg =
  | { type: "move_to"; to: Point } | { type: "line_to"; to: Point }
  | { type: "quad_to"; ctrl: Point; to: Point }
  | { type: "cubic_to"; ctrl1: Point; ctrl2: Point; to: Point }
  | { type: "close" };
type BezPath = PathSeg[];

interface VectorObject { paths: BezPath[] }          // reemplaza PathData[] de la versión 1
interface DesignObject { /* ...lo anterior... */ group: string | null }  // grupos planos por id

interface TextObject {                // ObjectKind "text"
  text: string;                       // admite varias líneas
  font_family: string; bold: boolean; italic: boolean;
  size_mm: number;                    // tamaño del em (como en tipografía), no de la mayúscula
  letter_spacing_mm: number; line_spacing: number;     // interlineado en múltiplos del tamaño
  align: "left" | "center" | "right";
  on_path: { object_id: string; offset_mm: number; flip: boolean } | null;
  outline: BezPath[];                 // contorno ya generado por el motor; el pipeline usa este
}
```

| Comando | Entrada | Salida |
|---|---|---|
| `list_fonts` | | `{ family: string; styles: string[] }[]` |
| `read_csv` | `{ path: string, required?: string[] }` | `{ headers: string[], rows: string[][], delimiter: string }` (CSV de una fuente de datos del texto variable: UTF-8 con o sin BOM, separador `,` `;` o tabulador detectado, hasta 100 000 filas y 50 MB; con `required` falla nombrando las columnas que faltan; se llama una vez por fuente) |
| `probe_images` | `{ paths: string[] }` | `{ path: string, ok: boolean, width_px: number, height_px: number, error: string \| null }[]` (mismo orden; para las imágenes variables: si el archivo existe y su tamaño, leyendo solo la cabecera; un archivo ausente o ilegible no es un error del comando: sale con `ok: false` y su motivo) |
| `text_outline` | `{ text: TextObject, path: BezPath \| null }` | `{ paths: BezPath[], warnings: string[] }` (un `BezPath` por glifo, en coordenadas locales del texto; las advertencias son sustituciones de fuente, caracteres sin glifo o texto que no cabe en la trayectoria) |
| `font_capabilities` | `{ text: TextObject }` (solo cuentan `font_family`, `bold`, `italic` y `variations`) | `{ features: { tag, name \| null, default_on, sample, changes, on: BezPath[], off: BezPath[] }[], axes: { tag, name \| null, min, default, max }[], instances: { name, coords: { tag, value }[] }[] }`: lo que la fuente declara en GSUB/GPOS (solo las funciones elegibles: `liga clig dlig calt kern salt ssNN cvNN swsh cswh smcp c2sc pcap c2pc lnum onum tnum pnum frac afrc zero case sups subs ordn`) y en `fvar`, con una muestra de letras que cada función cambia (`on`/`off`: curvas a 10 mm). Vacío para las fuentes de una línea. Un error si la familia no está instalada |
| `geometry_op` | `{ op: "union" \| "difference" \| "intersection" \| "xor" \| "weld" \| "offset", objects: DesignObject[], distance?: number, join?: "round" \| "miter" \| "bevel" }` | `DesignObject[]` (resultado en coordenadas de documento, transform identidad) |
| `shape_op` | `{ op: "trim" \| "break_apart" \| "optimize" \| "fillet" \| "cut_shapes" \| "resize_slots", objects: DesignObject[], params?: ShapeParams }` | `{ objects: DesignObject[], stats: ShapeStats }` (misma convención de resultado que `join`/`close`/`dedupe`) |
| `freehand_fit` | `{ points: [number, number][], neighbors: DesignObject[], options: { tolerance: number, close_tolerance?: number, join_tolerance?: number, snap_angles?: boolean } }` | `FreehandFit \| null`: `{ path: BezPath, closed: boolean, joined_start: boolean, joined_end: boolean, nodes: number }`; `null` si el trazo es un punto (menos de 2 puntos distintos o un recorrido menor que dos tolerancias) |
| `recognize_shape` | `{ points: [number, number][], options?: { max_rel_error?: number } }` | `RecognizedShape \| null`: `{ kind: 'line' \| 'circle' \| 'ellipse' \| 'rect' \| 'polygon', error_mm, rel_error, center: [x, y], rx, ry, rotation_deg, vertices: [x, y][], closed }`; `null` si el trazo es demasiado corto (menos de 8 puntos o diagonal menor de 2 mm) o ninguna forma queda bajo `max_rel_error` (0,06 por omisión). Cálculo puro; entra en la lista blanca de la tablet |
| `review_design` | `{ doc: Document, bed: [number, number], options?: ReviewOptions }` | `Finding[]` (lo grave primero; solo lee, no cambia nada) |
| `list_generators` | | `GeneratorInfo[]`: `{ id: 'box' \| 'hinge' \| 'fit_test' \| 'joints' \| 'rounded_box', params: ParamSpec[], defaults: { [clave]: unknown } }` (formulario de cada generador de piezas y sus valores de fábrica; ver abajo) |
| `generate_part` | `{ generator: string, params: { [clave]: unknown }, max_width_mm?: number \| null, gap_mm?: number \| null }` (snake_case: lleva `rename_all`) | `GenerateResult`: `{ parts: PlacedPart[], warnings: string[], width: number, height: number, error: { field: string \| null, message: string } \| null }` |
| `apply_edge_joint` | `{ objects: DesignObject[], a: EdgeRef, b?: EdgeRef \| null, role: 'male' \| 'female', params: EdgeJointParams }` (snake_case: lleva `rename_all`) | `{ objects: DesignObject[], error: { field: string \| null, message: string } \| null, warnings: string[] }`: `objects` son solo los que cambian (mismo id, `transform` identidad, trazos vectoriales); con `error` vienen vacíos |
| `trace_image` | `{ path, settings: TraceSettings, size_mm: [number, number] }` | `{ paths: BezPath[], warnings: string[] }` |
| `trace_image_bytes` | `{ data: string (base64), settings: TraceSettings, size_mm: [number, number] }` (snake_case: lleva `rename_all`) | `{ paths: BezPath[], warnings: string[] }`: igual que `trace_image` pero con los **bytes** de la imagen (PNG o JPEG, hasta 12 MiB, sin escribir nada al disco). Es el calco de la tablet (única vía permitida: la lista blanca de `design_remote/` no admite `trace_image`, que recibe una ruta) |
| `vectors_to_bitmap` | `{ doc, selection: string[], dir: string \| null, stem, options: { dpi, filled, stroke_mm, invert } }` | `{ path, width_px, height_px, size_mm, origin_mm, in_temp_dir }` |
| `save_processed_image` | `{ image: ImageObject, layer: LayerSettings, path }` | `{ path, bytes, width_px, height_px }` |
| `preview_image` | `{ image: ImageObject, layer: LayerSettings, region_mm: [x0, y0, x1, y1] \| null, max_px: number }` | `{ png_base64, width_px, height_px, covered_mm, interval_mm, exact }`: lo que se grabaría de la imagen con los ajustes de `layer` (C51), sin calcular el trabajo. `region_mm` null = imagen entera en a lo sumo `max_px` puntos por lado (32 a 4096; con un intervalo más grueso que el de la capa si no cabe, y entonces `exact` es `false`); con rectángulo (mm locales de la imagen, Y hacia arriba) devuelve ese trozo a la rejilla real del trabajo. `covered_mm` es lo realmente cubierto |
| `fit_registration` | `{ pairs: { design: [x, y], physical: [x, y] }[], mode: 'auto' \| 'rigid' \| 'similarity' \| 'affine' }` | `{ ok: true, fit: RegistrationFit } \| { ok: false, error }`: Print & Cut (M37). `fit` trae `transform`, `mode` (el que se usó: `auto` y una afín imposible se resuelven aquí), `rotationDeg`, `scale`, `scaleXY`, `residuals`, `residualRms`, `residualMax` y `warnings` (`mirrored`, `scale {pct}`, `anisotropy {xPct, yPct}`). `error`: `few {need, have}`, `nan`, `close {a, b}` o `collinear`. Un ajuste imposible no es un error del comando |
| `plan_tiles` | `{ design: [[x0, y0], [x1, y1]], size: [w, h], overlap, order: 'rows' \| 'serpentine', margin }` | `{ ok: true, plan } \| { ok: false, error }`: tiling (M39). `plan` trae `tiles` (`{ spec: { rect, offset }, row, col }`, con `margin` ya sumado al `offset`), `cols`, `rows`, `colRanges`, `rowRanges` y `marks` (segmentos de las cruces de alineación, dos por cruz). `error`: `numbers`, `empty`, `size`, `overlapNegative`, `overlap {overlap, tile}` o `tooMany {count}` |
| `art_import_svg` | `{ svg, target_layer: string \| null }` | `ImportResult` |
| `art_list_user` | — | `{ name, svg }[]` (SVG de `<configuración>/art/`) |
| `art_add_user` | `{ paths: string[] }` | `{ added: { name, svg }[], errors: string[] }` |
| `art_remove_user` | `{ name }` | — |
| `art_save_user` | `{ items: { name, svg }[] }` | `{ added: { name, svg }[], errors: string[] }`: guarda dibujos que llegan con su texto (importar un `.tlakubundle`). Nunca pisa uno existente (`nombre`, `nombre-2`...); el nombre pierde la extensión y cualquier ruta; cada SVG debe leerse como dibujo (2 MB como máximo) |
| `component_list_user` | — | `{ name, data }[]` (componentes guardados de `<configuración>/components/`, archivos `.tlakucomp`; `data` es el JSON `tlaku-component` de la interfaz: `format`, `version`, `created`, `objects`, `layers`, `bounds`, `thumb`). Un archivo dañado se salta |
| `component_save_user` | `{ items: { name, data }[] }` | `{ added: { name, data }[], errors: string[] }`: guarda componentes (issue #22). Nunca pisa uno existente (`nombre`, `nombre-2`...); el nombre pierde cualquier ruta; `data` debe tener `format: "tlaku-component"`, `objects` no vacío y `layers` (64 MB como máximo); escritura atómica |
| `component_rename_user` | `{ name, new_name }` | `string`: el nombre final (con otro número si `new_name` ya existía) |
| `component_remove_user` | `{ name }` | — |
| `detect_board` | `{ image_png_base64: string, board: [number, number] }` | `[number, number][] \| null`: esquinas internas del tablero, fila por fila, en píxeles de la imagen; `null` si no se ve completo |
| `calibrate_lens` | `{ images_png_base64: string[], board: [number, number], square_mm: number }` | `CalibrationReport` |
| `load_camera_setup` | | `CameraSetup`; sin `camera.json`, una configuración vacía. Un archivo dañado se aparta como `camera.json.dañado` y se devuelve una vacía |
| `save_camera_setup` | `{ setup: CameraSetup }` | `CameraSetup`: valida, recalcula la homografía de la alineación y escribe `camera.json` (atómico) en la carpeta de configuración |
| `fetch_camera_frame` | `{ url: string }` | `{ mime, data_base64 }`: un cuadro de una cámara de red (ver [camara.md](camara.md#cámaras-de-red)) |
| `save_board_file` | `{ path: string, content_base64: string }` | `void`: escribe el tablero de calibración (solo `.svg` o `.pdf`) en la ruta que eligió el usuario |
| `camera_marks` | `{ bed: [number, number], count: 4 \| 9 }` | `Document`: `count` cruces en posiciones conocidas de la cama (coordenadas absolutas, 85 % del ancho y alto), un objeto por marca, en una sola capa `line` de baja potencia (3000 mm/min, 10 %). La marca 1 (esquina inferior izquierda) lleva además un círculo que la rodea. La interfaz lo abre como documento nuevo |
| `detect_camera_marks` | `{ image_png_base64: string, bed: [number, number], count: 4 \| 9, prior_to_bed: Mat3 \| null }` | `MarksReport`: busca las marcas en una foto **ya corregida de lente**, las asigna a sus posiciones, ajusta la homografía con RANSAC y mide la precisión con validación cruzada. `prior_to_bed` (imagen a mm) es una alineación provisional, p. ej. la manual; sin ella la orientación la fija el círculo de la marca 1 |
| `camera_head_align_plan` | `{ options: { bed: [number, number], grid: number, margin_mm: number, region?: [x0, y0, x1, y1] \| null } }` | `HeadAlignPlan { points, reference, area }`: rejilla `grid x grid` (3 a 6) de lado a lado del área segura (la cama menos el margen, recortada a `region`), en serpentina, y la posición de la foto de referencia (en la primera fila, entre sus dos primeros puntos). Ver [camara.md](camara.md#alinear-la-cámara-fija-con-el-cabezal-sin-grabar) |
| `camera_head_align_refine` | `{ area: [x0, y0, x1, y1], seen: [number, number][], grid: number }` | `HeadAlignPlan \| null`: nueva rejilla alrededor de donde ya se vio el cabezal (la caja de `seen` crece 50 %, o 60 mm si es un punto), recortada a `area`; `null` si no hay nada visto o ya ocupa toda el área |
| `camera_head_align_solve` | `{ frames: { png_base64: string, machine_mm: [number, number] }[], config: HeadAlignConfig }` | `HeadAlignReport`: localiza el cabezal en las fotos (LED verde o diferencia de imágenes con una mediana por fila), ajusta la homografía píxel → cama, descarta atípicos y devuelve el error por punto, los avisos y la `alignment` lista para guardar. Con menos de 5 puntos devuelve el informe sin ajuste (`fit: null`, `fit_error`) |
| `camera_head_align_shift` | `{ alignment: CameraAlignment, lens: LensCalibration \| null, ref_px: [number, number], ref_bed: [number, number] }` | `{ alignment, shift_mm }`: mueve la alineación para que `ref_px` (origen en el borde del píxel) caiga en `ref_bed` (el desfase con un único punto de referencia conocido) |

Todos corren fuera del hilo principal y los argumentos van en `snake_case` (`image_png_base64`, `size_mm`...).

```ts
interface TraceSettings {
  threshold: number; invert: boolean; blur_px: number; speckle_px: number;
  corner_threshold_deg: number; smoothing: number;
  mode: "spline" | "polygon" | "centerline";  // centerline = eje de cada trazo, trayectorias abiertas
  spur_px?: number;                           // solo centerline: poda ramitas más cortas (px); por omisión 5
}

interface LensCalibration {            // modelo de Brown-Conrady
  width: number; height: number;       // tamaño de las imágenes con que se calibró
  fx: number; fy: number; cx: number; cy: number;
  k1: number; k2: number; p1: number; p2: number; k3: number;
  rms_error_px: number;                // error de reproyección rms, en píxeles
  views_used: number;
}
interface CalibrationReport {
  calibration: LensCalibration;
  warnings: string[];                  // vistas descartadas, pocas vistas, error alto...
  used_views: number[];                // índices (de `images_png_base64`) de las vistas usadas
  view_rms_px: number[];               // error rms de cada vista usada, en el mismo orden
}
type Mat3 = [[number, number, number], [number, number, number], [number, number, number]];

// Alineación entre la imagen ya corregida y la cama: manual de 4 puntos o con marcas grabadas.
interface CameraAlignment {
  image_size: [number, number];
  image_px: [Point, Point, Point, Point];   // píxeles de la imagen corregida (con marcas: las esquinas del rectángulo de marcas, proyectadas)
  bed_mm: [Point, Point, Point, Point];     // mm de documento, mismo orden
  to_bed: Mat3;                             // homografía px -> mm a la altura `reference_height_mm`
  rms_mm: number;
  // Campos nuevos (todos con valor por defecto al leer un camera.json anterior):
  method: "manual" | "marks" | "head_sweep";   // head_sweep: posiciones del cabezal con el láser apagado (camara.md)
  reference_height_mm: number;              // altura (mm sobre la cama) del plano de `to_bed`; 0 por defecto
  samples: AlignmentSample[];               // marcas por altura; vacío en la manual
  height: HeightModel | null;               // lo calcula el motor al guardar
}
interface AlignmentSample {                 // marcas usadas a una altura, en el orden de `bed_mm`
  height_mm: number; image_px: Point[]; bed_mm: Point[];
  loo_rms_mm: number | null; loo_max_mm: number | null;   // validación cruzada al detectar; informativo
}
// H(h) = [H1 H2 (H3 + (h - ref)·G)] de la cama (mm) a la imagen (px)
interface HeightModel {
  ref_height_mm: number;
  bed_to_image: Mat3;                       // a `ref_height_mm`, sin normalizar la escala
  gradient: [number, number, number];       // G: cambio de la tercera columna por mm de altura
  source: "measured" | "modelled";          // dos o más alturas | una sola alineación y la matriz de la cámara
  min_height_mm: number; max_height_mm: number;  // rango medido (con "modelled", solo `ref_height_mm`)
}
interface CameraPrefs { device_id: string | null; device_label: string | null;
                        width: number | null; height: number | null;
                        opacity: number /* 0..1 */; visible: boolean;
                        material_height_mm: number /* grosor del material, 0..300; 0 por defecto */ }
interface CameraSetup { version: 1; calibration: LensCalibration | null;
                        alignment: CameraAlignment | null; prefs: CameraPrefs }

interface MarkResult {
  index: number;                            // 0..count-1; las 4 primeras son las esquinas (inf. izq., inf. der., sup. der., sup. izq.)
  bed: Point;                               // posición teórica (mm)
  image: Point | null;                      // centro detectado (px); null si no se encontró
  confidence: number;                       // 0..1 (simetría de punto de la cruz)
  used: boolean;                            // participa en el ajuste final (RANSAC)
  residual_mm: number | null;               // error del ajuste en esa marca
  loo_mm: number | null;                    // error de validación cruzada (ajuste sin esta marca)
}
interface MarksReport {
  marks: MarkResult[];
  candidates: Point[];                      // todo lo que tenía forma de cruz (px), para dibujarlo
  to_bed: Mat3;                             // homografía imagen -> cama del ajuste
  expected: number; found: number; used: number;
  rms_mm: number; max_residual_mm: number;  // sobre las marcas usadas
  loo_rms_mm: number | null; loo_max_mm: number | null;  // null con menos de 5 marcas usadas
  scale_px_per_mm: number;
  used_prior: boolean;
  warnings: string[];
}
```

Convenciones que fija el motor:

- **Trayecto del texto en coordenadas locales.** `text_outline` devuelve el contorno en coordenadas
  locales del texto, y `path` (la curva guía de un texto sobre trayectoria) también debe ir en
  coordenadas LOCALES del texto: la interfaz lo calcula aplicando la inversa del `transform` del
  texto a la guía (`transform_texto⁻¹ · transform_guía`). No va en coordenadas de documento. El
  contorno ya generado (`outline`) no interviene: es justo lo que se recalcula. El pipeline usa el
  `outline` guardado en el documento, así que abrir un proyecto no necesita el motor de texto.
- **`geometry_op`.** Los objetos llegan con sus curvas y su `transform` (coordenadas de documento) y
  el resultado vuelve como objetos vectoriales nuevos con transform identidad. En las booleanas
  (`union`, `difference`, `intersection`, `xor`) el **primer objeto de la lista es A** y todos los
  demás forman el conjunto B: `difference` es A menos B, `intersection` es A con la unión de B y
  `xor` es A contra la unión de B. Quien llama decide cuál es A (la interfaz deja elegirlo; el
  orden de selección nunca es implícito). Un grupo se manda como un único objeto con todas sus
  curvas. `weld` une todos en una región (conserva agujeros e islas). `offset` desplaza cada objeto
  por separado y **conserva la capa de cada objeto**; una booleana o `weld` dejan el resultado en la
  capa del primer operando. `distance` positiva = hacia afuera. Las trayectorias abiertas no
  participan: se rechazan diciendo qué objetos son.
- **Cámara: las imágenes viajan como PNG en base64, no como rutas.** `detect_board` y
  `calibrate_lens` reciben fotogramas sueltos que la interfaz captura del video (con o sin prefijo
  `data:image/png;base64,`); el motor no lee archivos del disco para esto. `calibrate_lens` exige al
  menos 3 vistas con el tablero visible (omite con un aviso las que no lo tienen).
- **No hay `undistort_frame`.** El video nunca pasa por el motor: la corrección de la lente en vivo
  se hace en WebGL en el frontend con la `LensCalibration` guardada, y la imagen ya corregida se
  dibuja bajo el diseño con la homografía de `CameraAlignment`. El motor solo detecta el tablero,
  calibra y guarda la configuración.
- **`camera.json`** vive en la carpeta de configuración de la app junto a `devices.json`; en modo
  mock (navegador) la misma configuración se guarda en memoria y `localStorage`. Los campos nuevos de
  `CameraAlignment` y `CameraPrefs` llevan valor por defecto: un `camera.json` anterior carga igual
  (alineación manual, altura de referencia 0, sin capturas, grosor 0).
- **Coordenadas de píxel de la alineación: el origen es el borde de la imagen** (la esquina superior
  izquierda es `(0, 0)` y el centro del primer píxel `(0.5, 0.5)`), igual que `backdropCorners`. Lo
  respetan los puntos de `detect_camera_marks` (entrada `prior_to_bed` y salida) aunque el motor trabaje
  internamente con el centro del píxel en `(i, j)`.
- **Marcas grabadas.** `detect_camera_marks` busca cruces con el tensor de estructura de los gradientes
  y las valida por simetría de punto; las asigna a sus posiciones (con la alineación provisional, por
  cercanía; sin ella, por una búsqueda de hipótesis que descarta espejos y fija el giro con el círculo de
  la marca 1, así funciona aunque la cámara esté girada 180 grados o falte alguna marca); refina cada
  centro ajustando las rectas de los dos brazos y cortándolas (subpíxel); ajusta la homografía con RANSAC.
  **Precisión real**: con 5 o más marcas usadas, `loo_*` es la validación cruzada de dejar una fuera, en mm
  de cama, y es conservadora (la marca dejada fuera se extrapola); con 4 marcas el ajuste es exacto y
  `loo_*` es `null`. Un error mayor a 0,3 mm en alguna marca se señala en `warnings`. Falla con un mensaje
  accionable si hay menos de 4 cruces medibles.
- **Corrección por altura.** `save_camera_setup` recalcula todo lo derivado de la alineación. Con
  `samples` de dos o más alturas (a ≥ 2 mm de diferencia) ajusta `H(h) = [H1 H2 (H3 + (h - ref)·G)]` con
  una DLT conjunta (sin conocer la matriz de la cámara, `source = "measured"`); `to_bed` pasa a ser la
  homografía a la altura más baja (`reference_height_mm`). Una captura a la misma altura (± 0,25 mm)
  reemplaza a la anterior. Con una sola altura (o con la alineación manual) y la lente calibrada, el
  modelo se estima con la matriz de la cámara (`source = "modelled"`, aproximado); sin lente, `height`
  es `null` y el grosor no corrige. El fondo del lienzo usa la inversa de `H(prefs.material_height_mm)`;
  fuera del rango medido la corrección extrapola (la interfaz lo avisa).

`geometry_op` admite además `join`, `close` y `dedupe` con `tolerance` (mm; por defecto 0.05, 0.5
y 0.01). Solo aceptan objetos vector y nunca mezclan capas. Devuelven la lista completa de los
objetos de entrada en su orden: los que no cambian vuelven idénticos (mismo id); cada objeto que
cambia se sustituye por uno nuevo (`join-N`, `close-N`, `dedupe-N`); un objeto que queda sin trazo
no vuelve. La interfaz quita los ids que no volvieron y pone los nuevos en su lugar, en un solo
paso de deshacer.

`shape_op` (recortar, separar, optimizar, redondear esquinas, cortar formas y redimensionar ranuras)
sigue la misma convención de resultado y devuelve además `stats` (cuántas cosas se hicieron, nodos
antes y después, anchos de ranura detectados, puntos del tramo que se borraría). Cada operación lee
solo sus campos de `params` (ver `edit/shape_ops.rs`), así que la interfaz puede llamarla sin aplicar
el resultado para mostrar una vista previa. Solo acepta objetos vectoriales.

`review_design` («Revisar diseño», sin IA) analiza el documento y devuelve hallazgos; los arreglos los
aplica la interfaz con `geometry_op` (`join`/`close`/`dedupe`) y `shape_op` (`optimize`), cada uno como
un solo paso de deshacer. `bed` es `[ancho, alto]` en mm. Cada `Finding` trae `key` (estable para el
mismo contenido), `kind` (`near_closed`, `overlap`, `joinable`, `tiny`, `extra_nodes`, `outside_all`,
`outside_part`, `text`, `silent_layer`, `hidden_layer`, `image_dpi_high`, `image_dpi_low`), `severity`
(`serious`, `warning`, `info`), `layer` (`#rrggbb` o `null`), `object_ids`, `fix_ids` (solo si la operación
necesita más objetos que los afectados: quitar duplicados), `count`, `value`, `detail` y `tolerance` (mm,
la misma con la que se arregla). `options` (todo opcional): `close_mm` 0,5, `join_mm` 0,1, `dedupe_mm` 0,01,
`tiny_mm` 0,2, `node_mm` 0,02, `dpi_high` 2 y `dpi_low` 0,5. Los ocultos, las guías y las capas sin salida
no entran en el análisis geométrico, y los bloqueados tampoco en lo que se arregla editando su trazo.

### Dibujo a mano (`freehand_fit`)

Convierte los puntos de un trazo hecho con lápiz, ratón o dedo en un camino limpio de **línea
central** (sin grosor), listo para cortar o grabar. El cálculo es `tlaku_geom::fit_freehand`; la
interfaz solo manda el trazo y agrega el resultado como un objeto vectorial con un solo paso de
historial (herramienta «Dibujo a mano», atajo `D`).

- **`points`**: los puntos del trazo en mm de documento (Y hacia arriba), ya suavizados por la interfaz
  con un filtro 1€. La presión del lápiz no viaja: solo cambia el grosor de la tinta en pantalla y
  no entra en la geometría.
- **`options.tolerance`** (mm, obligatoria): el error máximo entre el trazo y el camino. La interfaz
  la calcula a partir del zoom (unos 1,5 px de pantalla, entre 0,02 y 1 mm); ningún punto del trazo
  queda a más de eso del resultado. `close_tolerance` cierra el trazo si el final queda a esa
  distancia del inicio; `join_tolerance` pega cada extremo del trazo abierto al extremo más cercano
  de un camino abierto de `neighbors` (el extremo pasa a coincidir exactamente; el otro objeto no
  se toca, y «Unir» de `geometry_op` puede fundirlos después). `0` (el valor por omisión) apaga el
  cierre y la unión. `snap_angles` endereza a 0, 45 o 90° una recta que queda a menos de 6° de uno de
  esos ángulos.
- **`neighbors`**: objetos del dibujo a los que se puede unir; solo cuentan sus caminos abiertos, con
  su `transform`. Con `join_tolerance` en 0 se ignoran (la interfaz manda lista vacía).
- **Resultado**: un solo subtrayecto de rectas y cúbicas de Bézier, con las esquinas del trazo como
  nodos y `Close` si se cerró. Un trazo que es un punto devuelve `null` y no hay nada que agregar.

### Reconocer formas (`recognize_shape`)

Dado el trazo de un lápiz que se sostiene quieto al final, devuelve la forma limpia que quiso dibujar. El
cálculo es `tlaku_geom::recognize_shape` (algoritmo, umbrales y límites en
[../diseno-tablet-t4.md](../diseno-tablet-t4.md)).

- **`points`**: igual que en `freehand_fit` (mm de documento, Y hacia arriba). **`options.max_rel_error`**:
  el error RMS de los puntos a la forma, dividido entre la diagonal de la caja del trazo, por encima del cual
  no se reconoce nada.
- **Resultado**: `kind` es `line`, `circle`, `ellipse`, `rect` o `polygon`. `center`: centro (circle, ellipse,
  rect) o centroide de los vértices (line, polygon). `rx`, `ry`: radio (circle, `rx = ry`), semiejes
  (ellipse, `rx` el mayor) o semilados del rectángulo a lo largo del eje girado y del perpendicular (0 en line
  y polygon). `rotation_deg`: giro antihorario del eje de `rx`; en ellipse va en [0, 180) y en rect en [0, 90).
  `vertices`: los 2 extremos (line), las 4 esquinas (rect) o los 3 a 8 vértices antihorarios (polygon); vacío
  en circle y ellipse. `closed`: false solo en line.
- Un trazo abierto (el final a más del 15 % de la diagonal del inicio) solo puede ser `line` o `null`.

### Acomodo, varias hojas y retazos (`nest_start`, `nest_poll`, `nest_cancel`, `load_remnants`, `save_remnants`)

El motor es `crates/tlaku-nest`; los comandos están en `src-tauri/src/edit/nest.rs` y `edit/remnants.rs`. Un solo
trabajo a la vez (uno nuevo cancela el anterior); la interfaz sondea `nest_poll` cada ~250 ms.

| Comando | Argumentos | Resultado |
|---|---|---|
| `nest_start` | `request: NestRequest` | `job_id`; rechaza con un mensaje si la petición no es válida |
| `nest_poll` | `job_id` | `NestStatus` (la mejor solución hasta ahora) |
| `nest_cancel` | `job_id` | — (el siguiente `nest_poll` trae `running: false`) |
| `load_remnants` | — | `RemnantLibrary` (vacía si no hay archivo) |
| `save_remnants` | `library: RemnantLibrary` | — (valida ids únicos, nombre, medidas y contornos) |

- `NestRequest`: `pieces[{ id, objects, copies, rotation }]`, `container` (`{ type: 'rect', width, height }` o
  `{ type: 'object', object }`), `spacing`, `margin`, `rotation { mode, step_deg }`, `allow_mirror`, `use_holes`,
  `gravity`, `time_limit_s`, `seed` y, desde la mejora 7, **todos opcionales**: `pieces[].rotation` (`inherit`
  por omisión, `none` = sin giro, `grain` = solo 0° y 180°), `max_sheets` (1 por omisión; total de hojas usadas,
  tope 50), `remnants[{ id, paths }]` (contornos cerrados en mm que se prueban antes que la hoja nueva, en ese
  orden) y `leftover_min_mm` (0 por omisión = no calcular el sobrante). `pieces[].group` (entero >= 0, 0 por
  omisión; agrupar por capa): con piezas de más de un grupo, cada hoja se acomoda **un grupo a la vez, de menor a
  mayor**; los siguientes llenan lo que dejó libre el anterior y el que no cabe queda en `unplaced`. La interfaz
  manda la posición de la capa de cada pieza en la lista de capas, y solo con «Agrupar por capa» encendido.
- `NestStatus`: `running`, `elapsed_ms`, `evaluations`, `utilization` (área colocada entre área de las hojas
  usadas), `placed`, `total`, `placements[{ piece, sheet, copy, rotation_deg, mirror, transform }]`, `sheets`,
  `unplaced`, `timed_out`, `error`. `sheet` es la posición en `sheets`. Cada `NestSheet`: `{ index, source
  ('remnant' \| 'container'), remnant_id, bounds [x0, y0, x1, y1], utilization, placed, area_mm2,
  placed_area_mm2, leftovers }`; `leftovers` (solo con el trabajo terminado y `leftover_min_mm > 0`) son los
  retazos que sobran: cada uno, contornos cerrados (exterior primero, luego huecos) en las coordenadas de la hoja.
- `transform` (afín `[a b c d e f]`, en coordenadas de documento) va **por encima** del `transform` de cada objeto
  de la pieza; para una hoja que no es la primera la interfaz le suma el traslado de su zona del lienzo
  (`sheetOffsets`). La copia 0 es el objeto original.
- Los retazos que no admiten ninguna pieza se saltan y no cuentan como hoja usada. Una hoja nueva donde no cabe
  nada detiene el reparto (lo que queda va a `unplaced`).
- `Remnant`: `{ id, name, material, thickness_mm, width_mm, height_mm, area_mm2, rect, paths, created_ms }` con los
  contornos llevados al origen. La biblioteca vive en `remnants.json` (carpeta de configuración, escritura atómica;
  un archivo dañado se aparta como `remnants.json.dañado`; versión desconocida da error sin tocarlo); máximo 500.

### Generadores de piezas (`list_generators`, `generate_part`)

Cajas con dientes (`box`), bisagras flexibles (`hinge`), pieza de prueba de encaje (`fit_test`), uniones sueltas
(`joints`: cola de milano y pestaña-ranura) y caja redondeada con lateral flexible (`rounded_box`); la geometría
está en `crates/tlaku-parts` y los comandos en `src-tauri/src/edit/parts.rs`. Cada generador es una función pura:
mismos parámetros, mismas piezas. Todo en mm, origen abajo a la izquierda y Y hacia arriba; la geometría es
**nominal** (sin kerf): el kerf lo compensa la capa del documento (`LayerSettings.kerf`, regla par-impar de
`tlaku_geom::kerf_compensate`) y la **holgura de encaje** (`fit_mm`, ranura menos diente) es un parámetro aparte.

- `params` se completa con los valores de fábrica y lo que sobre se ignora (un guardado de otra versión sigue
  abriendo). Un valor inválido **no** hace fallar el comando: vuelve en `error` con el campo (`field`, clave del
  parámetro; `null` si es del conjunto) y el mensaje en el idioma activo; `parts` queda vacío. Solo un `generator`
  que no existe es un `Err(String)`.
- `ParamSpec`: `{ key, kind, section, when? }`. `kind` es `{ type: 'length' \| 'number', min, max, step, default }`
  (`length` en mm), `{ type: 'int', min, max, default }`, `{ type: 'bool', default }` o
  `{ type: 'choice', options: string[], default }`. `when: { key, any_of }` muestra el campo solo si otro campo vale
  alguno de esos valores. Los textos del formulario salen de la interfaz (`parts.<generador>.<key>`).
- `PlacedPart`: `{ key, name, x, y, width, height, cuts: PathDto[], engraves: PathDto[] }` con
  `PathDto = { points: [x, y][], closed: boolean }`. Las piezas se acomodan en filas de a lo más `max_width_mm`
  (sin tope si falta), separadas `gap_mm` (5 por omisión) y las trayectorias ya vienen en las coordenadas del
  conjunto (su esquina inferior izquierda es (0, 0)). Los `cuts` cerrados siguen la regla par-impar (un agujero
  está dentro de su contorno); los abiertos son cortes sueltos (bisagra). `engraves` son los rótulos (trazos
  abiertos), que la interfaz pone en otra capa.
- La interfaz inserta cada pieza como un `DesignObject` vectorial normal (uno de corte y, si hay rótulos, uno de
  grabado), todos con el mismo `group`, y guarda en `Document.generators` un `GeneratorRecord` para «Regenerar»
  (ver [documento.md](documento.md)).

**Uniones en una arista (`apply_edge_joint`).** Pone dedos, cola de milano o pestañas en una arista recta de un
contorno cerrado de un objeto vectorial y, con `b`, la contraparte (lo contrario de `role`) en otra arista de la
misma longitud (±0,05 mm; otro objeto o el mismo). `EdgeRef = { object: string, subpath: number, edge: number }`:
`subpath` es el contorno del objeto (sus curvas partidas por `MoveTo`, en el orden de los trazos, en coordenadas de
documento) y `edge` el segmento dibujado dentro de él (cada recta, curva o el cierre con longitud; las curvas no
admiten unión). `EdgeJointParams = { kind: 'fingers' \| 'dovetail' \| 'tab_slot', depth_mm, width_mm, count,
angle_deg, offset_mm, fit_mm }` (ver `src/bindings/EdgeJointParams.ts`; la holgura va solo del lado hembra). Los
errores (arista curva o corta, contorno abierto o hueco, dientes que no caben, ranuras fuera del objeto, cruces,
longitudes distintas, objeto bloqueado o no vectorial) y los campos fuera de rango **no** hacen fallar el comando:
vuelven en `error` (con `field` si es de un parámetro). La interfaz reemplaza los objetos por id en un solo paso de
deshacer. No está en `REMOTE_COMMANDS` (la tablet no lo usa).
