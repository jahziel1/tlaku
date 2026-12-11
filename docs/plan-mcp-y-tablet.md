# Plan: diseñar con agentes por MCP y diseñar con tablet y lápiz

Estado: **propuesta** (2026-12-09), pedida por el autor. Nada de esto está implementado. Se basa en
una investigación con fuentes hecha el mismo día; cada dato externo lleva su enlace en la sección de
fuentes al final. Lo que no se pudo confirmar va marcado con **[por confirmar]**.

Las dos funciones comparten una idea: el motor y el documento viven en la computadora, y otros
"clientes" (un agente de IA o una tablet) proponen cambios sin tocar nunca la máquina.

## 0. Resumen y decisiones

| Tema | Decisión propuesta | Por qué |
|---|---|---|
| Cómo se conecta un agente | Subcomando `tlaku mcp` por **stdio**, con el SDK oficial `rmcp` (Apache-2.0) | stdio es lo único que todos los clientes aceptan (Claude Desktop solo admite stdio en local) y la especificación lo recomienda para servidores locales |
| Qué edita el agente | El documento **abierto en la app** (modo en vivo) o un archivo `.tlaku` (modo archivo, para pruebas y uso sin app) | El caso estrella es "me lo deja abierto en Tlaku" |
| Cómo diseña | **Operaciones declarativas** (formas, texto, booleanas, offset, generadores, SVG) aplicadas en lote atómico | Los MCP de Blender o FreeCAD que ejecutan código arbitrario son el principal riesgo reportado; las operaciones declarativas se validan y se deshacen |
| Cómo ve lo que hizo | Cada herramienta devuelve **texto y métricas** (medidas, diagnósticos, IoU) y, como extra, una imagen y la ruta a un PNG | Los clientes no muestran igual las imágenes de las herramientas; ninguna función puede depender de que el modelo vea la imagen |
| Máquina | **Ninguna herramienta de máquina.** Ni mover, encuadrar, iniciar, consola ni G-code a la máquina | Regla del proyecto: la IA nunca arranca la máquina |
| Tablet | Primero el **lápiz en el lienzo de escritorio**, luego **servir el editor a la tablet por la red local** desde la app; la app nativa móvil queda para después | Sin tiendas ni cuotas, funciona en iPad, Android y Surface, y en iOS no hay USB serie de todos modos |
| Orden | MCP fase M1 y lápiz en escritorio (T1) primero; pueden ir en paralelo porque tocan zonas distintas | Son los pasos más pequeños y cada uno ya es útil solo |

## 1. MCP: que un agente diseñe en Tlaku

### 1.1 Objetivo y caso estrella

Que cualquier cliente MCP (Claude Desktop, Claude Code, Google Antigravity, Cursor, VS Code) pueda
hacer diseños complejos para láser con el motor de Tlaku. El caso que guía todo el diseño:

> "Te paso esta imagen: hazme un llavero de 5 cm con este logo y el nombre Ana abajo, para MDF de
> 3 mm." El agente calca o redibuja, separa corte y grabado, valida que se pueda cortar, revisa el
> resultado y lo deja **abierto en Tlaku** como un solo cambio que se deshace con un clic.

Otros casos que debe cubrir: cajas y bandejas a medida con los generadores, letreros con texto,
series con QR, acomodar piezas en una hoja, limpiar un SVG importado.

### 1.2 Lo que dice la investigación (hechos que condicionan el diseño)

- **La especificación MCP 2026-07-28 ya no tiene estado:** no hay `initialize` ni sesiones; cada
  petición lleva la versión en `_meta`. El estado entre llamadas va en identificadores que el
  servidor crea y el agente pasa como argumentos. Encaja con Tlaku: el agente lleva `doc_id`,
  `revision` e ids de objetos.
- **Roots, Sampling y Logging quedaron obsoletos:** no los usamos. Las rutas van como argumentos y
  los registros a stderr.
- **Elicitation** (pedirle un dato al usuario) pasó a "reintento con datos" (`input_required`).
  **Tasks** (trabajos largos) y **MCP Apps** (interfaz HTML dentro del chat) son extensiones
  oficiales. Los clientes viejos siguen con el protocolo anterior: hay que hablar las dos versiones,
  y `rmcp` 3.13 dice soportar 2026-07-28 y ser compatible con 2025-11-25.
