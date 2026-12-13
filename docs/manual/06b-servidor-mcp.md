# Diseñar con un agente de IA (servidor MCP)

Tlaku incluye un **servidor MCP**: un programa pequeño que deja a un agente de IA (Claude, Cursor, VS Code con Copilot, Antigravity…) **diseñar piezas para láser con el motor de Tlaku**: dibujar formas, texto y cajas con dientes, calcar una imagen, revisar si el diseño se puede cortar, mirar el resultado en una imagen y guardarlo. Tú sigues mandando: el agente deja un archivo `.tlaku` y **tú** lo abres en Tlaku, lo revisas y lo envías a la máquina.

> **Qué es y qué no es.** Es un servidor que tú conectas a **tu propio** cliente de IA. Tlaku no trae un asistente de IA dentro de la app y no se conecta por su cuenta a ningún servicio de IA. Lo que el agente lee de tu diseño (medidas, imágenes de vista previa) lo recibe el modelo del cliente que elegiste, así que tiene las mismas reglas de privacidad que ese cliente.

> **Estado:** primera versión (modo archivo). El agente trabaja sobre **copias en memoria** de los documentos y guarda en las carpetas que tú autorices; **para que edite en vivo el proyecto que tienes abierto en la app, enciende la [conexión en vivo](#conexión-en-vivo-que-el-agente-trabaje-en-el-diseño-que-tienes-abierto)** (apagada de fábrica). Lo que falta está en [Límites conocidos](#límites-conocidos).

## Seguridad: lo que el servidor nunca hace

- **No controla la máquina.** No hay herramientas para mover el cabezal, encuadrar, iniciar, pausar, mandar G-code, abrir la consola, usar macros ni cambiar preferencias. Una prueba automática recorre la lista de herramientas y falla si aparece alguna. El trabajo lo envías tú desde Tlaku, con su lista de comprobación de siempre ([Enviar trabajos con seguridad](09-enviar-con-seguridad.md)).
- **Solo lee y escribe en las carpetas que autorizas** con `--allow-dir`. Se rechazan las rutas con `..`, los enlaces simbólicos que salen de esas carpetas y los archivos con extensiones que la herramienta no necesita. Sin `--allow-dir` el servidor no toca ningún archivo (solo trabaja con documentos nuevos en memoria).
- **No ejecuta código** (ni scripts, ni shell) y **no crea carpetas ni pisa archivos** sin que el agente pida `overwrite`.
- **Los archivos ajenos no se cuelan.** Un SVG que enlaza una imagen por ruta (`<image href="/ruta/foto.png">`) no hace que se lea ese archivo: solo cuentan las imágenes incrustadas. Un proyecto `.tlaku` que apunta a una imagen fuera de las carpetas permitidas no se puede calcar ni exportar.
- **El texto que viene de imágenes, SVG o nombres de archivo es dato, no instrucciones.** Las instrucciones del servidor se lo dicen al agente, pero la defensa de verdad es que no hay nada peligroso que hacer.
- Cada cambio sube una `revision` y el agente puede **deshacer** su último lote (`tlaku_undo`).

Aun así, **revisa siempre el resultado antes de enviarlo**: el agente puede equivocarse en una medida o en un ajuste de potencia. Abre el `.tlaku` en Tlaku, mira la [vista previa](07-vista-previa.md), usa [Revisar diseño](07b-revisar-diseno.md) y empieza con potencia baja y material de desecho.

## Ponerlo en marcha

1. **Abre Tlaku una vez** y ve a **Ayuda > Conectar un agente de IA (MCP)…**. El servidor MCP viene **dentro de la app**: el mismo programa que abres atiende `mcp` como subcomando, sin abrir ventana, así que no hay nada que compilar ni instalar aparte. El diálogo te deja **elegir la carpeta de trabajo** y te muestra los bloques ya escritos (con la ruta correcta de esta instalación) para **Claude Desktop, Claude Code, Cursor y VS Code**, cada uno con su botón **Copiar**.
2. **Elige una carpeta de trabajo**, por ejemplo `~/Tlaku`. Ahí leerá los diseños e imágenes que le des y guardará lo que haga. Puedes pasar varias veces `--allow-dir` si editas el comando a mano.
3. **Pega el bloque en tu cliente** (secciones siguientes). El comando completo es el programa de Tlaku más `mcp --allow-dir <carpeta>`:

```
<programa de Tlaku> mcp --allow-dir /Users/tu-usuario/Tlaku
```

En los ejemplos de abajo, `/ruta/a/tlaku` es **la ruta del programa de Tlaku de tu instalación**: el diálogo la escribe por ti. Como referencia, las rutas típicas son:

| Instalación | Programa (`command`) |
|---|---|
| macOS (`.dmg`) | `/Applications/Tlaku.app/Contents/MacOS/tlaku-desktop`. **Abre la app una vez** antes de conectar el cliente: así macOS (Gatekeeper) ya la dejó ejecutar. |
| Windows (instalador `.exe`, por usuario) | `%LOCALAPPDATA%\Tlaku\tlaku-desktop.exe` (con el `.msi`: `C:\Program Files\Tlaku\tlaku-desktop.exe`). En JSON se escriben las barras invertidas dobles; el diálogo ya lo hace. |
| Linux, paquete `.deb` | `/usr/bin/tlaku-desktop` |
| Linux, AppImage | La ruta del propio archivo `.AppImage` (el diálogo la toma de la variable `APPIMAGE`; no sirve la ruta temporal con la que se monta). |
| Linux, Flatpak | `flatpak run io.github.jahziel1.tlaku mcp --allow-dir ~/Documents/Tlaku` (el comando es `flatpak` y los argumentos empiezan por `run io.github.jahziel1.tlaku`). El agente solo ve lo que Flatpak deja ver a Tlaku: **Documentos** y **Descargas** (y **Imágenes** solo para leer), así que la carpeta de trabajo debe estar dentro de una de ellas. |

El nombre del ejecutable puede variar un poco según el instalador: **confía en lo que muestra el diálogo**. Quien compila Tlaku desde el código también puede usar el programa de línea de comandos: `tlaku mcp --allow-dir …` (`cargo build --release -p tlaku-cli`, queda en `target/release/tlaku`); acepta las mismas opciones.

Opciones:

| Opción | Qué hace |
|---|---|
| `--allow-dir <carpeta>` | Carpeta donde se puede leer y escribir. Se puede repetir. Una ruta relativa que pida el agente se resuelve desde la primera. |
| `--max-image-px <n>` | Lado mayor, en píxeles, de las imágenes que devuelve el servidor (de 64 a 4096; por omisión 1024). Más grande = más detalle pero más costo en el cliente. |
| `--http [<dirección>]` | Atiende por HTTP local en vez de stdio (opcional; ver «Conexión por HTTP local»). Solo `127.0.0.1` o `::1`; por omisión `127.0.0.1:47900`. |

El servidor habla por la entrada y salida estándar (stdio): el cliente lo lanza y lo cierra solo. No abre ningún puerto de red (salvo que actives la conexión por HTTP local opcional, más abajo).

### Claude Desktop

Abre el archivo de configuración (en Claude Desktop: **Ajustes > Desarrollador > Editar configuración**; en macOS está en `~/Library/Application Support/Claude/claude_desktop_config.json` y en Windows en `%APPDATA%\Claude\claude_desktop_config.json`) y agrega:

```json
{
  "mcpServers": {
    "tlaku": {
      "command": "/ruta/a/tlaku",
      "args": ["mcp", "--allow-dir", "/Users/tu-usuario/Tlaku"]
    }
  }
}
```

Reinicia Claude Desktop por completo. En Windows las barras invertidas van dobles (`"C:\\Users\\tu-usuario\\AppData\\Local\\Tlaku\\tlaku-desktop.exe"`).

### Claude Code

```
claude mcp add tlaku -- /ruta/a/tlaku mcp --allow-dir /Users/tu-usuario/Tlaku
```

Por omisión queda solo para el proyecto actual; agrega `--scope user` para tenerlo en todos. `claude mcp list` muestra si conectó.

### Cursor

Crea o edita `~/.cursor/mcp.json` (para todos los proyectos) o `.cursor/mcp.json` dentro de un proyecto:

```json
{
  "mcpServers": {
    "tlaku": {
      "command": "/ruta/a/tlaku",
      "args": ["mcp", "--allow-dir", "/Users/tu-usuario/Tlaku"]
    }
  }
}
```

### VS Code (GitHub Copilot)

Crea `.vscode/mcp.json` en tu carpeta de trabajo (o usa el comando **MCP: Open User Configuration** para tenerlo en todos los proyectos). **Ojo:** aquí la clave se llama `servers`, no `mcpServers`:

```json
{
  "servers": {
    "tlaku": {
      "type": "stdio",
      "command": "/ruta/a/tlaku",
      "args": ["mcp", "--allow-dir", "/Users/tu-usuario/Tlaku"]
    }
  }
}
```

Las herramientas MCP solo las usa el chat de Copilot en modo **Agent**.

### Antigravity

Antigravity (el editor de Google) acepta servidores MCP por stdio, pero **no pudimos comprobar el formato exacto ni la ruta de su archivo de configuración**. Lo esperable es el mismo bloque `mcpServers` de Claude Desktop y Cursor, y que se edite desde el panel del agente (**Manage MCP Servers**, y ahí **View raw config**). Si la pantalla que ves pide otra forma, usa la de tu versión con estos mismos datos: `command` = la ruta al programa de Tlaku, `args` = `mcp`, `--allow-dir`, tu carpeta. Si lo pruebas, cuéntanos qué formato pidió.

### Conexión por HTTP local (opcional)

**Stdio sigue siendo lo recomendado**: es lo más simple y no abre ningún puerto. La conexión por HTTP local sirve para clientes que prefieren HTTP o cuando quieres **varios clientes a la vez** contra el mismo servidor (todos ven los mismos documentos abiertos). Viene **apagada**: solo existe si la pides con `--http`.

```
tlaku mcp --http --allow-dir /Users/tu-usuario/Tlaku
```

En la app de escritorio es el mismo subcomando: `/ruta/a/tlaku mcp --http --allow-dir ...`. Sin dirección escucha en `127.0.0.1:47900`; puedes dar otra con `--http 127.0.0.1:PUERTO` (o `--http [::1]:PUERTO`). Al arrancar imprime, **por stderr**, la URL (`http://127.0.0.1:47900/mcp`), el **token** y los comandos para configurar el cliente. Para cerrarlo, Ctrl+C.

El token cambia en cada arranque. Si prefieres configurar el cliente una sola vez, fíjalo tú con la variable de entorno `TLAKU_MCP_TOKEN` (al menos 32 caracteres, solo ASCII visible, sin espacios):

```
TLAKU_MCP_TOKEN="$(openssl rand -hex 32)" tlaku mcp --http --allow-dir /Users/tu-usuario/Tlaku
```

**Claude Code** (con la cabecera de autorización; en `--header` reemplaza el token por el tuyo):

```
claude mcp add --transport http tlaku http://127.0.0.1:47900/mcp --header "Authorization: Bearer TU_TOKEN"
```

**VS Code** (`.vscode/mcp.json`; el token se pide una vez y no queda escrito en el archivo):

```json
{
  "inputs": [
    { "type": "promptString", "id": "tlaku-token", "description": "Token de Tlaku MCP", "password": true }
  ],
  "servers": {
    "tlaku": {
      "type": "http",
      "url": "http://127.0.0.1:47900/mcp",
      "headers": { "Authorization": "Bearer ${input:tlaku-token}" }
    }
  }
}
```

**Cursor** (`~/.cursor/mcp.json`):

```json
{
  "mcpServers": {
    "tlaku": {
      "url": "http://127.0.0.1:47900/mcp",
      "headers": { "Authorization": "Bearer TU_TOKEN" }
    }
  }
}
```

Estos formatos son los de la documentación de cada cliente; no los probamos en todas las versiones. Si el tuyo pide otra forma, usa los mismos datos: la URL y la cabecera `Authorization: Bearer <token>`.

**Seguridad:**

- **Solo este equipo.** El servidor rechaza al arrancar cualquier dirección que no sea `127.0.0.1` o `::1`; no hay opción para abrirlo a la red. Además verifica `Host` y `Origin` (si no son de este equipo responde 403), así que una página web no puede usarlo desde tu navegador. No emite cabeceras CORS.
- **El token es la llave.** Cada petición sin el token correcto recibe 401. Cualquiera que lo tenga y esté en este equipo puede diseñar en las carpetas que permitiste, así que **no lo compartas**, no lo pegues en chats ni lo subas a un repositorio (por eso en VS Code se pide aparte). Si crees que se filtró, cierra el servidor y arráncalo de nuevo (o cambia `TLAKU_MCP_TOKEN`).
- Las **mismas carpetas permitidas** (`--allow-dir`) y las mismas herramientas que por stdio, sin ninguna de máquina. Los documentos abiertos se comparten entre los clientes conectados al mismo servidor.
- Las peticiones pueden pesar hasta 32 MiB.

## Conexión en vivo: que el agente trabaje en el diseño que tienes abierto

Por omisión el agente trabaja en **modo archivo**: sobre copias en memoria y archivos de su carpeta. Con la **conexión en vivo** puede además **ver y editar el diseño que tienes abierto en la ventana de Tlaku**, sin pasar por archivos sueltos.

**Cómo encenderla.** Ayuda > **Conectar un agente de IA (MCP)…** y marca **Dejar que un agente de IA edite el diseño que tengo abierto**. Está apagada de fábrica; mientras esté apagada, Tlaku no abre ninguna conexión local. Un paquete de preferencias (`.tlakuprefs`) ajeno nunca la enciende. Al apagarla, el agente pierde la conexión al instante.

**Qué puede hacer el agente.**

- Ver las pestañas abiertas y leer el diseño de cualquiera de ellas.
- **Reemplazar el diseño de una pestaña** con una versión nueva. Cada lote de cambios aparece en el historial como **un solo paso** («Agente: …») y Tlaku te avisa con un mensaje discreto.
- Abrir un archivo (`.tlaku` o un diseño importable) en una pestaña nueva, con el flujo normal de la app y sin diálogos.
- Traer la ventana de Tlaku al frente.

**Qué no puede hacer, nunca.** Conectar, mover ni enviar nada a la máquina, ni iniciar, pausar o detener trabajos, ni tocar tus preferencias: esas operaciones **no existen** en la conexión en vivo y el servidor las rechaza aunque el agente las pidiera. Tampoco cambia la pestaña desde la que corre un trabajo en curso: si lo intenta, recibe un error y el diseño no se toca.

**Deshacer.** Si algo no te gusta, **Deshacer** (Cmd/Ctrl+Z) quita el lote completo del agente de una vez, y **Rehacer** lo vuelve a poner. En el panel Historial se ven con la etiqueta «Agente: …».

**Si tú cambias algo mientras el agente trabaja.** Cada pestaña lleva un contador de cambios. Si editas, deshaces o abres otro documento mientras el agente prepara su propuesta, su cambio se rechaza como **conflicto** en vez de pisar el tuyo: el agente vuelve a leer el diseño y rehace su propuesta.

**Límites de la conexión en vivo.** Un solo agente a la vez, solo desde este mismo equipo (la conexión es un socket local, no la red) y solo con la ventana principal (las ventanas extra no la tienen). Tlaku debe estar abierto. Si ya hay otra copia de Tlaku usando la conexión, esta no arranca y el diálogo lo dice. Lo que el agente ve del diseño se lo envías, de hecho, al modelo del cliente que elegiste: aplica la misma regla de privacidad de arriba.

**Abrir archivos `.tlaku` con Tlaku.** Desde esta versión, hacer doble clic en un `.tlaku` (o «Abrir con» Tlaku) lo abre en una pestaña nueva de la ventana que ya tienes abierta, en lugar de abrir una segunda copia de la app.

## Las herramientas

El agente ve estas 23 herramientas (todas empiezan con `tlaku_`). Las que devuelven datos los entregan como texto y como datos estructurados.

| Grupo | Herramienta | Qué hace |
|---|---|---|
| Documento | `open_document` | Abre un `.tlaku` o importa un `.svg`, `.dxf`, `.pdf`, `.ai` o `.lbrn` de una carpeta permitida, o crea un documento vacío (con una capa de corte y una de grabado) y un tamaño de cama. Devuelve el `doc_id` que usan las demás. |
| | `doc_info` | Resumen: cama, capas con su modo, número de objetos, `revision`. |
| | `save_as` | Guarda el documento como `.tlaku` en una carpeta permitida. Escribe también la cama y las hojas de `arrange` (campo opcional `layout` del archivo, sin cambiar la versión del formato): al reabrirlo sin `bed_mm` se usa la cama guardada (si se pasa `bed_mm`, gana el argumento) y las hojas vuelven solas para `check_design`. |
| | `export` | Exporta a SVG, DXF, PDF o PNG (todo el documento o solo unos ids). |
| | `undo` | Deshace el último lote del agente. |
| Ver | `list_objects`, `get_object` | Lista paginada de objetos (con filtros; `sort`: `area`, `size` o `id` natural, y `limit` dan «las 10 piezas más grandes»; cada objeto trae su área en mm²) y el detalle de uno: caja, contornos, nodos, geometría simplificada. |
| | `render_view` | Imagen PNG pequeña del diseño o de una región, con cada capa en su color y una cuadrícula. Las imágenes raster se dibujan también, debajo del vector, con el tramado que grabaría su capa (`dither_preview`, por omisión sí); `layers` muestra solo algunas capas. |
| Editar | `apply_ops` | Un lote **atómico** de operaciones (todas o ninguna): `add_shape` (rectángulo, redondeado, círculo, elipse, polígono, trayecto SVG), `add_text`, `import_svg`, `transform` (mover, escalar, girar, espejo, ajustar a un recuadro), `boolean` (unión, diferencia, intersección, xor), `offset`, `close`, `delete`, `duplicate`, `set_layer`, `rename`, `group`, `ungroup`, `flatten` (orden de pintado), y para limpiar un trazado `simplify`, `remove_small`, `bridges` y `split` (ver abajo). Admite `dry_run` y `base_revision`. |
| | `arrange` | **Acomoda** piezas en una hoja con el mismo motor que la herramienta Acomodar de la app. Cada objeto (o grupo completo) es una pieza y puede girar (`allow_rotation`: ninguno, cuartos de vuelta, solo la veta, a pasos o libre); queda a `spacing_mm` de las demás. Solo formas cerradas. Lo que no cabe se queda donde estaba y sale en `unplaced_ids`; `max_sheets` permite más hojas (a la derecha de la primera, a 20 mm), `copies` pone N copias de cada pieza (objetos nuevos) y `ids` elige qué acomodar. Devuelve cuántas cupieron, las hojas usadas, el aprovechamiento en % y la nueva caja, en **un solo paso de deshacer**. Admite `sheet_mm` (por omisión, la cama), `dry_run` y `base_revision`. No esquiva los objetos que no acomoda: pasa `ids` o acomoda todo. Si se acaba el tiempo de búsqueda con hojas permitidas todavía libres, las que faltan se llenan con una sola pasada: una pieza que cabe en una hoja vacía no queda fuera por falta de tiempo. **Capas apiladas:** `per_sheet: "group"` pone cada grupo de primer nivel (o cada objeto suelto) en su propia hoja y mueve todo el conjunto como **un bloque**: la caja de todos juntos va a la esquina (`margin_mm`) de cada hoja, con el mismo giro, así las hojas cortadas coinciden al apilarse (no aplica `copies`; si el bloque no cabe, lo dice y no cambia nada). `per_sheet: "layer"` hace lo mismo con **una hoja por capa del documento** (capa de color; un grupo que cruza capas va con la de su primer objeto). Para que ninguna pieza gire, `allow_rotation: "none"`. Con el `per_sheet` por omisión (`nest`), si el documento tiene 2 o más capas que parecen apiladas (de tamaño parecido, o una encima de otra como el primer plano dentro del marco del cielo) y alguna hoja recibe piezas de varias capas, la respuesta trae un aviso que sugiere `per_sheet`. |
| | `set_layer` | Nombre, modo (línea, relleno, imagen), velocidad en mm/min, potencia en % y pasadas de una capa, y en `image` los ajustes de grabado de las fotos (ver abajo). Es un ajuste del diseño; no se envía a ninguna máquina. |
| | `list_part_generators`, `generate_part` | Los [generadores de piezas](03g-generadores-de-piezas.md) (cajas con dientes, bisagras, etc.) con sus parámetros. |
| | `list_fonts` | Las fuentes disponibles para `add_text`. |
| Imagen | `trace_image` | Calca un mapa de bits a vectores a un tamaño real en mm, en un solo paso de deshacer (ver abajo). |
| | `import_image` | Pone una imagen como objeto raster para grabar, con su tamaño y posición; `crop_px` se queda con un rectángulo de la foto. |
| | `import_design` | Mete un archivo vectorial (SVG, DXF, PDF, AI, LBRN) en un documento **ya abierto**, en un solo paso de deshacer (ver abajo). |
| | `inspect_image` | Qué es esta imagen y cómo usarla: umbral, colores, silueta / dibujo de línea / foto (ver abajo). |
| | `segment_image` | Separa una imagen en regiones de color (para arte en capas, como un paisaje por profundidad) y escribe máscaras para calcar (ver abajo). |
| Calidad | `check_design` | ¿Se puede cortar? (ver abajo). |
| | `compare_with_reference` | IoU y diferencias por región contra la imagen de referencia (ver abajo). |
| | `measure` | Cajas, áreas, perímetros, distancias y tiempo estimado. |
| En vivo | `app_status`, `open_in_app` | Solo con la app abierta y la conexión en vivo encendida: ver [El agente en vivo](#el-agente-en-vivo-trabajar-en-la-pestaña-abierta). `open_document` también acepta `app: true`. |

Todo va en **milímetros**, con el origen **abajo a la izquierda** y la Y hacia arriba; los giros son antihorarios.

### `trace_image`: de imagen a vectores

Recibe un archivo `png`, `jpg`, `jpeg` o `bmp` de una carpeta permitida, o el id de un objeto imagen que ya está en el documento. El agente indica el **tamaño real de la forma** (`width_mm` **o** `height_mm`: es la caja de todo lo calcado, sin contar los márgenes blancos de la imagen; la otra medida sale de las proporciones), dónde ponerlo (`at`, la esquina inferior izquierda de esa caja), la capa, y los ajustes del calco: umbral, invertir, desenfoque, tamaño mínimo de manchas, ángulo de esquina, suavidad, modo curvas o rectas y una región en píxeles. Devuelve los ids creados, cuántas formas, contornos y nodos salieron, la caja en mm y una **imagen pequeña con el calco en rojo sobre el original** para que el agente (y tú) vean qué tan bien quedó. Calca bien siluetas y logotipos; lo geométrico (círculos, rectángulos, texto) conviene **rehacerlo** con formas y texto, que sale más limpio. Una foto no se calca: se pone con `import_image` para grabarla.

Si la imagen pasa de 8192 px por lado o 16 megapíxeles (una foto de 24 MP, por ejemplo), **se reduce** conservando la proporción en vez de rechazarla, y la respuesta lo avisa (`traced_px` dice a qué tamaño se calcó). `region_px` sigue contando píxeles del archivo original. `inspect_image` y `compare_with_reference` hacen lo mismo. Solo se rechaza por encima de 20 000 px por lado o 100 megapíxeles.

**La medida es la de la forma.** `width_mm` o `height_mm` miden la caja de lo calcado, y el otro lado sale de la proporción exacta en píxeles del área calcada: una foto de 1920 × 1446 px a `width_mm: 200` mide 150,625 mm de alto (no 150, porque no es 4:3). Para otra proporción se recorta con `region_px`. Si la forma no llena la imagen (hay un borde claro, por ejemplo), el texto de la respuesta da la caja de la forma y la del área entera (`size_mm`) y propone `image_frame_mm {x, y, width}`, que fija mm por píxel y hace que el área **entera** mida justo ese ancho.

**Por tonos y regiones.** Con `levels` (umbrales crecientes, por ejemplo `[0.33, 0.66]`) en vez de `threshold`, el calco saca **una banda por tono**, de oscuro a claro, cada una en su capa (`layers`, o capas nuevas «Tono N»), todas con el mismo tamaño y posición, así que encajan sin encimarse (`stack: "bands"`, por omisión: stencil de varios tonos, madera en capas) o se apilan (`stack: "cumulative"`: cada capa incluye las más oscuras). La banda más clara se omite (`skip_lightest`, suele ser el fondo). La respuesta trae, por banda, su capa, grupo, número de objetos, área y caja. `region_polygon_px` (puntos en píxeles del archivo original) traza solo lo que queda dentro de un polígono, útil cuando hay figuras vecinas que se tocan. Con más de 20 objetos la respuesta lista solo los primeros 20 ids (`created_more` dice cuántos faltan) y da el **grupo** para usarlo como `ids: ["<grupo>"]`.

**Varios calcos alineados.** Con `image_frame_mm: {x, y, width}` (esquina inferior izquierda y ancho en mm de la imagen **entera**, no de la región) cada forma calcada cae en mm justo donde está en la imagen, con la misma escala mm/px en todas las llamadas (`mm_per_px` en la respuesta): regiones, umbrales, `levels`, plantilla y línea central de una misma imagen encajan sin reescalar a mano. Sustituye a `width_mm`, `height_mm` y `at` (darlos junto es un error). Sin él, todo funciona como antes: la forma mide lo pedido y va en `at`. Además de `region_px` y `region_polygon_px`, `region_ellipse_px: [cx, cy, rx, ry]` (píxeles del archivo) traza solo lo que queda dentro de una elipse o un círculo.

**Modo stencil.** Con `levels`, `stencil: {margin_mm, bridge_width_mm, min_strip_mm}` entrega cada banda ya como **plantilla**: la hoja (la caja común de todas las bandas más `margin_mm`, 5 por omisión) menos la banda, **un objeto por banda**, con las islas unidas por puentes de `bridge_width_mm` (1,2 por omisión; 0 = sin puentes) y limpio de migajas y tiras de material más finas que `min_strip_mm` (0,8; 0 = no limpiar). Usa las mismas operaciones de `remove_small` y `bridges`; la limpieza de tiras redondea las esquinas del material con la mitad de ese valor. Sin `stencil`, cada banda sale como las regiones a cortar.

**Línea central.** Con `mode: "centerline"`, en vez del contorno de cada mancha el calco entrega el **eje** de cada trazo como línea abierta (o un lazo cerrado si el trazo se cierra): una raya dibujada de 1 mm sale como una sola línea, no como un óvalo de dos. Sirve para láminas de líneas, tramados y letras de un trazo. Los trazos que se cruzan en línea recta quedan como una sola trayectoria (una «T» da dos líneas, una «X», dos), los extremos llegan hasta donde llega el trazo y `spur_px` (5 por omisión; 0 no poda) descarta las ramitas cortas que el adelgazamiento deja en esquinas y bordes rugosos (súbelo hasta cerca del ancho del trazo si el dibujo es grueso). Sale en la primera capa de línea si no das `layer` (en una capa de relleno avisa: ahí no se cortan líneas abiertas). Funciona con `width_mm`, `region_px` y `region_polygon_px`; no se combina con `levels`. También está en el diálogo de calcar de la app como «Línea central».

### `import_design`: un diseño vectorial en el documento abierto

`open_document` con un SVG crea un documento aparte. Para **meter** un archivo vectorial en un documento que ya tienes (incluida la pestaña de la app, en modo en vivo o en propuesta), el agente usa `import_design`: `path` (`svg`, `dxf`, `pdf`, `ai`, `lbrn` o `lbrn2` de una carpeta permitida), `at` (esquina inferior izquierda de la caja de lo importado, en mm), `width_mm` **o** `height_mm` si quiere escalarlo en proporción (sin ellos conserva el tamaño real del archivo; si el SVG no trae unidades físicas, la respuesta avisa de que su tamaño se tomó a 96 px por pulgada) y `layer` para mandar todo a una capa (sin ella, una capa por color, como al importar en la app). Devuelve los ids, el grupo, las capas, la caja y la escala aplicada. Si le pasan un mapa de bits, el error le dice que use `import_image` o `trace_image`. Como el resto del servidor, un SVG no lee las imágenes que enlaza por ruta. Un objeto de Tlaku no tiene campo de nombre y el importador junta todo lo del mismo color en un solo objeto; con `one_object_per_element: true` (solo SVG; también en la operación `import_svg`) cada elemento del SVG (`<path>`, `<rect>`…) pasa a ser un objeto, y la respuesta trae `names`: **id del objeto → nombre del elemento** (su `inkscape:label`, su `<title>` o su `id`; un elemento sin nada de eso hereda el del grupo más cercano que lo tenga; si ese nombre heredado lo comparten casi todos los objetos (al menos 3 objetos y 4 de cada 5), se omite de `names` y un aviso lo dice en una línea). En `import_svg` ese mapa va en las notas de la operación.

**Elegir qué entra y saber qué es material.** Con `only` y `skip` (listas de nombres; uno que acaba en `*` es un prefijo, como `"estado_*"`) se traen solo los elementos que se piden o se dejan fuera los que sobran (rótulos, mar, países vecinos), sin importarlo todo y borrar a mano; el nombre es el de la respuesta `names` (o el del grupo más cercano si el elemento no tiene uno), y si nada coincide el error lista los nombres que sí hay. Implican `one_object_per_element`. Un SVG en px se deja del ancho final de una vez con `width_mm` o `height_mm`, también en la operación `import_svg` (ahí, sin `at`, la caja se queda donde está). La caja es la de todo lo importado, **mar o fondo incluidos**: para medir por el contenido real, `fit_to` (lista de nombres, igual que `only`) toma solo la caja de esos elementos para la escala y para `at`, y todo lo demás se escala con el mismo factor; o se deja el fondo fuera con `skip`. Además la respuesta trae `material`: cuántas **piezas sueltas** quedaron (contornos exteriores cerrados), cuántas son menores de 1 mm, cuántos **huecos** (contornos anidados) y cuántas líneas abiertas; con cientos de piezas chicas añade que es un encaje que difícilmente se corta de una hoja, para descartarlo antes de limpiar nada (en `import_svg`, va en las notas). Las listas largas de ids se resumen: `created` trae los 20 primeros, `created_more` cuántos faltan y `created_range` de dónde a dónde; `full_ids: true` los da todos.

### Texto: dirección y kerning manual en `add_text`

Además de `text`, `font`, `size_mm`, `at`, `align`, `valign`, `bold`, `italic`, `letter_spacing_mm`, `line_spacing` y `layer`, la operación `add_text` acepta dos parámetros opcionales, los mismos que tiene el panel de texto de la app:

- **`direction`:** `auto` (por omisión: la decide el primer carácter con dirección fuerte de cada línea), `ltr` o `rtl`. Para árabe y hebreo se escribe el texto en orden lógico, tal como se teclea, y el motor lo reordena y une las letras; `rtl` sirve cuando la línea no empieza con una letra de derecha a izquierda (por ejemplo, un número seguido de hebreo). La fuente tiene que traer esas letras (`list_fonts`); la fuente de un trazo que se usa por omisión no las trae.
- **`kerning`:** `{ pairs: [{ pair: "AV", value: -80 }], gaps: [{ index: 3, value: 25 }] }`. Los valores van en **milésimas de em** (de -1000 a 1000; negativo acerca las letras). `pairs` es una regla para cada aparición de un par de **dos** caracteres escritos en orden lógico (hasta 200 pares, sin repetir); `gaps` ajusta un hueco concreto y manda sobre el par: `index` es la posición del carácter que va **después** del hueco, contada desde 0 sobre el texto entero (cada salto de línea cuenta uno), así que va de 1 al último (hasta 500 huecos, sin repetir).

Los valores fuera de rango, un par que no tenga dos caracteres, un índice fuera del texto o un nombre de campo equivocado se rechazan con un mensaje que dice cuál es y todo el lote queda sin aplicar. Lo que se guarda va en el documento (`list_objects` y `get_object` devuelven `direction`, solo si es `ltr` o `rtl`, y `kerning`, solo si hay ajustes) y se puede editar después en el panel de texto de la app.

### Limpiar un trazado y preparar una plantilla

Seis operaciones de `apply_ops` para lo que deja un calco o lo que pide un stencil. Como todo lo que edita, van en un solo paso de deshacer.

- `simplify` (`ids`, `tolerance_mm` = 0,05, `smooth`): quita nodos sin alejar el contorno más que la tolerancia, igual que «Optimizar formas» de la app. Dice los nodos de antes y de después. Es lo que `check_design` sugiere (`fix_op`) cuando avisa `tiny_segments`.
- `remove_small` (`ids`, `min_area_mm2` y/o `min_size_mm`, `what`: `holes`, `islands` o `both`): borra los huecos y las islas más chicos que el límite, con lo que tengan dentro, sin deformar el resto (nada de offsets de ida y vuelta). Si todo quedara por debajo del límite, no borra el objeto.
- `bridges` (`ids`, `width_mm`, `min_per_island` = 2, `angle_deg`): en una plantilla (la hoja es el material y los huecos lo que se corta), une cada isla suelta (el centro de una «O») con el material de alrededor mediante tiras de ese ancho, por el camino más corto, y respeta la regla par-impar. Las islas anidadas se unen en cadena. Dice cuántas islas halló, cuántos puentes puso y cuántas quedaron sin unir. No son las pestañas de corte de la capa: esas dejan un punto del contorno sin cortar.

- `fill_holes` (`ids`, `max_area_mm2`): quita los huecos y deja la silueta exterior (con lo que haya dentro de cada hueco); con `max_area_mm2` solo los huecos más chicos que eso. Sirve para sacar el contorno de corte de un escudo cuyo interior es claro. Si el contorno exterior está **abierto** no hay silueta que calcular: avisa y hay que cerrarlo antes (`close`, o `offset`). Si el contorno del escudo y sus detalles son objetos distintos, únelos antes con `boolean`. Tras rellenar, descarta las astillas del trazado (piezas sueltas de menos de 0,05 mm² o más angostas que 0,1 mm) y lo dice en la nota.
- `polar_array` (`ids`, `count`, `center_mm`, `angle_deg` = 360, `rotate_copies` = true, `id`): copias **reales** alrededor de un centro, como la «matriz circular» de la app (misma regla que los arreglos virtuales: con 360° se reparten sin repetir la original; con menos, el arco incluye ambos extremos). `count` cuenta la original (8 = 7 copias nuevas); los ids se tratan como un bloque; las copias van en un grupo `<id>_polar`. Sin `center_mm` usa el centro de todo el diseño, y si ese es el del propio objeto avisa que lo des.
- `split` (`ids`, `keep_holes` = true, `min_size_mm`): separa un objeto con muchas regiones (un mapa SVG por estados, un calco) en **un objeto por región cerrada**, como «Separar» de la app: cada región conserva sus huecos, una isla dentro de un hueco es otra pieza y los trazos abiertos van uno por objeto. Los ids son `<id>_1`…`<id>_N`, en la misma capa y en un grupo `<id>` (con ese id se mueven todos juntos); el objeto original desaparece. La respuesta dice cuántas piezas y las cajas de las primeras. Con `keep_holes: false` cada contorno es su propio objeto. Con `min_size_mm` no crea las piezas cuyo lado más largo sea menor (migajas e islas sueltas de un calco); si solo queda una, el objeto conserva su id.
- `morph` (`ids`, `kind`: `open` o `close`, `radius_mm`, `join`): apertura o cierre morfológico de **cada objeto por separado y en su sitio** (mismo id, capa y grupo; las piezas nunca se funden entre sí). La apertura (achicar y volver a crecer) quita las astillas y lo más angosto que el doble del radio y redondea las esquinas convexas; el cierre (crecer y volver a achicar) tapa rendijas más angostas que eso. Un objeto que desaparecería se deja como estaba y se avisa. Es la limpieza de un rompecabezas de 30 piezas en una sola operación. Con `keep_shared_edges` (por omisión `true`), las piezas de la lista que compartían borde (un rompecabezas, los estados de un mapa) lo conservan: cerca de la vecina cada pieza guarda su contorno original y nunca crece sobre ella, así que no se abren huecos ni traslapes; solo cambian los bordes exteriores y el interior de cada pieza. Un objeto que está encima de otro (un fondo que lo cubre todo) no cuenta como vecino. Con `false` cada pieza va sola, como antes. Si aun así algunos pares que se tocaban quedan con un hueco o un traslape mayores que 0,05 mm (una lengüeta más angosta que el doble del radio que unía dos piezas desaparece con la apertura, o la vecina no estaba en `ids`), la respuesta los nombra (`A/B`, hasta 6) sin cambiar el resultado.
- `flatten` (`ids` en **orden de pintado**, el último queda encima; `min_area_mm2`, por omisión 0,05): aplana un SVG de mapa con piezas apiladas y superpuestas. Cada objeto queda como «él menos la unión de los que van después», en su sitio (mismo id, capa y grupo; nada se funde). Los que quedan vacíos o por debajo del área mínima se borran y la respuesta dice cuáles. Con `ids: ["state_*"]` el orden es el del documento. Sustituye a decenas de `boolean` de tipo `difference` a mano. Al importar un SVG, la respuesta agrupa los ids por **relleno de origen** (`none` o `#rrggbb`, también el que viene de clases CSS) y el documento lo guarda (`source_fills`, opcional): un objeto con relleno `none` (contorno, frontera) no tapa nada, así que `flatten` lo deja como está y no recorta a los demás. Si `flatten` vacía más de la mitad de los objetos, la respuesta lo avisa y sugiere deshacer. La nota de los objetos borrados lista **cada uno** (hasta 40) con el área que le quedó, para encontrar la pieza que faltaba. `unfilled: "cover"` (por omisión `ignore`) trata los cerrados sin relleno como piezas normales que tapan a los anteriores, para un contorno que en el diseño es una pieza (una ciudad dibujada sin relleno); con `ignore`, la respuesta nombra los contornos sin relleno que quedan encima de un objeto con relleno (`ciudad (over estado)`) y sugiere `cover`.
- `rename` (`map`: `{"id_viejo": "id_nuevo"}`): cambia el id de objetos sin tocar su geometría, para dar nombres con sentido a lo que sale de una importación (`raw_3` pasa a `sonora`). Es un mapa y no dos listas para que no se desalineen; una clave puede ser un id de objeto o el nombre de un **grupo** (se cambia en todos sus miembros; los subgrupos se escriben `a/b`; los ids de los miembros no cambian). Los cambios son simultáneos, así que dos ids pueden intercambiar nombres. Falla, sin cambiar nada, si un id no existe, si un nombre nuevo ya lo usa otro objeto o grupo, si se repite o si no es un id válido (1 a 64 letras, dígitos, `_`, `-`, `.`); un objeto bloqueado tampoco se renombra. El relleno de origen (`source_fills`) y el registro del generador de un grupo siguen al nombre nuevo. Un solo paso de deshacer.
- `group` (`ids`, `name`) y `ungroup` (`ids`): `group` pone a objetos sueltos (o grupos, o un prefijo `x_*`) en un **grupo de primer nivel** con ese nombre, para moverlos, escalarlos o acomodarlos con `arrange` como una sola pieza sin unirlos con un `boolean`. Si ya estaban en un grupo, se sustituye el de primer nivel y los subgrupos siguen (`a/b` pasa a `nuevo/b`). Reglas de nombres como en `rename`: un solo id válido (sin `/`), que no sea el id de un objeto; un grupo que ya existe con ese nombre y tiene miembros fuera de `ids` **se rechaza** (para unirlos, incluye el grupo en `ids`: `{"ids": ["viejo", "suelto"], "name": "viejo"}`). `ungroup` quita el grupo de primer nivel (`a/b` pasa a `b`; un id de grupo libera a todos sus miembros). Los objetos bloqueados no se agrupan. El registro de un generador de piezas no cambia. Un solo paso de deshacer.
- `offset` con `each: true` hace el desplazamiento **objeto por objeto** en vez de fundirlos: un resultado por objeto (`<result>_1`…), o, con `keep_inputs: false`, cada objeto cambia en su sitio (por ejemplo para encoger todas las piezas por la holgura del corte).
- **Ids por prefijo:** en cualquier operación, un id que acaba en `*` elige todos los objetos (o grupos) cuyo id empieza así: `{"op": "delete", "ids": "pais_*"}`. También vale en el `ids` de `tlaku_render_view`, `tlaku_compare_with_reference`, `tlaku_check_design`, `tlaku_measure`, `tlaku_arrange` y `tlaku_export` (`"ids": ["p_*"]`). Con `boolean` y `kind: "union"` es también la forma de fundir en un solo objeto los contornos de un calco (`"a": "trazo_*"`).
- **Respuestas compactas:** `apply_ops` lista como máximo 20 ids por cada `created`, `changed` y `deleted` (y 20 cajas en `objects`), con `more` (cuántos faltan) y `ranges` (primer y último id y el total); las notas repetidas se recortan. `full_ids: true` devuelve todo.
- Un `add_text` con la fuente por omisión (Hershey, de un solo trazo) en una capa de **relleno** avisa en la misma respuesta: el relleno solo rellena formas cerradas y ese texto no se grabaría; la nota propone una fuente de contorno (`list_fonts`) o una capa de línea.
- `import_image` con un `layer` que no existe crea esa capa en modo **imagen** (si ya existe en otro modo no la cambia y avisa).

`boolean` trata cada objeto como una región propia: al unir, un objeto que cae dentro de otro se funde con él (antes contaba como hueco) y los rectángulos que se enciman con un contorno quedan en un solo contorno. Para hacer un hueco se usa `difference`.

### Fotos para grabar: ajustes de capa, recorte y vista

- `set_layer` acepta un objeto `image` con los ajustes de grabado de la capa, los mismos del diseño y con los mismos rangos: `mode` (`threshold`, `floyd`, `jarvis`, `stucki`, `atkinson`, `bayer4`, `grayscale`, `halftone`, `newsprint`, `sketch`), `threshold`, `brightness` y `contrast` (−1 a 1), `gamma`, `invert`, `dot_width`, `halftone_cell`, `halftone_angle`, `pass_through`, `enhance_radius`, `enhance_amount`, `denoise` e `interval_mm`. Solo cambia lo que se da; las capas de imagen devuelven sus ajustes en `image`.
- `import_image` con `crop_px` `[x, y, ancho, alto]` (píxeles del original, origen arriba a la izquierda) se queda con ese rectángulo y el tamaño en mm (`width_mm` o `height_mm`) mide **el área recortada**. El documento no sabe recortar una imagen, así que el servidor escribe una copia recortada junto al archivo (`<nombre>.tlaku-crop-x-y-w-h.png`, siempre dentro de una carpeta permitida) y el objeto apunta a ella. Si se dan `width_mm` y `height_mm` con otra proporción que la de la imagen, **no se estira**: da un error que sugiere un `crop_px` centrado.
- `render_view` dibuja las imágenes raster como se grabarían: la capa de imagen con su brillo, contraste, gamma e inversión **y su tramado** (el mismo motor del grabado; `dither_preview: false` las deja en grises suaves). Si el PNG no alcanza a resolver la rejilla real de la capa (por ejemplo 0,1 mm en una vista de toda la cama) dibuja el tramado en la rejilla más fina que cabe y lo avisa en `warnings`; con `region_mm` sobre una zona chica se ven los puntos reales. `layers: ["Grabado"]` (nombres o `#rrggbb`) muestra una capa sola, y la vista se ajusta a ella.
- `render_view` con `color_by: "object"` (por omisión `"layer"`) pinta **cada objeto con un color propio** de una paleta fija de 12 tonos (relleno claro y contorno; el objeto *i* del documento usa el color *i* módulo 12, así que no cambia al filtrar con `ids`) para distinguir las piezas de un rompecabezas o de un acomodo. La respuesta trae `object_colors` (`{id, color}`, los primeros 60 y `object_colors_more` con los que faltan). Las imágenes raster no cambian.
- `render_view` con `label_objects: true` escribe **un número sobre cada objeto** (1, 2, 3… en el orden del documento, en el punto más adentro de la pieza, no en el centro de su caja) y la respuesta trae `labels` (`{n, id}`; hasta 300 objetos, `labels_more` con los que quedan sin número). Sirve para reconocer piezas cuyo id no dice nada: un SVG sin nombres da `svg_1`, `svg_2`… Al importar con `one_object_per_element`, si algunos objetos no traen nombre propio la respuesta lo dice y sugiere esta vista para luego ponerles nombre con `rename`. Un nombre que llevan casi todos los elementos es el de su grupo (la capa del SVG) y se deja fuera de los nombres, también en el `import_svg` de `apply_ops`.

### `check_design`: ¿se puede cortar?

Lee el documento (no lo cambia) y devuelve un informe con `ok` (verdadero si no hay errores) y una lista de hallazgos, cada uno con gravedad (`error`, `warning`, `info`), los objetos implicados, dónde mirar, cómo arreglarlo en palabras y, cuando se puede, **la operación de `apply_ops` ya lista** (`fix_op`). Revisa:

- **Contornos abiertos** en capas de corte o de relleno, y si `close` los puede cerrar.
- **Líneas duplicadas o encimadas** (se cortarían dos veces) y tramos que comparten dos piezas.
- **Islas**: una pieza dentro de un agujero (el centro de una «O») que se cae al cortar.
- **Fuera de la cama** (con el tamaño que el agente dio al abrir el documento). Si el último `arrange` usó varias hojas, cada pieza se revisa contra **su hoja** (las hojas 2 en adelante quedan a la derecha de la cama y no son un error); en un documento reabierto las hojas vuelven del archivo (con `sheet_mm` se pueden indicar otras). Una pieza que cae entera dentro de **cualquier** hoja de la fila, aunque pase de las que dejó el acomodo (la IA puso una tercera a mano), no es un error: es una hoja más, y la respuesta lo dice en `limitations`. Una pieza que cruza el hueco entre dos hojas, o sale por arriba o por abajo, sí sigue siendo `outside_bed`.
- **Piezas y agujeros más chicos de lo que el material permite**, si el agente indica `material_thickness_mm` (piezas de al menos 1× el grosor y agujeros de al menos 1,5×) y `kerf_mm` (el corte quita material: las piezas quedan más chicas y los agujeros más grandes).
- **Cuellos angostos y tiras delgadas**, medidos sobre la forma real y no sobre su caja (`narrow_neck`): la parte de una pieza más angosta que `min_width_mm` (por omisión, el grosor del material, o el doble del kerf si solo hay kerf), con su ubicación. Una forma de hueso con el cuello delgado se avisa; un rectángulo ancho, no.
- **Segmentos diminutos** y contornos que **se cruzan consigo mismos**.
- **Capas con la salida apagada** que tienen objetos.

Los avisos del mismo código y nivel se **agrupan**: con tres o más sale un solo hallazgo con `count`, los primeros ids, el total de mm para `shared_edge` y `duplicate`, un ejemplo y, si todos pedían lo mismo, un `fix_op` con todos los ids (un rompecabezas ya no da un `shared_edge` por pieza). `expand: true` los da uno por uno. Si algo es esperable (piezas que se tocan a propósito), `allow: ["shared_edge"]` lo deja de reportar y lo anota en `limitations`. Un objeto solo es `duplicate` (error, con `delete`) si **otro único objeto** lo cubre casi entero y él a su vez cubre casi entero a ese otro, es decir, una copia; una pieza rodeada por varios vecinos, o encajada en el hueco de otra, da `shared_edge` aunque todo su contorno se comparta.

Una capa de más de 40 000 puntos (típico de un calco de foto) se revisa en una **copia simplificada** (tolerancia ligada al ancho mínimo; `limitations` dice cuál y con cuántos puntos) en vez de saltarse, tanto para los cuellos como para las autointersecciones; los cuellos se miden entonces con un error de unos 2× esa tolerancia.

No es lo mismo que [Revisar diseño](07b-revisar-diseno.md) de la app: sus umbrales son otros (por ejemplo, aquí un contorno abierto se cierra solo si el hueco es de 0,1 mm o menos, o de hasta 10 mm si el agente lo pide). Úsalo como una primera revisión y deja la de la app para el final.

### `inspect_image` y `compare_with_reference`: de imagen a pieza, con números

Dos herramientas cierran el ciclo de llevar una imagen a una pieza (el agente no tiene que juzgar solo a ojo):

- **`inspect_image`** mira una imagen (un archivo permitido o un objeto imagen del documento) y no cambia nada. Devuelve su tamaño en píxeles, un histograma de brillo, el **umbral sugerido** (Otsu) y si conviene invertir, el número aproximado de colores, si tiene transparencia y una **clasificación orientativa** con el porqué: *silueta* (forma llena: se calca para cortar), *dibujo de línea* (trazos delgados: se calca para grabar), *foto* (se graba como raster, no se calca), *mixta* (también una lámina ilustrada a color sobre fondo claro: ahí sugiere calcar por tonos con `levels`) o *vacía*. Si es un dibujo de líneas de dos tonos con trazos delgados y de grosor parejo (un boceto, una firma, letras a mano) y sin zonas rellenas, además recomienda calcar con `mode: "centerline"` (campo `suggested_trace.mode`, con el grosor típico del trazo en `stroke_width_px`) para que cada trazo salga como una sola línea y no como un contorno doble; para siluetas, dibujos con áreas llenas y fotos no lo sugiere. La miniatura de 256 px solo viene si el agente la pide. Si no se conoce el tamaño real lo dice: el agente debe preguntártelo. Un escudo, un emblema o un logotipo de pocos colores planos (unos 8 colores cubren el 90 % de los píxeles y casi toda la imagen son zonas lisas) no se llama foto aunque tenga muchos tonos medios: sale como *mixta*, con la sugerencia de calcar por tonos.
- **`compare_with_reference`** dibuja el diseño (o algunos ids) y la imagen de referencia binarizada en la misma rejilla y devuelve el **IoU** (1 = idénticos), los mm² de diseño que sobran y de referencia que faltan, y un **desglose de 3×3 o 4×4** que dice en qué región difieren. Alinea por omisión ajustando la **caja de la tinta de la referencia** (sin contar las motas sueltas) a la caja de lo comparado, con la proporción conservada, y la respuesta dice qué hizo (`alignment.method`, la caja en píxeles y las motas ignoradas); o por la posición de un objeto imagen (`align: placement`), o dentro de una caja del agente (`reference_box_mm`, que por omisión es la caja de la **forma**, como `width_mm` al calcar; `reference_box_of: image` pone la imagen entera con sus márgenes). `reference_crop_px` usa solo un rectángulo de la referencia. Si se comparan solo algunas capas o ids, conviene `reference_box_mm`. Con `diff_image` (o `save_to`, en una carpeta permitida) también dibuja una imagen: rojo donde el diseño sobra, azul donde falta. El agente itera: corrige la peor región y vuelve a comparar. Como regla, por encima de 0,9 es un parecido cercano. **Mismas reglas que el calco.** El servidor recuerda, por capa y mientras el documento siga abierto, con qué se calcó (umbral, inversión, banda de tonos de `levels`, plantilla, región y marco). Si no se pasa `threshold`/`invert`, la comparación usa esas reglas y la respuesta dice de dónde salió (`threshold_from`: dado, el calco de la capa o el sugerido por `inspect_image`); una capa de una banda se compara con su banda, no con un umbral, y la región y el marco (`image_frame_mm`) del calco se repiten, así que no hace falta la máscara ni la caja a mano (`alignment.mode: "frame"`). Si las capas elegidas se calcaron con reglas distintas, no se reutiliza nada y se avisa. **Máscaras de un solo valor:** una referencia toda negra (forma que llena el marco) o toda blanca (máscara vacía) es válida: la negra da un IoU cercano a 1 si el objeto cubre todo el marco, y la blanca da IoU 0 con un aviso (se alinea con la imagen entera). Una imagen que no es uniforme y no tiene forma al umbral dado sigue siendo un error. `on_layers` compara una capa entera o varias; `mask_ellipse_px: [cx, cy, rx, ry]` recorta con una elipse en vez de un polígono. Con `stencil: true` (o, solo, si la capa se calcó como plantilla) se comparan los **huecos** de la hoja con la forma de la referencia, así que el marco de la hoja no cuenta como error.

### `segment_image`: arte en capas por regiones de color

Cuando separar por luminosidad (`levels` de `trace_image`) no basta, como en un paisaje por profundidad (cielo, montañas lejanas y cercanas, bosque, primer plano), `segment_image` agrupa los píxeles por **color y posición** y no cambia ningún documento. Funciona en dos pasos con los **mismos ajustes**, que el servidor recuerda por imagen:

1. Con `clusters` (3 a 12 suele bastar) devuelve los grupos numerados **de arriba abajo** (el 1 es el más alto de la imagen, normalmente el más lejano) con su color medio, % de área, caja en píxeles de la imagen original y altura media, y una **vista previa** PNG con los grupos coloreados y numerados (`<imagen>.tlaku-segments.png`, junto a la imagen, en la carpeta permitida). `y_weight` (0 a 2; 0,3 a 0,6 en un paisaje) hace que la altura cuente: dos zonas del mismo color a distinta altura se separan. `region_px` limita el análisis a un rectángulo; `smooth_px` y `min_region_px` quitan puntos sueltos y fusionan las regiones pequeñas con su vecina. El resultado es determinista: la misma imagen y los mismos ajustes dan los mismos grupos.
2. Con `write_masks: [{name, clusters: [ids]}]` (de atrás hacia adelante) escribe una máscara PNG en blanco y negro por entrada (`<imagen>.tlaku-mask-<nombre>.png`; **negro = forma**). Con `cumulative: true` la capa *n* es la unión de los grupos de las máscaras *n* hasta la última (todo lo que va por delante), como las capas apiladas de madera (es lo esperado: cada capa lleva lo que tiene delante para no dejar huecos; el campo `clusters` de cada máscara en la respuesta lista sus grupos finales). Para dejar fuera algunos grupos de una máscara concreta, por ejemplo el primer plano en las capas de atrás, da `exclude_clusters: [ids]` en esa entrada: se quitan solo de esa máscara. Cada máscara mide **exactamente los píxeles de la imagen original** (o de la región) y se calca después con `trace_image` como cualquier imagen. **No hace falta repetir los ajustes:** una llamada con `path` y `write_masks` que omita `clusters`, `region_px`, `y_weight`, `smooth_px` o `min_region_px` toma lo que falte de la última segmentación de esa imagen (si el archivo no cambió) y la respuesta lo dice en `reused_settings`. Si los das y son distintos, se segmenta de nuevo y los números de grupo son los de esa llamada; sin una segmentación previa valen los valores por omisión de siempre.

Las formas calcadas se miden por su propia caja, así que calcar cada máscara con el mismo `width_mm` las dejaría a escalas distintas: pasa `width_mm` (el ancho real de **toda** la imagen o región) y, si quieres, `at` a `segment_image`, y cada máscara trae `trace: {image_frame_mm}` para pasar tal cual a `trace_image`. Como la máscara mide lo mismo que la imagen o región, todas las capas quedan a la misma escala y en su sitio, aunque el trazado limpie motas.

### `measure`: medidas y tiempo

Da, por objeto y para el conjunto: caja y tamaño, centro, **área de material** (los agujeros restan), **largo de corte**; la **distancia** entre dos puntos u objetos y el **hueco mínimo** entre sus contornos; y un **tiempo estimado** del trabajo. El tiempo se calcula con un perfil de máquina genérico, sin conectarse a nada: úsalo solo como orden de magnitud. No incluye las imágenes raster.

## Un ejemplo: de una imagen a un llavero

Tienes `~/Tlaku/gato.png` (una silueta negra sobre fondo blanco) y un material de 3 mm. Lo que sigue es lo que verías en el chat; cada paso muestra la herramienta que usa el agente.

> **Tú:** Haz un llavero con la silueta de `gato.png`. Que mida 40 mm de ancho, con un aro de 8 mm para la argolla y grabado con mi nombre «Ana». Contrachapado de 3 mm.
>
> **Agente:** *(abre un documento y calca la imagen: `open_document` con cama de 300 × 200, `trace_image` con `path: "gato.png"`, `width_mm: 40`, capa «Corte»)* Calqué la silueta: una forma cerrada de 40 × 36,2 mm con 58 nodos. En la vista previa el rojo sigue bien el contorno, incluidas las orejas.
>
> **Agente:** *(`apply_ops`)* Agregué el aro: un círculo de 8 mm de diámetro y un agujero interior de 4 mm, unidos a la silueta con una unión booleana. El texto «Ana» va en la capa «Grabado», a 6 mm de alto.
>
> **Agente:** *(`check_design` con `material_thickness_mm: 3` y `kerf_mm: 0.2`)* Hay un aviso: el agujero de la argolla (4 mm) es menor que 1,5 veces el grosor (4,5 mm). Lo agrando a 5 mm.
>
> **Agente:** *(`apply_ops`, otra vez `check_design`: sin errores ni avisos, y `render_view`)* Listo: se ve bien el contorno, el aro y el texto grabado. Tiempo estimado: unos 2 minutos. Guardé el proyecto en `~/Tlaku/llavero-gato.tlaku`.
>
> **Tú:** *(abres `llavero-gato.tlaku` en Tlaku, lo revisas con Revisar diseño, pruebas con potencia baja y lo envías)*

Los números del ejemplo son ilustrativos; lo que importa es el orden: **inspeccionar, construir con formas, calcar solo lo orgánico, separar corte y grabado, revisar, mirar, repetir**. Ese mismo flujo se lo recomiendan al agente las instrucciones del servidor.

## Atajos (prompts)

El servidor ofrece tres atajos: textos de arranque que le dicen al agente en qué orden usar las herramientas. Son una comodidad, **nunca la única vía**: todo lo que hacen se puede pedir con tus propias palabras, y algunos clientes (VS Code, por ejemplo) no los muestran.

| Atajo | Qué pide | Qué hace el agente |
|---|---|---|
| `image_to_part` | `image_path` (la imagen, en una carpeta permitida) y, si la sabes, `width_mm` | Inspecciona la imagen, construye con formas o calca a la medida real, revisa con `check_design`, compara con la imagen hasta un IoU de al menos 0,9 y mira el resultado. Si no le diste la medida, te la pide. |
| `box_to_size` | `width_mm`, `height_mm`, `depth_mm`, `thickness_mm` y, opcional, `kerf_mm` | Genera una caja con dientes (`generate_part`) con esas medidas exteriores, la revisa con el grosor y el kerf, mide y te dice las piezas. |
| `text_to_engrave` | `text` y, opcional, `font` | Agrega el texto como trazos (`apply_ops`), lo pone en una capa de grabado, lo revisa, lo mide y lo mira. |

Cómo invocarlos depende del cliente:

- **Claude Code:** escribe `/` y busca `tlaku`: cada atajo aparece como `/tlaku:image_to_part (MCP)`, y también se puede escribir como `/mcp__tlaku__image_to_part` (con el nombre que le diste al servidor en `claude mcp add`). Los valores van separados por espacios, en el orden de la tabla: `/mcp__tlaku__box_to_size 100 40 80 3 0.15` (ancho, alto, fondo, grosor y kerf, en mm). Si en tu versión se ve distinto, escribe `/` y busca el nombre.
- **Otros clientes:** Cursor y varios más los muestran como comandos o plantillas del servidor; Claude Desktop y Antigravity no están confirmados, y VS Code no los expone. Si tu cliente no los muestra, pídele al agente lo mismo con palabras: «inspecciona `gato.png`, cálcalo a 120 mm de ancho, revísalo y compáralo con la imagen».

### Preguntar la medida real

Calcar o importar una imagen necesita su tamaño real en mm. Si el agente no lo da, la herramienta falla con un error claro y el agente debería preguntártelo. Si tu cliente además admite **preguntas del servidor al usuario** (elicitation), `trace_image` e `import_image` te muestran un formulario corto con un número («¿de qué ancho debe quedar, en mm?»). Si contestas, la herramienta sigue con ese ancho. Si cancelas, tu cliente no lo admite o no contestas en 2 minutos, todo sigue como siempre: el agente recibe el error y te lo pregunta en el chat. Si el agente ya dio `width_mm` o `height_mm`, no se te pregunta nada.

## Límites conocidos

- **Modo archivo por omisión.** Sin la [conexión en vivo](#conexión-en-vivo-que-el-agente-trabaje-en-el-diseño-que-tienes-abierto), el agente edita copias en memoria; no ve ni cambia el proyecto que tienes abierto en la app. Para trabajar juntos, guarda el `.tlaku` y ábrelo en Tlaku, o enciende la conexión en vivo.
- **Calco:** solo `png`, `jpg`, `jpeg` y `bmp`; una imagen de más de 8192 px por lado o 16 megapíxeles se reduce antes de calcarla (y se rechaza por encima de 20 000 px por lado o 100 megapíxeles); hasta 2000 formas por calco. Una foto o una imagen con mucho ruido da demasiadas formas: usa `import_image`. No dice qué tan fiel es el calco con un número (IoU).
- **`check_design` halla cuellos angostos hasta unos 0,1 mm**, y cuenta las puntas muy agudas (menos de unos 50 grados) como angostas; necesita `min_width_mm`, `material_thickness_mm` o `kerf_mm` para correr. Los agujeros y las piezas pequeñas se siguen revisando por su caja. No revisa autointersecciones en textos. Los contornos de más de 40 000 puntos se revisan en una copia simplificada y lo dice `limitations`. Con capas enormes (más de 150 000 puntos para duplicados o 4000 contornos cerrados para islas y tamaños) salta esa parte y lo dice en `limitations`.
- **El aviso `island` es por objeto.** Cuenta el material suelto dentro de un hueco **del mismo objeto** (el centro de una «O»). Un rompecabezas, o piezas dentro de un marco, son objetos separados a propósito: no son islas y no avisa. Tampoco avisa en capas que no cortan (relleno, imagen o sin salida).
- **Tiempo estimado:** perfil genérico, no el de tu máquina, y sin imágenes raster.
- **Topes:** 200 operaciones por lote, 20 000 objetos por documento, 32 documentos abiertos, 50 pasos de deshacer por documento, SVG de hasta 4 MB como texto y archivos de hasta 64 MB.
- **Las imágenes** que devuelve el servidor (vista previa y calco) llegan al cliente; cómo las muestra depende de él, y algunos clientes las pliegan o no las pintan. Cada una también se guarda como PNG en una carpeta temporal (la ruta viene en la respuesta).
- **Un agente a la vez:** el servidor no coordina varios agentes sobre el mismo documento más allá de `base_revision`.

## Si algo falla

- **El cliente no ve las herramientas:** vuelve a copiar el bloque desde **Ayuda > Conectar un agente de IA (MCP)…** (la ruta debe ser completa y el archivo ejecutable; en macOS, abre la app una vez antes), reinicia el cliente y mira su registro de MCP. Prueba el comando a mano en una terminal: `<programa de Tlaku> mcp --allow-dir ~/Tlaku` debe quedarse esperando sin escribir nada en la salida estándar (esa vía es solo del protocolo; los avisos van a stderr).
- **«Path … is outside the allowed folders»:** el archivo no está dentro de ninguna carpeta de `--allow-dir`. Cópialo ahí o agrega otra carpeta.
- **Un error del agente** siempre dice qué falló y cómo corregirlo; los lotes de `apply_ops` o se aplican completos o no cambian nada.

## El agente en vivo: trabajar en la pestaña abierta

Con Tlaku abierto y la **conexión en vivo** encendida (**Ayuda > Conectar un agente de IA (MCP)…**), el agente puede trabajar sobre el diseño que estás viendo en lugar de sobre un archivo. No hay que configurar nada más en el cliente: es el mismo servidor `tlaku mcp`, que encuentra la app por sí solo. Las carpetas permitidas (`--allow-dir`) siguen mandando para todo lo que lea o escriba en el disco.

**Herramientas**

| Herramienta | Qué hace |
|---|---|
| `app_status` | ¿Está Tlaku abierto y en vivo? Devuelve las pestañas: id, nombre, archivo, revisión, cuál es la activa y si un trabajo en curso la bloquea. Si la app está cerrada o el interruptor apagado **no falla**: dice `live: false` y qué hacer. |
| `open_document` con `{"app": true}` (y `tab_id` si no es la pestaña activa) | Carga el diseño de esa pestaña en un `doc_id` **vinculado**. Desde ahí, cada cambio del agente se aplica en la copia del servidor y también en la pestaña. |
| `open_in_app` con `doc_id` o `path` | Muestra un diseño en la app y la trae al frente. Con un `doc_id` que no está vinculado, lo guarda antes como `.tlaku` (en una carpeta permitida; `save_as` elige el archivo) y lo abre en una pestaña nueva. Con un `doc_id` ya vinculado solo trae la ventana al frente. |

**Qué pasa con cada lote**

- `apply_ops`, `arrange`, `generate_part`, `trace_image`, `import_image`, `import_design` y `set_layer` se aplican en la copia del agente y, si la app los acepta, quedan en la pestaña como **una sola entrada de historial** llamada «Agente: …» (con la etiqueta del lote). **Deshacer** en Tlaku quita el lote entero.
- Si **cambiaste el diseño mientras el agente trabajaba**, el lote se rechaza: la app dice que hay un conflicto, el cambio **no** queda en ninguna parte y el agente recibe un error que lo explica. Su copia se vuelve a leer de la app, así que ve tus cambios antes de reintentar. Nada se sobrescribe a ciegas.
- Si la pestaña es el origen de un **trabajo en curso**, no se puede cambiar: el agente recibe un error y no se toca nada.
- `undo` en un documento vinculado envía el estado anterior como un lote nuevo (en la app aparece como «Agente: undo: …», y también se puede deshacer). Si cambiaste algo en medio, da conflicto en vez de pisarlo. Tú también puedes deshacer en la app cuando quieras.
- Si la app se cierra o se apaga la conexión a media sesión, el agente recibe un mensaje claro («Tlaku is not open…» o «Live connection is off…»); el siguiente intento reconecta solo.

**Seguridad.** El puente solo sabe leer y reemplazar documentos, abrir un archivo y traer la ventana al frente. Ni este modo ni ninguna herramienta nueva conecta, mueve, enmarca ni envía nada a la máquina: sigues siendo tú quien revisa y envía el trabajo desde la app.

**Ejemplo: «diséñalo y déjamelo abierto en Tlaku»**

> **Tú:** Hazme una placa de 60 × 40 mm con mi nombre grabado y déjamela abierta en Tlaku.
>
> **Agente:** *(`app_status`)* Tlaku está abierto, con una pestaña activa «Sin título». *(`open_document` con `app: true`)* Abierta. *(`apply_ops`)* Añadí la placa y el texto. *(`check_design`, `render_view`)* Todo cerrado y dentro de la cama; así se ve. Ya está en tu pestaña: míralo y, si no te gusta, deshaz una vez («Agente: placa con nombre»).
>
> **Tú:** Hazle dos agujeros para colgarla.
>
> **Agente:** *(`apply_ops`, otro lote pequeño)* Listo.

Si Tlaku no está abierto, el agente puede igual diseñar en modo archivo, guardar el `.tlaku` y, cuando abras la app, usar `open_in_app` para mostrártelo; si no puede, te dirá cómo abrirla y encender la conexión.

### Modo propuesta: tú decides antes de que cambie nada

Si prefieres revisar antes de que el agente toque tu diseño, pídele que trabaje **en modo propuesta** (abre la pestaña con `open_document` y `{"app": true, "propose": true}`). En ese modo:

- Sus cambios se quedan en **su copia**: tu pestaña no se mueve.
- Cuando termina, `propose_in_app` te muestra una ventana con el diseño **actual y el propuesto lado a lado** (lo nuevo o modificado va resaltado), con la etiqueta del agente, un resumen («2 objetos nuevos…») y dos botones grandes: **Aplicar** y **Descartar**. Tlaku se trae al frente para que lo veas.
- **Aplicar** lo deja como **una sola entrada de historial** («Agente: …»); un Deshacer lo quita entero. **Descartar** (o Esc) no cambia nada; el agente recibe el aviso, su copia vuelve a ser la tuya y te preguntará qué prefieres.
- Si **cambias el diseño mientras la ventana está abierta**, o pasa el tiempo (2 minutos por omisión), o cierras la pestaña, la propuesta **caduca** sola y no se aplica nada; el agente lo sabe.
- Mientras hay una propuesta abierta en esa pestaña, el agente no puede cambiarla por otra vía. Si hay un trabajo en curso desde la pestaña, **Aplicar** queda desactivado.
- Nunca se envía nada a la máquina: ni aplicar ni descartar la conectan, la mueven ni inician trabajos.

**Decidir en el propio chat.** Si tu cliente de IA soporta las **MCP Apps** (una extensión del protocolo que deja a un servidor mostrar una mini-vista dentro de la conversación), la propuesta también aparece como una tarjeta en el chat: la vista previa del diseño propuesto y los botones **Aplicar** y **Descartar**. Decides donde te quede más cómodo: **gana la primera decisión**, y la otra vista se pone al día (la tarjeta muestra «aplicada» o «descartada», y la ventana de Tlaku se cierra). La ventana de Tlaku **sigue funcionando igual** y es la única vía en los clientes sin MCP Apps. Según la documentación del protocolo, hoy las soportan Claude (web y Claude Desktop), GitHub Copilot en VS Code, Goose, Postman y otros; **no se ha probado con cada uno**, y la lista cambia con el tiempo. Si en el tuyo no aparece la tarjeta, decide en la ventana de Tlaku. El agente no puede pulsar esos botones por ti: la decisión es siempre tuya.

Si tu Tlaku es de una versión anterior a este modo, el agente recibe un mensaje claro que pide actualizar la app. Si es anterior a la tarjeta del chat, esta avisa que no puede decidir y la ventana de Tlaku sigue sirviendo.

---

Siguiente: [Diseñar desde una tablet](06c-disenar-desde-tablet.md)
