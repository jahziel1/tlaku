# Diseño de la fase T2: el editor en la tablet por la red local

Complementa la sección 2 de [plan-mcp-y-tablet.md](plan-mcp-y-tablet.md). T2 se parte en dos:

- **T2a (hecho):** servir la interfaz, transporte WebSocket con lista blanca, emparejamiento,
  candado de editor y el diálogo de la computadora. Código en `apps/desktop/src-tauri/src/design_remote/`
  y `apps/desktop/src/api/remote.ts`.
- **T2b-1 (hecho):** sincronizar el documento (sección 8), calco por bytes, idioma en el `hello` y el
  arranque en modo tablet con el lienzo existente. Código en `design_remote/docsync.rs`,
  `features/tablet/{sync,deskSync,diskPaths,TabletEditor,traceBytes}.ts(x)`.
- **T2b-2 (hecho):** la interfaz táctil propia (barra inferior, zonas de 44 px, barra flotante, campos
  grandes en mm, pulsación larga), la interfaz del calco con la cámara y el manual de usuario
  ([manual/06c-disenar-desde-tablet.md](manual/06c-disenar-desde-tablet.md)). Sección 8b.

Regla de oro: **ningún cliente de diseño puede conectar, mover, enviar ni arrancar la máquina, ni leer
o escribir archivos del disco.** Se rechaza en el servidor, con prueba.

## 1. Decisiones

| Tema | Decisión |
|---|---|
| Servidor | **Módulo hermano `design_remote/`**, otro puerto (47803; si está ocupado, uno libre) y otra autenticación que `remote/` (el control remoto del celular). Encender uno no enciende el otro. Comparte con `remote/` solo `net` (direcciones, par local) y los filtros `host_is_ip` y `origin_matches`. |
| Interfaz | La misma que la app: archivos embebidos que Tauri ya trae, leídos con `AppHandle::asset_resolver()`. Sin servidor de archivos aparte ni copia del `dist`. |
| Transporte | WebSocket `GET /design/ws`, mensajes JSON de texto (protocolo v1). Es el tercer transporte de `api/`, junto a Tauri y mock. |
| Comandos | **Lista blanca cerrada** de 13 comandos de cálculo puro (sección 4). Lo demás se rechaza con `forbidden`. |
| Emparejamiento | QR con `http://ip:puerto/#pair=<código>`; código de un solo uso, 128 bits, caduca a los 2 minutos; se canjea por una cookie de sesión. |
| Un editor a la vez | Candado por sesión, con 30 s de gracia para reconectar. La PC ve quién edita y puede expulsarlo. |
| HTTPS | No en T2 (sección 9). La pantalla avisa que el tráfico va sin cifrar. |
| Apagado de fábrica | Sí. Se enciende en Ayuda > «Diseñar desde una tablet…». Al apagarlo se borran todas las sesiones. |

## 2. Cómo se sirve la interfaz

- `GET /` y `GET /<archivo>` devuelven lo que `asset_resolver().get(ruta)` entrega (producción: los
  archivos embebidos; desarrollo con `devUrl`: lo que haya en `frontendDist`, hay que haber compilado
  la interfaz). Tauri cae en `index.html` para rutas que no existen; el servidor lo convierte en 404
  cuando la ruta pide un archivo con extensión, para que un script que falta no devuelva HTML.