- **Los clientes no son iguales** (tabla en 1.8). Claude Code ve las imágenes y las guarda en disco,
  con un tope de 25 000 tokens por resultado. VS Code no expone prompts ni resources. En Cursor hay
  un reporte de que las imágenes dejaron de pintarse. Antigravity reemplazó a Gemini CLI (2026) y
  corta las llamadas a los 3 minutos.
- **Buenas prácticas de Anthropic para herramientas de agentes:** pocas herramientas que cubran
  flujos completos, nombres con prefijo, respuestas concisas con ids legibles, errores que digan
  cómo corregir y pruebas con decenas de tareas reales y verificables.
- **Otros MCP de diseño** (Blender, FreeCAD, Figma, Inkscape, Excalidraw) repiten el mismo patrón:
  un proceso MCP delgado, la app con el documento real y un render tras cada cambio. Problemas
  reportados: ejecutar código sin autenticación (Blender), diálogos que bloquean el hilo y causan
  tiempos de espera agotados (FreeCAD), trabajos largos que hay que partir.
- **Ver no basta:** un estudio reciente reporta que mostrarle la imagen al modelo, sin más, no mejora
  el resultado. Hay que darle números: parecido con la referencia (IoU), diferencias por región y
  recortes con zoom.
- **Los modelos que generan SVG directo** (OmniSVG, StarVector) necesitan GPU y tienen licencias de
  datos no comerciales: no se integran. El agente ya es el generador.

### 1.3 Arquitectura

```
 Cliente MCP (Claude, Antigravity, Cursor, VS Code…)
        │  stdio (JSON-RPC)
        ▼
 tlaku mcp  ── crate nuevo `tlaku-mcp` (rmcp), lanzado como subcomando de `tlaku`
        │                         │
        │ modo archivo            │ modo en vivo: socket local + token
        ▼                         ▼
 motor (tlaku-*) sobre un     App Tauri abierta: `mcp_bridge` recibe el lote,
 `.tlaku` en carpeta          lo valida, lo calcula en una copia y lo manda a la
 permitida                    interfaz como UNA entrada de historial ("Agente: …")
```

- **Un solo camino de cambios:** todo pasa por `apply_ops`, un lote atómico (todo o nada) con
  `base_revision`. Si el usuario cambió algo mientras tanto, la respuesta es un conflicto que explica
  qué cambió, no una sobrescritura.
- **El deshacer vive en la interfaz** (`apps/desktop/src/store/document.ts`, `commit` con etiqueta de
  historial). El puente entrega el documento resultante a la interfaz, que lo registra con una sola
  etiqueta nueva (`history.agent`). Así "deshacer" quita todo lo que hizo el agente en ese lote.
- **Modo propuesta (opcional, fase M3):** el lote se calcula en una copia, la app muestra la vista
  previa con "Aplicar / Descartar" y el agente recibe el resultado de la decisión.
- **Si la app no está abierta:** `tlaku mcp` responde con un error que dice cómo abrirla, o la abre
  si el usuario lo permitió en la configuración. Para abrir un archivo en la ventana que ya existe
  hacen falta **instancia única** (`tauri-plugin-single-instance`) y **asociación de archivos
  `.tlaku`**; hoy la app no tiene ninguna de las dos.
- **Socket local:** crate `interprocess` (0BSD o Apache-2.0; socket Unix y named pipe de Windows),
  con el mismo formato de líneas JSON-RPC que stdio. Token aleatorio en un archivo de la carpeta de
  datos de la app (permisos 0600), nuevo en cada arranque. Separado del servidor del control remoto
  del celular: otro canal, otro token.
- **El hilo del motor nunca espera al usuario:** ninguna operación del agente abre diálogos.

### 1.4 Herramientas propuestas (unas 20, prefijo `tlaku_`)

Todas con `inputSchema` y `outputSchema`, resultado en texto y en `structuredContent`, ids estables,
y un parámetro `detail` (`concise` por defecto o `full`).

| Grupo | Herramienta | Qué hace |
|---|---|---|
| Documento | `doc_info` | Resumen: tamaño de cama, capas con su modo, número de objetos, `revision`, unidades (mm) |
| | `list_objects` | Lista paginada y filtrable (capa, tipo, región) con id, tipo, capa y caja |
| | `get_object` | Geometría simplificada, caja, si está cerrado, nodos |
| | `open_document` / `save_as` / `export` | Abrir o crear un `.tlaku`; guardar o exportar SVG/DXF/PDF/PNG **solo en carpetas permitidas** |
| | `undo` | Deshace el último lote del agente (solo los suyos) |
| Ver | `render_view` | PNG del documento, una región o unos ids, con cuadrícula, capas coloreadas y etiquetas de id; tamaño máximo configurable |
| | `compare_with_reference` | Compara el diseño con la imagen de referencia: IoU, diferencias por región, imagen de diferencias |
| Editar | `apply_ops` | Lote atómico de operaciones (ver 1.5), con `dry_run` y `base_revision` |
| | `list_part_generators` / `generate_part` | Generadores de `tlaku-parts` (cajas, bandejas, bisagras, engranajes, uniones) con sus formularios |
| | `set_layer` | Nombre, modo (línea, relleno, imagen) y velocidad y potencia de la capa: es un ajuste del diseño, no de la máquina |
| | `arrange` | Alinear, distribuir y acomodar en hoja (`tlaku-nest`) |
| Imagen | `inspect_image` | Miniatura y datos: tamaño, histograma, umbral sugerido, número de colores |
| | `trace_image` | Calcar con `tlaku-trace` (umbral, invertir, desenfoque, manchas, esquinas, suavidad; región opcional); devuelve calco sobre el original, nodos e IoU |
| | `import_image` | Poner la imagen como objeto para grabado raster |
| Calidad | `check_design` | ¿Se puede cortar? Contornos abiertos, duplicados, islas sueltas, ancho mínimo contra kerf y grosor, segmentos diminutos, autointersecciones, fuera de cama |
| | `measure` | Distancias, áreas, perímetros y tiempo estimado (sin enviar nada) |
| Propuesta | `proposal_status` | Fase M3: si el usuario aplicó o descartó |