- Solo se sirven rutas de segmentos `[A-Za-z0-9._@-]` (sin `..`, sin `\`, sin `%`): no hay forma de salir
  del conjunto de archivos embebidos, ni siquiera con el respaldo de desarrollo, que lee del disco.
- Los archivos estáticos **no piden sesión**: son el código de la app, sin datos de nadie. Todo lo
  demás (`/design/ws`) sí.
- Cabeceras de toda respuesta: `Cache-Control: no-store` (salvo `assets/*`, que lleva huella en el
  nombre: `private, max-age=86400`), `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`,
  `X-Frame-Options: DENY`, sin ninguna cabecera CORS y
  `Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws://<host>; worker-src 'self' blob:; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`.
  El `ws://<host>` va explícito porque no todos los navegadores toman `'self'` para WebSocket. Sin
  `unsafe-eval` ni scripts en línea (la compilación de Vite no los genera).
- Filtros de red (los de `remote/`): el par debe ser una dirección local, `Host` debe ser una IP
  (defensa contra DNS rebinding) y, si el navegador manda `Origin`, debe ser este mismo servidor
  (también en el `GET` del WebSocket, contra el secuestro desde otro sitio). Los `POST` exigen además
  `X-Requested-With`.

## 3. Transporte WebSocket (protocolo v1)

`api/remote.ts` implementa `LaserApi` sobre el canal. El navegador no puede leer el estado HTTP de un
«upgrade» fallido, así que **la autenticación y el candado se resuelven dentro del canal**.

Servidor a cliente:

| Mensaje | Cuándo |
|---|---|
| `{"event":"hello","protocol":1,"app_version":"…","session":"<id>"}` | Entró. Primer mensaje. |
| `{"event":"unauthorized","message":"…"}` y cierre 4401 | Sin sesión válida. |
| `{"event":"busy","holder":"iPad · Safari","message":"…"}` y cierre 4409 | Otra tablet es el editor. |
| `{"event":"closed","reason":"revoked"}` y cierre | La PC la expulsó, apagó el servidor o la misma tablet abrió otra conexión. |
| `{"id":n,"ok":true,"result":…}` | Respuesta de un comando. |
| `{"id":n,"ok":false,"error":{"code":"…","message":"…"}}` | Error. Códigos: `forbidden`, `bad_args`, `failed`, `bad_request`, `too_many_requests`. |

Cliente a servidor: `{"id":n,"cmd":"freehand_fit","args":{…}}`. `id` es un entero o un texto; `args` lleva
las **mismas claves** que recibiría `invoke` (por eso la lista blanca llama a las mismas funciones).
Los mensajes de error vienen en el idioma del motor de la PC.

Límites: mensaje de hasta 16 MiB, 4 comandos en curso por conexión (el cuarto sobrante recibe
`too_many_requests`), solo texto (un mensaje binario recibe `bad_request`), el servidor manda un ping
cada 10 s y cierra si en 45 s no oye nada. Los comandos corren en tareas aparte: el canal sigue
atendiendo mientras se calcula.

## 4. Lista blanca de comandos

Una tablet solo puede pedir **cálculo puro de edición**: entra geometría o texto y sale geometría o
texto. Criterios para entrar: (1) no recibe una ruta ni toca el disco; (2) no toca estado global de la
app (preferencias, biblioteca de materiales, idioma del motor); (3) no habla con la máquina ni con la
red; (4) no deja nada guardado.

| Comando | Para qué |
|---|---|
| `freehand_fit` | Trazo a mano a línea central con Bézier, cerrar, unir y ángulos |
| `geometry_op` | Booleanas, soldar, offset, limpieza |
| `shape_op` | Recortar, separar, redondear esquinas, ranuras |
| `warp_objects`, `hull_outline`, `tangent_circles` | Deformar, contorno envolvente, círculos tangentes |
| `text_outline`, `font_capabilities`, `list_fonts` | Texto a contornos y fuentes |
| `generate_code` | QR y códigos de barras |
| `list_generators`, `generate_part` | Generadores de piezas |
| `review_design` | Revisar el diseño |
| `trace_image_bytes` | Calco de una foto que llega por sus bytes |
| `design_cut_preview` | Vista previa del corte (recorrido, orden, tiempo), sin máquina ni disco (T2c-B) |

**Quedan fuera a propósito** (con su motivo; ver la nota del módulo `dispatch.rs`):

- Máquina: `connect`, `jog*`, `start_job`, `frame_*`, `fire_test`, `machine_*`, `probe_*`, `ruida_*`,
  `galvo_*`, `lhy_*`, `continue_*`… y todo el grupo de conexión.
- Archivos: `import_file*`, `save_project`, `load_project`, `export_*`, `print_design`, `read_csv`,
  `probe_images`, `import_shx_fonts`, `save_*`, autoguardado, versiones, historial, respaldos.
- Estado global: `load_preferences`, `save_preferences`, `set_engine_locale`, plantillas, materiales,
  actualizador, automatización, `remote_*`, `design_remote_*`, ventanas.
- `trace_image` (calco) y `preview_image`/`tonal_preview`/`vectors_to_bitmap`: reciben **rutas** del
  disco. El calco desde la tablet usa el comando nuevo **`trace_image_bytes`** (T2b-1, ya en la lista):
  recibe los bytes en base64, nunca una ruta.
- `compute_job`, `nest_*`: `compute_job` lee la posición del cabezal de la máquina y acepta rutas, así que
  **no entra**; su versión pura **`design_cut_preview`** (T2c-B, sección 8d) sí. `nest_*` siguen fuera.

**Cómo se hace cumplir.** `dispatch(cmd, args)` decide por nombre exacto *antes* de mirar los
argumentos; lo que no está en `ALLOWED` devuelve `forbidden` sin ejecutar nada. El cliente repite la
lista (`REMOTE_COMMANDS`) solo para fallar rápido con `not_available`; no es una defensa.

**Pruebas** (en `design_remote/dispatch.rs` y `design_remote/tests.rs`): la lista es exactamente la de
arriba; **todos los comandos registrados en `generate_handler!` (se leen de `lib.rs`) que no están en
la lista se rechazan**, tanto en el despachador como por el WebSocket real y con argumentos
peligrosos; una lista de comandos de máquina, archivos y ajustes que jamás deben pasar; nombres casi
iguales o con trucos de mayúsculas, espacios o `\0`; y, en vitest, que `REMOTE_COMMANDS` coincide con
`ALLOWED` y que todos los demás métodos de `LaserApi` fallan sin tocar la red.

## 5. Arranque de la interfaz en modo tablet

- **Detección:** `resolveApiKind()` da `remote` cuando la compilación es la de Tauri (`VITE_API=tauri`)
  pero la página corre en un navegador sin `window.__TAURI_INTERNALS__`. No hace falta ningún parámetro:
  la página que sirve `design_remote/` es la misma de la app.
- **Arranque** (`features/tablet/boot.ts`): si la dirección trae `#pair=<código>`, `POST /design/pair`
  (una sola vez, aunque React monte dos veces), borra el código de la barra con `history.replaceState`
  y abre el WebSocket. Si falla, dice por qué (sin emparejar, otra tablet edita, expulsada, sin red) y
  ofrece reintentar.
- **Lo que no se arranca en la tablet** (porque llamaría a comandos fuera de la lista y solo daría
  errores): `bindMachineEvents`, `loadDevices`, `SettingsHost` (cargar y guardar preferencias),
  `AutomationHost`, `RemoteHost`, `LiveHost`, `BundleHost`, `RecoveryHost` y autoguardado, `VersionsHost`,
  `QueueHost`, `MachineDialogHost`, la búsqueda de actualizaciones y la ayuda que lee el manual del
  disco. En T2a la tablet muestra `TabletApp` (una página que empareja y comprueba la conexión); en T2b
  el editor táctil arrancará de **su propio punto de entrada**, partiendo del modo sencillo, con los
  valores por omisión de las preferencias en memoria y nada de lo anterior.
- El idioma de la tablet es el de su navegador (`detectLanguage()`).

## 6. Emparejamiento y sesiones

1. En la PC, Ayuda > «Diseñar desde una tablet…» > Activar. El servidor abre el puerto en la dirección
   privada recomendada (o la elegida) y crea el primer código.
2. La PC muestra el QR de `http://ip:puerto/#pair=<código>`. El código va en el fragmento: el navegador
   nunca lo manda al servidor ni lo deja en registros.
3. La tablet lo escanea, abre la interfaz y canjea el código (`POST /design/pair`). El servidor lo
   gasta en el acto y entrega la sesión en una cookie `tlaku_design` (`HttpOnly`, `SameSite=Strict`).
4. Un código nuevo anula el anterior; el diálogo ofrece «Código nuevo» para emparejar otra tablet.

| Regla | Valor |
|---|---|
| Código | 128 bits al azar, un solo uso, caduca a los 120 s, comparación de tiempo constante |
| Intentos | 5 fallos por dirección en 60 s bloquean esa dirección 120 s (incluso con un código bueno) |
| Sesión | secreto de 256 bits; caduca tras 12 h sin actividad; máximo 4 (sale la más inactiva) |
| Expulsar | desde el diálogo, o al apagar el servidor, o al elegir otra dirección de red |

## 7. Candado de un editor a la vez

- Al abrir el canal, la sesión pide el candado. Libre, o ya suyo (una conexión nueva releva a la
  anterior, que recibe `closed`): entra. De otra sesión: `busy` con quién edita, y el canal se cierra.
- Si la conexión se cae, el candado queda **reservado 30 s** para esa sesión (recargar la página, perder
  la Wi-Fi un momento). Pasado ese tiempo, otra tablet puede tomarlo.
- La PC ve «Conectada y editando: …» o «Libre», y «Desconectar» expulsa la sesión (libera el candado).
- Sigue siendo **un solo documento**: el de la PC. Varios editores simultáneos (CRDT) quedan para el futuro.

## 8. Cómo se conecta el documento (T2b-1, hecho)

Reutiliza el protocolo del puente de M2 (`get_document` / `apply_document`), pero **sobre este
WebSocket y con la sesión de diseño**, no sobre el socket local del puente MCP. Son mensajes del
transporte, no comandos de Tauri: **no están en la lista blanca** (`dispatch` los sigue rechazando como
`forbidden`) y los atiende `design_remote/docsync.rs`. Contrato exacto: [app-api/diseno-tablet.md](app-api/diseno-tablet.md).

- **El servidor no conoce el documento.** Lo tiene la ventana principal. `docsync` reenvía la petición
  con el evento de Tauri `design://request` `{req, method, params}`; `features/tablet/deskSync.ts` la
  contesta con el store (la misma lógica de `mcpLive`: `applyToTab`) y responde con el comando
  `design_remote_reply`. Si la ventana no contesta en 10 s: `internal`. Una ventana muda no congela el canal.
- `get_document {tab_id?}` → `{tab_id, name, revision, document, device}`. Sin `tab_id`, la pestaña activa
  de la PC; esa pestaña queda **ligada** a la conexión (la tablet solo escribe en la que cargó). El
  servidor **quita todas las rutas del disco**: `path` de la pestaña, `source_path` de las imágenes,
  `variable.source` de las imágenes variables y `csv_path`/`sources[].path` del texto variable.
  `device` trae solo `{id, name, bed, origin}` para dibujar la cama.
- `apply_document {tab_id, base_revision, document, label}` → `{revision}`, como **una sola entrada de
  historial** con la etiqueta `history.tablet` (es: «Tablet: {label}», en: «From tablet: {label}»);
  deshacer en la PC quita el lote entero. Errores `conflict` (con `data.current_revision`), `job_running`
  (la pestaña es el origen de un trabajo), `not_found`, `bad_request` (no es la pestaña ligada),
  `invalid`.
- **La tablet no puede introducir rutas.** El servidor rechaza (`invalid`, sin molestar a la ventana)
  cualquier documento entrante con una ruta no vacía. La ventana restituye las rutas que ya existían
  (por id de objeto y por nombre de fuente de datos: `restoreDiskPaths`) y rechaza una **imagen nueva**
  (id que no estaba): la tablet no enlaza archivos, para eso está el calco por bytes. Un documento que
  queda igual no crea entrada ni sube la revisión.
- Evento servidor a cliente `{"event":"document","tab_id","revision"}` cuando la PC cambia la pestaña
  ligada. La ventana avisa con `design_remote_document_changed` (devuelve si hay alguien escuchando) y
  no avisa de lo que la propia tablet cambió. La tablet recarga; si tenía cambios sin enviar, lo dice.
- Cada gesto se pinta en la tablet y se envía **cuando el lápiz o el dedo se levantan** (más una calma
  de 250 ms), con la revisión base. `conflict` o `job_running`: recarga y avisa. Sin conexión el editor
  sigue; al reconectar (espera 1, 2, 4, 8, 10 s; se rinde tras varios intentos y ofrece reintentar)
  vuelve a pedir el documento: si la PC no cambió, manda lo pendiente; si cambió, recarga y avisa.
- **Calco** (`trace_image_bytes`, en la lista blanca): bytes en base64, PNG o JPEG, tope de 12 MiB y
  dimensiones leídas de la cabecera antes de decodificar; se calca en memoria con `tlaku-trace`, sin
  tocar el disco. `features/tablet/traceBytes.ts` es el cliente (`traceBlob`); la interfaz es de la sección 8b.
- **Idioma:** la tablet manda `{"event":"hello","lang":"en"}` tras el `hello` del servidor (sin id, sin
  respuesta); los errores de esa conexión salen en ese idioma (los textos de `tlaku-i18n`). Los
  cálculos que corren en otros hilos (salvo el calco) siguen respondiendo en el idioma de la PC.
- Limitaciones conocidas: las imágenes del disco se ven como marcador en la tablet (no hay forma de
  verlas sin rutas); (el «Importar» del estado vacío ya se quita en T2b-2); una sola pestaña por conexión.

## 8b. Interfaz táctil, calco y manual (T2b-2, hecho)

Código en `features/tablet/` (`TabletEditor.tsx` monta todo; pruebas `TabletUi.test.tsx`,
`CanvasTablet.test.tsx`, `traceImage.test.ts`, `longPress.test.ts`, `floatingBar.test.ts`).

- **Estructura:** cabecera (nombre y estado de sync), lienzo con **barra flotante** y hojas, y abajo
  `TabletFields` (X, Y, ancho, alto en mm) + `TabletToolbar`. Sin `ToolPalette` ni barra numérica de
  escritorio. El lienzo existente se reutiliza; en la tablet (`getApiKind() === 'remote'`)
  `CanvasView` no pinta la barra numérica, la `QuickBar` (producción, «Iniciar la selección») ni el
  botón «Importar» del estado vacío (que ahora propone dibujar o calcar). El menú contextual oculta
  `tools.saveComponent` y `tools.traceImage` (`TABLET_HIDDEN_COMMANDS`).
- **Barra inferior:** Deshacer y Rehacer (siempre visibles), Seleccionar, A mano, Formas (rectángulo,
  elipse, polígono, estrella, línea), Texto, Mover vista y Calcar una foto. Todo son comandos `tool.*`
  del registro.
- **44 px:** `tablet.css` da `min-width/min-height: 44px` a todo botón, chip, ícono, campo, `select`,
  `textarea` y entrada de menú dentro de `.tablet-editor` y del menú contextual (`html.tablet-ui`, que
  `TabletEditorView` marca mientras está montado). Los propios miden 48-52 px. Prueba: lee el CSS y
  comprueba las reglas; en la prueba real se midió cada control visible.
- **Barra flotante** (`SelectionBar`, `floatingBar.ts`): duplicar, girar 90°, centrar en la cama, ajuste
  magnético y borrar (comandos existentes). Se coloca debajo de la caja de la selección, si no arriba, si no
  a un lado, y se esconde mientras se arrastra o con otra herramienta.
- **Campos en mm** (`TabletFields`): `inputmode="decimal"`, aceptan coma o punto, confirman al salir o
  con Intro, Escape descarta; usan `numericEdit` (un paso de historial) y el candado de proporción.
- **Pulsación larga** (`longPress.ts`): 550 ms con un dedo quieto lanza un `contextmenu` sintético sobre
  el área del lienzo, que atiende el menú de siempre. Android ya lo hace solo (se cancela); Safari no.
- **Lápiz y dedo:** lo implementa T1 (`pointerPolicy.ts`); la tablet solo lo usa.
- **Texto** (`TextSheet`): textarea y tamaño; los contornos salen de `useOutlineSync()` (`text_outline`,
  en la lista blanca). No hay variables, códigos ni fuentes SHX (tocan archivos).
- **Calco** (`traceImage.ts`, `TraceSheet.tsx`): `<input type=file accept="image/png,image/jpeg"
  capture="environment">`; los JPEG siempre pasan por un lienzo (la orientación EXIF la aplica el
  navegador, el servidor no) y todo lo que pase de 4000 px o 12 MiB se reduce a JPEG (calidad 0,9→0,4 y
  luego −25 % de lado); controles Umbral y Detalle (1-5 = mancha mínima 20/10/4/2/1 px; 3 es el valor del
  motor); progreso «preparando» y «calcando»; error traducido; resultado centrado en la cama al 80 %
  con capa y objeto en **un solo paso** (`applyDocChange`; `addObjects` crearía la capa aparte) y
  seleccionado. Usa solo `trace_image_bytes`.
- **Lista blanca:** **no se amplió** (sin cambios en Rust).
- **Limitaciones:** sin nodos, deformar, booleanas ni vista previa en la barra (varias salen con la
  pulsación larga); el estado «Cargando…» y los errores de emparejamiento siguen en `TabletApp`; los
  checkbox/radio de los paneles flotantes del lienzo (propiedades de forma) se agrandan a 44 px por CSS
  pero no se rediseñaron; sin probar con lápiz ni tablet reales.

## 8c. Capas, piezas y códigos en la tablet (T2c-A, hecho)

Botón **Más** en `TabletToolbar` (con el de Calcar, al final de la barra) que despliega **Capas**, **Piezas** y
**Código**; cada uno abre una hoja flotante (`LayersSheet`, `PartsSheet`, `CodeSheet`, en `features/tablet/`) que la
barra monta con un portal dentro de `.tablet-editor__main` (así `TabletEditor` no cambia). Pruebas:
`TabletSheets.test.tsx`. **Sin cambios en Rust ni en la lista blanca**: solo `list_generators`,
`generate_part` y `generate_code`, que ya estaban.

- **Capas:** chips con las capas del documento (la de la selección al abrir, si es una sola; si no, la
  activa); «Pasar la selección a esta capa» (`assignObjectsToLayer`, un paso); modo línea/relleno/imagen,
  velocidad (mm/min; mm/s con galvo, como `LayerFields`), potencia 0-100 % (si la capa usa potencia mínima, el
  suelo es ella), pasadas y visibilidad. Todo con `updateLayer` del documento: un paso por campo (los
  cambios seguidos del mismo campo se funden, como en el escritorio) y `sync.ts` lo envía como cualquier gesto.
  Campos: `NumberField` (`inputmode="decimal"`, acota al rango de `FIELD_SPECS`). Sin materiales (tocan disco).
- **Piezas:** reutiliza `usePartsUi`, `ParamForm`, `usePartsPreview` y `commitParts` del diálogo de
  escritorio, sin cambios: una sola entrada `parts.history.insert` (capas nuevas y objetos juntos), el
  grupo queda seleccionado. Capa de corte = la activa (o la primera de líneas); los rótulos van a una capa
  nueva. «Regenerar» no se ofrece en la tablet.
- **Código:** reutiliza `useCodeRun`, `specToSend`, `applyCodeToDoc`, `codeCenter` y `KINDS` de `features/codes`;
  estado local (no el del diálogo). Sin variables, sin columnas CSV y sin texto legible (necesita fuentes
  del disco). Un solo paso `codes.history.insert`.
- **44 px:** todo cuelga de `.tablet-editor` (reglas de `tablet.css`); chips de 48 px, botones del modo de 52.
- **Prueba real (macOS, app de desarrollo con `HOME` falso, tablet en el navegador del panel a 768×1024):**
  desde la tablet se cambió la potencia de la capa «Corte» de 85 a 60 %, se insertó un QR (el motor de la PC lo
  calculó y se vio en la hoja) y una «Caja con dientes» (6 piezas, valores de fábrica); la ventana de la PC
  recibió las tres cosas como **tres entradas `history.tablet`** (potencia 60, objeto `code-1` y seis `box-*`).
  Todos los controles de las tres hojas miden ≥ 44 px. Las acciones («Insertar») quedan fijas abajo de la hoja
  (`position: sticky`) porque la de piezas se desplaza.
- **Limitaciones:** las hojas de capas/piezas/código se montan abajo, igual que la del calco: si se abren
  a la vez se encimarían (el botón «Más» abre una sola de las suyas). No se probó con lápiz ni tablet reales.

## 8d. Vista previa del corte en la tablet (T2c-B, hecho)

Botón **Vista previa** en la **cabecera** de `TabletEditor.tsx` (la barra inferior es del agente A). Abre
`PreviewSheet.tsx`, una pantalla completa que **solo mira**: no tiene botón de iniciar, enmarcar ni enviar
(prueba en `PreviewSheet.test.tsx`).

- **Perfil de la máquina:** la tablet no carga dispositivos. Mensaje nuevo del transporte `get_device`
  (`docsync.rs`, `SYNC_CMDS`; no es comando y `dispatch` lo rechaza): la ventana de la PC contesta con
  `selectActiveDevice` y **el servidor** lo limpia con `scrub_device` (conexión a `serial`, sin macros,
  posiciones, G-code de inicio/fin, G-code del alimentador, `.cor` del galvo ni byte de Ruida). Pruebas: la
  del servidor (`get_device_never_lets_connection_data_out`), la de WebSocket (`get_device_gives_the_profile…`)
  y `every_device_field_has_been_reviewed_for_leaks`, que falla si el perfil gana un campo sin revisarlo.
- **Cálculo:** comando puro `design_cut_preview(doc, device, options)` en `edit/cut_preview.rs`, en la lista
  blanca (nombre sin «job»: la prueba de nombres prohíbe esa palabra). Llama a `engine::compute_job` con
  cabezal `None` y `start_from = absolute`; ignora lo que la tablet pida de origen, transformación y tramos.
  Las **imágenes** se omiten y se cuentan (`omitted_images`); la tablet avisa (las imágenes llegan sin
  `source_path` y, aunque llegaran con uno, no se leen). Límites: 5 000 objetos, peso de 1 000 000 de
  segmentos (por copias virtuales), un cálculo a la vez (`Semaphore` global; el permiso vive en el hilo
  aunque quien lo pidió se rinda) y 30 s. Los errores del motor salen en el idioma de la PC (como los demás
  cálculos en otros hilos).
- **Interfaz:** `previewRun.ts` (`get_device` + `designCutPreview`), `PreviewCanvas.tsx` (reutiliza
  `drawPreviewModel`, `getModel` y `BlockCache` de `features/preview/`; un dedo desplaza, dos dedos hacen
  zoom con `previewGesture.ts`, y hay botones +, −, encuadrar y rueda), `PreviewSheet.tsx` (reutiliza `Stats`,
  `LayerList` y `Notes` de `Results.tsx`: tiempo estimado, orden de capas, notas y avisos; deslizador de
  avance; aviso de imágenes omitidas; aviso y «Actualizar» si el diseño cambió). Estilos en
  `previewSheet.css` (todo control mide ≥ 44 px; se midió en la prueba real). `api.ts`: `designCutPreview`.
- **Prueba real** (app con `HOME`/`XDG_*` falsos, identificador propio por `TAURI_CONFIG` para no chocar con
  otras apps de prueba, la interfaz embebida con `npm run build:tauri` y la tablet en el navegador del panel
  a 768×1024): diseño de ejemplo con corte, relleno y una imagen enlazada, perfil de la PC con IP y macros
  inventadas. La vista previa salió con 8:26, 3 capas y «Imágenes enlazadas que no se incluyeron: 1»; con
  WebSocket crudo, `get_device` no devolvió IP ni macros, `design_cut_preview` con la ruta `/etc/passwd` en
  la imagen la omitió, y `compute_job`, `connect`, `connect_machine`, `start_job`, `frame_job`, `jog`,
  `export_gcode`, `job_link_warning`, `tonal_preview`, `list_devices`, `save_device`, `list_ports`,
  `load_preferences` e `import_file` respondieron `forbidden`. Un pellizco sintético con dos punteros
  cambió el dibujo. La prueba real encontró que el lienzo fijaba el ancho de la hoja (el resumen quedaba
  recortado): ahora el lienzo va fuera del flujo.
- **Limitaciones:** sin imágenes en el recorrido (ni por tonos); los textos con variables salen con su
  plantilla sin resolver (la resolución usa CSV del disco); sin lápiz ni dedos reales; sin reproducción
  animada (solo el deslizador).

## 9. Riesgos y lo que queda para T3

| Riesgo | Mitigación en T2a | Pendiente |
|---|---|---|
| Quien espíe la Wi-Fi ve el código, la cookie y el diseño (sin HTTPS) | Código de un solo uso y de 2 minutos; el diálogo lo avisa; solo red local | **T3:** autoridad de certificados propia por instalación y guía para instalar el perfil |
| Sin HTTPS no hay `getCoalescedEvents`, ni PWA, ni service worker | — | **T3:** HTTPS, manifiesto, service worker, pantalla completa |
| Otro equipo de la red adivina el código | 128 bits, un uso, 120 s, bloqueo por dirección | — |
| Una página web ajena intenta hablar con el servidor desde el navegador de la tablet | `Host` IP, `Origin` propio, `SameSite=Strict`, sin CORS | — |
| Un comando de máquina o de archivos se cuela por el WebSocket | Lista blanca cerrada en el servidor; pruebas sobre todo el registro de comandos | Revisar la lista al agregar cualquier comando nuevo |
| Wi-Fi con aislamiento de clientes (la tablet no ve la computadora) | El diálogo muestra la dirección y el error si no abre | Explicado en el manual (06c, «Problemas comunes») |
| Cálculos pesados que atascan la PC | 4 comandos por conexión y un solo editor | Límite de tiempo por comando |
| Reconexiones y el candado | 30 s de gracia, relevo de la misma sesión, pruebas | Probar con una tablet real |
| Desarrollo (`tauri dev`) sin `dist` compilado | La tablet recibe 404 | Compilar la interfaz antes de probar |
| El navegador de la tablet no tiene el idioma del motor | La tablet manda su idioma en el `hello` y el servidor contesta en él (T2b-1) | Los cálculos en otros hilos aún contestan en el de la PC |

Dispositivos reales (iPad con Pencil, tablet Samsung con S Pen, Surface) y la página de diagnóstico del
plan (sección 2.8) siguen pendientes: ningún simulador da presión ni hover.