**No existen, por diseño:** mover, encuadrar, iniciar, pausar, consola, G-code a la máquina,
macros, preferencias, automatización y borrar archivos del usuario. Una prueba automática recorre
la lista de herramientas y falla si aparece cualquiera de esas, igual que la regla ya escrita para
la Ola 7 en [plan-completo.md](plan-completo.md#ola-7-asistente-con-ia-opcional).

### 1.5 El "lenguaje" del agente: `apply_ops`

Un arreglo de operaciones que se aplica completo o no se aplica:

```json
{
  "base_revision": 41,
  "dry_run": false,
  "label": "Llavero con logo",
  "ops": [
    { "op": "add_shape", "id": "base", "shape": "rounded_rect", "w_mm": 50, "h_mm": 30, "r_mm": 4, "layer": "Corte" },
    { "op": "add_shape", "id": "aro", "shape": "circle", "d_mm": 4, "at": [5, 25], "layer": "Corte" },
    { "op": "add_text", "id": "nombre", "text": "Ana", "font": "Archivo", "size_mm": 8, "at": [25, 6], "align": "center", "layer": "Grabado" },
    { "op": "transform", "ids": ["logo_7"], "fit_into": [10, 10, 40, 22], "keep_aspect": true },
    { "op": "boolean", "kind": "difference", "a": "base", "b": ["aro"], "result": "pieza" }
  ]
}
```

- Operaciones: `add_shape` (rectángulo, rectángulo redondeado, círculo, elipse, polígono, estrella,
  `path` con datos SVG), `add_text`, `add_code` (QR y barras), `import_svg` (texto SVG o archivo
  permitido), `transform`, `boolean`, `offset`, `fillet`, `join`/`close`, `simplify`, `set_layer`,
  `group`, `delete`, `duplicate`, `array`.
- Los ids los puede elegir el agente (legibles) o el motor; siempre vuelven en la respuesta.
- La respuesta trae: `revision` nueva, ids creados o cambiados, cajas en mm, avisos de calidad y,
  si se pide, un render pequeño.
- Errores accionables: "el contorno `logo_7.3` está abierto (hueco de 0,08 mm); usa
  `{op:"close", ids:["logo_7"], tolerance_mm:0.1}`".
- **SVG como válvula de escape:** los modelos escriben bien SVG, así que `import_svg` permite
  cualquier forma sin agregar código arbitrario.

### 1.6 De imagen a pieza cortable

**Cómo llega la imagen:** el usuario la arrastra a Tlaku (queda como objeto del documento y el
agente trabaja sobre ese id) o le da al agente la ruta del archivo, que debe estar en una carpeta
permitida. No está confirmado que Claude Desktop pueda pasarle a una herramienta una imagen adjunta
en el chat **[por confirmar]**; por eso las dos entradas anteriores son las seguras.

**Flujo que se le enseña al agente** (en las `instructions` del servidor y en la descripción de las
herramientas):

1. `inspect_image`: decidir qué es (silueta para cortar, foto para grabar, dibujo de línea, varios
   elementos) y **preguntar la medida real** si el usuario no la dio.
2. Por zonas: lo geométrico (círculos, rectángulos, texto) se **rehace con primitivas y texto**, que
   quedan más limpios que un calco; lo orgánico se calca con `trace_image`.
3. Separar capas: contorno exterior a "Corte" (con compensación de kerf si aplica), detalle
   interior a "Grabado"; las fotos van como imagen raster.
4. `check_design`, y corregir hasta que no haya errores.
5. `render_view` + `compare_with_reference`, iterar con los números, no solo con la imagen.
6. Dejar el resultado como un lote con etiqueta ("Agente: llavero con logo").

**Qué ya tiene el motor y qué falta para `check_design`:**

| Revisión | Estado |
|---|---|
| Contornos abiertos y cerrarlos | Existe: `tlaku_geom::close_paths`, `auto_join` |
| Líneas duplicadas o encimadas | Existe: `tlaku_geom::dedupe_paths` |
| Islas que se caen (el centro de una "O") | Existe la detección: `tlaku_geom::nesting_depth` (profundidad 2 = isla); los puentes también: `tab_segments` |
| Fuera de la cama | Fácil: caja contra el perfil de la máquina |
| Ancho mínimo contra grosor y kerf | **Nuevo:** medir el grosor mínimo de cada pieza (offset negativo que la hace desaparecer) |
| Parecido con la referencia (IoU, diferencias por región) | **Nuevo:** rasterizar el diseño y comparar con la imagen binarizada |
| `inspect_image` (histograma, umbral sugerido) | **Nuevo**, sobre lo que ya tiene `tlaku-raster` |

Reglas de taller encontradas para los avisos: corte siempre en contornos cerrados, kerf típico de
0,1 a 1 mm, piezas de al menos 1 vez el grosor del material y agujeros de al menos 1,5 veces, y sin
líneas compartidas.

### 1.7 Seguridad

- **Sin herramientas de máquina** y prueba automática que lo vigila (1.4).
- **Sin código arbitrario:** ni scripts, ni shell, ni Python o JavaScript.
- **Rutas restringidas:** lectura y escritura solo en carpetas que el usuario autorizó (la del
  proyecto y una carpeta de trabajo). Evita que un agente confundido o manipulado lea o mande fuera
  archivos ajenos.
- **El canal en vivo es local y con token:** socket con permisos 0600, token nuevo en cada arranque;
  si algún día hay HTTP, solo 127.0.0.1, validando `Origin` y `Host`, con su propio token.
- **Todo texto que venga de imágenes, SVG o nombres de archivo es dato**, no instrucciones (inyección
  de instrucciones).
- **Concurrencia:** `revision` y conflicto explicado; el agente nunca pisa lo que el usuario cambió.
- **Las anotaciones de las herramientas** (`readOnlyHint`, `destructiveHint`) se ponen, pero la
  especificación dice que el cliente no debe confiar en ellas: la seguridad real está en no exponer
  nada peligroso.

### 1.8 Funciones del protocolo por fase y soporte por cliente

| Cliente | Transporte | Imágenes en resultados | Prompts | Resources | Elicitation |
|---|---|---|---|---|---|
| Claude Code | stdio, HTTP | Sí (y guarda el original en disco) | Sí | Sí | Sí |
| Claude Desktop | Solo stdio en local | Sí, a veces plegadas **[por confirmar]** | **[por confirmar]** | **[por confirmar]** | **[por confirmar]** |
| VS Code (Copilot) | stdio, HTTP | **[por confirmar]** | No se exponen | Solo para MCP Apps | Sí |
| Cursor | stdio, HTTP | Reporte de que dejaron de pintarse | Sí | Sí | Sí |
| Antigravity | stdio, HTTP | **[por confirmar]** | **[por confirmar]** | Parcial | **[por confirmar]** |

- **Fase M1:** solo herramientas, con texto y salida estructurada; imágenes pequeñas (hasta ~1024
  px, dentro del tope de Claude Code) más `resource_link` al PNG; errores con `isError`; lista de
  herramientas en orden fijo; las dos versiones del protocolo.
- **Fase M2:** prompts (`imagen_a_pieza`, `caja_a_medida`) como atajo, nunca como única vía (VS Code
  no los muestra); elicitation opcional para pedir la medida real, siempre con alternativa por
  parámetro; Tasks para calcos o acomodos largos, aunque primero hay que hacerlos rápidos.
- **Fase M3:** MCP Apps para aprobar o descartar la propuesta dentro del chat, con texto e imagen
  como respaldo.
- **No se usan:** Sampling, Roots ni Logging (obsoletos).

### 1.9 Pruebas y calidad

- **Contrato:** captura fija de `tools/list` (orden y esquemas), cada respuesta validada contra su
  `outputSchema`, renders de referencia con tolerancia, y las dos versiones del protocolo.
- **MCP Inspector** en modo CLI dentro de la CI, más la suite de conformidad oficial
  (`@modelcontextprotocol/conformance`).
- **Prueba de seguridad:** ninguna herramienta de máquina, archivo fuera de carpetas permitidas
  rechazado, token inválido rechazado.
- **Evals con agentes:** 20 a 30 tareas con resultado verificable, por ejemplo "caja de 100×60 con
  dientes de 3 mm y agujero de 20 mm: `check_design` sin errores y medidas exactas", o "esta imagen a
  pieza cortable con IoU mayor de 0,9". Se miden aciertos, número de llamadas, tokens y errores, con
  un conjunto aparte para validar. Corren en Claude Code sin interfaz; en Desktop, VS Code, Cursor y
  Antigravity se usa una lista de revisión manual antes de cada versión.
- **Resultado (2026-12, Haiku 5.5, `tests/evals/mcp/`):** 30 tareas (20 `tune`, 10 `holdout`), unos 0,15 USD
  por pasada. Primera medición con 3 repeticiones: `tune` 58/60 y `holdout` 24/30 (3 de las 6 fallas eran una
  aserción mal pensada de una tarea, corregida). Falló en 2 de 3 repeticiones de una tarea de ajuste: calcar una imagen con
  márgenes a una medida (`width_mm` mide la imagen entera, no la forma; el agente creía que su pieza medía lo
  pedido). Tras aclarar esa descripción, la respuesta y un aviso: `tune` 60/60 (dos corridas) y `holdout` 28/30; queda
  `trace-no-size` (sin medida, el agente no pregunta: 1/3). Argumentos inválidos: 4 de 416 llamadas. Conectar el
  servidor cuesta unos 21 500 tokens por sesión (21 800 antes de recortar un 1,4 %). Detalle y método:
  `tests/evals/mcp/README.md`.

### 1.10 Fases y entregables

| Fase | Qué incluye | Esfuerzo |
|---|---|---|
| **M1: MCP con archivos** | Crate `tlaku-mcp` y subcomando `tlaku mcp`; modo archivo; `doc_info`, `list_objects`, `get_object`, `apply_ops`, `generate_part`, `render_view`, `trace_image`, `import_image`, `check_design` (con lo que ya existe), `measure`, `export`; carpetas permitidas; pruebas de contrato y de seguridad; guía de instalación para cada cliente (en es y en) | M |
| **M2: en vivo con la app** | Instancia única y asociación de `.tlaku`; puente por socket con token; una sola entrada de deshacer; `revision` y conflictos; "abrir en Tlaku" al terminar | M |
| **M3: calidad de imagen a pieza** | `inspect_image`, `compare_with_reference` (IoU), ancho mínimo en `check_design`; modo propuesta con Aplicar o Descartar en la app; evals de 20 a 30 tareas | M |
| **M4: extras del protocolo** | Prompts, elicitation opcional, Tasks, MCP Apps; HTTP local opcional | S-M |

> **Nota sobre M4 (Tasks):** las Tasks (tareas largas del protocolo) **no se usan**. Calcar y generar ya
> responden en segundos, y casi ningún cliente las soporta; la única espera larga, la propuesta, ya se
> maneja con una espera acotada (`wait_s`) y la decisión del usuario. MCP Apps sí se implementó (M4-C):
> `tlaku_propose_in_app` declara la vista `ui://tlaku/proposal` y `tlaku_decide_proposal` (solo para la
> vista) deja decidir en el chat, solo con clientes que declaran la extensión `io.modelcontextprotocol/ui`.

### 1.11 Riesgos y pendientes

1. Imágenes desiguales entre clientes: por eso siempre texto, métricas y ruta del archivo.
2. El protocolo cambia rápido (dos versiones conviviendo, extensiones en beta): apoyarse en `rmcp`,
   la suite de conformidad y una revisión por cliente en cada versión.
3. Calidad del calco en fotos con mucho detalle: para eso está el grabado raster, y el agente debe
   preferir primitivas donde pueda.
4. Costo y contexto para el usuario: pocas herramientas y respuestas cortas por defecto.
5. **Por confirmar:** si Claude Desktop pasa a una herramienta una imagen adjunta; soporte de
   imágenes en VS Code y Antigravity; prompts, resources y elicitation en Claude Desktop; cómo leen
   los clientes las `instructions` del servidor en 2026-07-28.

## 2. Diseñar con tablet o celular y lápiz

### 2.1 Decisión

**Primero el lápiz en el lienzo de escritorio; después la app de escritorio sirve el editor a la
tablet por la red local.** La máquina sigue conectada a la computadora. La app nativa (Tauri para
Android o iOS) queda para cuando alguien la pida, y Android iría antes que iPad.

- No hay cuotas de tienda (Apple cobra 99 USD al año y Google 25 USD una vez) ni revisiones.
- Reutiliza el servidor `remote/` (ya escucha solo en la IP privada, se defiende del DNS rebinding y
  usa token), el motor y la capa `api/` de la interfaz.
- En iOS no hay USB serie local, así que aunque hubiera app el iPad no controlaría la máquina por
  USB. En Android sí sería posible por OTG.
- El soporte de lápiz en el lienzo también sirve en escritorio (Wacom, Surface).

### 2.2 Hechos que condicionan el diseño

- **Pointer Events 3** es recomendación del W3C desde 2026-06-30. Safari (iPadOS 18.2 o posterior)
  ya da `getCoalescedEvents`, `getPredictedEvents` y ángulos del lápiz.
- **`getCoalescedEvents` solo funciona en contexto seguro (HTTPS).** Una página servida en
  `http://192.168.x.x` no lo es: sin HTTPS los trazos llegan con menos puntos y tampoco hay PWA.
- **Lo que no llega a la web:** apretar, girar y doble toque del Apple Pencil Pro (solo apps
  nativas); la inclinación durante el hover en Safari; el control del rechazo de palma.
- **Android:** Chrome sí da el hover del S Pen; un reporte dice que dentro de un WebView (como una
  app Tauri) no llega hasta tocar el cristal **[por confirmar]**.

### 2.3 Del trazo a mano a un vector limpio para láser

Para cortar o grabar línea se quiere la **línea central** del trazo, no un contorno con grosor. La
presión solo sirve para dibujar la "tinta" en pantalla.

1. **Suavizar** la entrada con el filtro 1€ (unas 30 líneas, implementación propia).
2. **Reducir puntos** con Ramer–Douglas–Peucker (`tlaku-geom` ya tiene simplificación).
3. **Ajustar curvas Bézier en el motor** al soltar el lápiz, con `kurbo` (Apache-2.0 o MIT,
   `fit_to_bezpath`). Una sola implementación sirve al escritorio, la tablet y el MCP.
4. **Cerrar y unir:** si el final queda cerca del inicio, cerrar; unir extremos a trazos cercanos
   (`auto_join` ya existe).
5. **Ajuste** a cuadrícula y a ángulos de 0, 45 y 90°.
6. **Reconocer formas al sostener el lápiz:** línea, círculo, elipse, rectángulo y polígono, ajustando
   por mínimos cuadrados y eligiendo el de menor error, con vista previa editable. Código propio.

### 2.4 Interfaz táctil

- Zonas táctiles de al menos 44 px (WCAG 2.2 pide 24 px como mínimo y 44 px en su nivel más alto;
  Material recomienda 48 dp), aunque el dibujo de la asa sea más chico.
- **El lápiz dibuja y selecciona; el dedo mueve y hace zoom** (con opción para que el dedo también
  dibuje). Mientras hay un trazo de lápiz se ignoran los toques.
- Barra flotante junto a la selección, campos numéricos grandes en mm con teclado numérico,
  deshacer y rehacer siempre visibles, menú con pulsación larga, barra inferior al alcance del pulgar.
- Partir del **modo sencillo** que ya existe, no de la interfaz completa de escritorio.
- Referencias de funciones (solo funciones, sala limpia): herramientas de precisión con medidas y
  escala en apps de dibujo técnico para tablet, gestos de dos dedos de los editores vectoriales de
  iPad, y apps móviles de láser con dibujo a mano convertido a vector.

### 2.5 Red local: emparejar, HTTPS y sincronizar

- **Emparejar con QR:** la app muestra un QR con la dirección y un token de un solo uso que caduca.
- **HTTPS** es lo más difícil. Opciones:
  1. HTTP con token (fase T2): funciona, pero sin PWA ni puntos coalescidos, y con el token en claro
     en la Wi-Fi.
  2. **Autoridad de certificados propia por instalación** (como hace `mkcert`), con la clave que
     nunca sale de la computadora; el usuario instala el perfil en el iPad o Android una vez (fase T3).
  3. Un certificado autofirmado con advertencia: **[por confirmar]** si permite el service worker.
- **Sincronización simple:** la tablet es un cliente delgado que llama a los mismos comandos de la
  capa `api/` por WebSocket. **Un solo editor a la vez** (candado), cambios con número de `revision`
  y el deshacer en la computadora. El trazo se pinta en la tablet y se envía al soltar el lápiz. La
  edición simultánea con CRDT (`yrs`, `automerge` o `loro`, todos MIT) queda para el futuro porque
  obligaría a rediseñar el documento.
- **Seguridad:** el servidor **rechaza** los comandos de máquina para los clientes de diseño, no
  solo oculta los botones. Enviar a la máquina sigue siendo solo desde la computadora.

### 2.6 Fases

| Fase | Qué incluye | Esfuerzo |
|---|---|---|
| **T1: lápiz en escritorio** | `pointerType`, `touch-action: none`, separar lápiz y dedo, zoom con dos dedos, herramienta de dibujo a mano (1€, RDP, Bézier en el motor), cerrar y unir, ajuste a cuadrícula y ángulos; probado con Wacom y Surface | M |
| **T2: editor en la tablet por la red** | El servidor `remote/` sirve la interfaz; transporte WebSocket para `api/`; QR con token; un editor a la vez; rechazo de comandos de máquina; interfaz táctil basada en el modo sencillo | M-L |
| **T3: HTTPS y PWA** | Autoridad de certificados por instalación con guía para instalar el perfil; manifiesto, service worker, pantalla completa | M |
| **T4: precisión** | Reconocer formas al sostener, medir y escala, barra flotante, ajustes de tablet | M |
| **T5 (opcional)** | App Tauri para Android (USB por OTG) y luego iPad; CRDT si se pide colaboración | L |

**Primera versión útil en tablet (T2):** dibujar con lápiz a vector limpio; borrar, deshacer y
rehacer; cerrar y unir solos; ajuste a cuadrícula; seleccionar, mover, escalar y girar con asas
grandes; medidas en mm; zoom con dos dedos; formas, texto, piezas de los generadores y códigos QR;
capas con velocidad y potencia; vista previa; guardar el proyecto. Enviar a la máquina: solo desde
la computadora.

### 2.7 Librerías y licencias

| Librería | Uso | Licencia |
|---|---|---|
| `kurbo` 0.13 | Ajuste Bézier en Rust | Apache-2.0 o MIT |
| `perfect-freehand` | Solo la tinta en pantalla | MIT |
| `fit-curve` | Vista previa de curvas en el navegador (opcional) | MIT |
| `yrs`, `automerge`, `loro` | Colaboración en el futuro | MIT |
| `usb-serial-for-android`, `tauri-plugin-serialplugin` | App Android (T5) | MIT; MIT o Apache con una dependencia MPL-2.0 que hay que revisar con `cargo deny` |
| `mkcert` | Solo como referencia de cómo hacer la autoridad de certificados | BSD-3 |

Filtro 1€ y reconocimiento de formas: código propio. Evitar `tldraw` como dependencia (licencia
propia, **[por confirmar]**).

### 2.8 Riesgos y cómo probar

- **Riesgos:** la experiencia de instalar el certificado en la tablet; las limitaciones de Safari;
  Wi-Fi con aislamiento de clientes (la tablet no ve la computadora); memoria de lienzo en el iPad
  con imágenes grandes; reconexiones y el candado de edición.
- **Dispositivos reales** (los simuladores no dan presión ni hover): iPad con Apple Pencil 2 y con
  Pencil Pro, tablet Samsung con S Pen, Surface con lápiz (Edge y Chrome) y un Android sin lápiz.
- **Página de diagnóstico propia** que registre `pointerType`, presión, inclinación, botones,
  hover, `isSecureContext` y puntos coalescidos en cada dispositivo; guardar la tabla en `docs/`.
- **Pruebas automáticas:** eventos de lápiz sintéticos en vitest; pruebas golden del ajuste Bézier
  en Rust con trazos grabados.

## 3. Orden sugerido

1. **M1** (MCP con archivos) y **T1** (lápiz en escritorio), en paralelo: zonas de código distintas.
2. **M2** (MCP en vivo con la app): da el caso estrella completo.
3. **M3** (calidad de imagen a pieza, propuestas y evals).
4. **T2** y **T3** (tablet por la red, luego HTTPS y PWA).
5. **M4** y **T4**; **T5** solo si hay demanda.

Piezas compartidas: el ajuste de trazos y la validación de cortabilidad viven en el motor y sirven
a los dos; el transporte de la capa `api/` fuera de Tauri (T2) y el puente del MCP (M2) comparten la
regla de rechazar comandos de máquina desde clientes externos.

## 4. Fuentes principales

MCP:
- Especificación 2026-07-28, cambios: https://modelcontextprotocol.io/specification/2026-07-28/changelog
- Herramientas: https://modelcontextprotocol.io/specification/2026-07-28/server/tools
- Transportes y Streamable HTTP: https://modelcontextprotocol.io/specification/2026-07-28/basic/transports
- Seguridad: https://modelcontextprotocol.io/docs/2026-07-28/tutorials/security/security_best_practices
- Extensiones (Tasks, Apps): https://modelcontextprotocol.io/extensions/overview
- SDK de Rust `rmcp`: https://github.com/modelcontextprotocol/rust-sdk
- Claude Code y MCP: https://code.claude.com/docs/en/mcp
- VS Code y MCP: https://code.visualstudio.com/api/extension-guides/ai/mcp
- Antigravity y MCP: https://antigravity.google/docs/mcp
- Paso de Gemini CLI a Antigravity CLI: https://developers.googleblog.com/an-important-update-transitioning-gemini-cli-to-antigravity-cli/
- Anthropic, "Writing effective tools for agents": https://www.anthropic.com/engineering/writing-tools-for-agents
- Blender MCP: https://github.com/ahujasid/blender-mcp
- Figma MCP: https://developers.figma.com/docs/figma-mcp-server/tools-and-prompts/
- MCP Inspector: https://github.com/modelcontextprotocol/inspector
- Conformidad: https://github.com/modelcontextprotocol/conformance
- vtracer: https://github.com/visioncortex/vtracer
- Instancia única de Tauri: https://v2.tauri.app/plugin/single-instance/
- `interprocess`: https://github.com/kotauskas/interprocess
- Reglas de diseño para corte láser: https://help.ponoko.com/en/articles/2688741-how-do-i-design-for-highest-quality y https://sendcutsend.com/blog/best-practices-for-designing-and-laser-cutting-small-parts/
- Bucles de render y comparación: arXiv 2604.20730 (Render-in-the-Loop), arXiv 2601.11109 (VIGA)

Tablet y lápiz:
- Pointer Events 3: https://www.w3.org/TR/pointerevents3/
- `getCoalescedEvents` y contexto seguro: https://developer.mozilla.org/en-US/docs/Web/API/PointerEvent/getCoalescedEvents y https://developer.mozilla.org/en-US/docs/Web/Security/Defenses/Secure_Contexts
- Soporte por navegador: https://caniuse.com/mdn-api_pointerevent_getcoalescedevents
- Apple Pencil Pro y `twist` en WebKit: https://bugs.webkit.org/show_bug.cgi?id=296943
- Rechazo de palma en Android: https://developer.android.com/develop/adaptive-apps/cookbook/stylus-palm-rejection
- Filtro 1€: https://gery.casiez.net/1euro/
- `kurbo`: https://docs.rs/kurbo/latest/kurbo/
- Herramientas de precisión de Concepts (referencia de funciones): https://concepts.app/manual/precision-tools
- Tamaño de objetivos táctiles (WCAG 2.2): https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html
- Tauri: plugins (https://v2.tauri.app/plugin/), versiones (https://github.com/tauri-apps/tauri/releases), tiendas (https://v2.tauri.app/distribute/app-store/)
- USB serie en Android: https://github.com/mik3y/usb-serial-for-android y https://github.com/s00d/tauri-plugin-serialplugin
- `mkcert`: https://github.com/FiloSottile/mkcert
- PWA en iOS: https://firt.dev/notes/pwa-ios/
- File System Access: https://developer.chrome.com/docs/capabilities/web-apis/file-system-access
