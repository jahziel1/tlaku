# Contrato app-motor: puente del MCP en vivo

Parte de [el contrato app-motor](README.md). Es el canal por el que un cliente externo (el servidor
MCP `tlaku mcp`, para agentes de IA) **ve y edita el diseño abierto** en la ventana de Tlaku. Código:
`apps/desktop/src-tauri/src/mcp_bridge/` (lado Rust) y `apps/desktop/src/features/mcpLive/` (lado
interfaz). Manual de usuario: `docs/manual/06b-servidor-mcp.md`.

## Qué es y qué no es

- **Apagado de fábrica.** Lo enciende el usuario en Ayuda > «Conectar un agente de IA (MCP)…»
  (preferencia `mcpLive`, que un `.tlakuprefs` ajeno nunca enciende: está en `NEVER_IMPORTED`). Sin
  ella **no hay socket ni archivo de descubrimiento**.
- **Ningún método toca la máquina.** La lista de métodos es cerrada: `hello`, `status`,
  `get_document`, `apply_document`, `propose_document`, `decide_proposal`, `open_path` y `focus`. Cualquier otro nombre (`connect`, `jog`,
  `start_job`…) se rechaza **en el servidor** con `bad_request` y no llega a la interfaz (pruebas en
  `mcp_bridge/tests.rs`).
- Una sola ventana: el puente habla con la ventana `main`. Las ventanas extra («Nueva ventana») no
  lo tienen.

## Descubrimiento

Con el puente activo la app escribe `mcp-bridge.json` en su carpeta de datos
(`io.github.jahziel1.tlaku`: macOS `~/Library/Application Support/<id>`, Linux
`$XDG_DATA_HOME/<id>` o `~/.local/share/<id>`, Windows `%APPDATA%\<id>`), con permisos 0600 y
escritura atómica. Lo reescribe en cada arranque del puente y lo borra al apagarlo o al cerrar la
app (solo si el archivo sigue siendo suyo: mismo `pid` y `token`).

```json
{ "version": 1, "pid": 1234, "token": "<64 hex, aleatorio en cada arranque>",
  "socket": { "kind": "unix", "path": "/…/mcp-bridge/mcp.sock" } }
```

En Windows: `"socket": { "kind": "pipe", "name": "\\\\.\\pipe\\tlaku-mcp-<aleatorio>" }`. La variable
`TLAKU_BRIDGE_FILE` cambia la ruta del archivo (la leen la app y el cliente; sirve para pruebas y
desarrollo).

El socket Unix vive en una subcarpeta privada (`mcp-bridge/`, 0700) de la carpeta de datos, o, si esa
ruta es demasiado larga para un socket Unix (más de 96 caracteres), en una carpeta propia dentro del
directorio temporal. Si otra instancia de Tlaku ya lo tiene abierto, el puente no arranca
(`mcp_bridge_configure` devuelve `error`) y no le roba el socket; un socket viejo sin dueño se
reemplaza.

## Transporte

Socket local (crate `interprocess`), **líneas JSON** (una por mensaje, máximo 32 MiB). Cada petición
`{"id": <entero sin signo>, "method": "...", "params": {...}}` recibe una respuesta
`{"id": n, "result": {...}}` o `{"id": n, "error": {"code", "message", "data?"}}`.

- El primer mensaje debe ser `hello` con el token. Si no es `hello`, o el token no coincide, o no llega
  en 10 s, la app **cierra la conexión sin responder nada** (en Windows el plazo de 10 s no se
  aplica: las tuberías no admiten tiempos de espera de lectura).
- **Un cliente a la vez.** Un segundo cliente con el token correcto recibe `busy` y se cierra; sin el
  token correcto ni siquiera se entera de si hay alguien. **Excepción: conexión de decisión.** Un `hello`
  con `"purpose": "decision"` (y el token correcto) abre una conexión que **no ocupa el lugar del cliente**
  y solo admite `decide_proposal` (cualquier otro método, `bad_request`). Existe porque la conexión
  principal está ocupada esperando su `propose_document` mientras la vista del chat decide.
- Un mensaje de más de 32 MiB recibe `bad_request` y se cierra la conexión.
- Una línea que no es una petición, ya autenticado: `bad_request` con `"id": null`, sin cerrar.
- Los textos de `message` van en inglés (los lee un agente, no una persona).

## Métodos

| Método | Parámetros | Resultado |
|---|---|---|
| `hello` | `{ token, client, version }` | `{ app_version, protocol: 1 }` |
| `status` | `{}` | `{ live_enabled, tabs: [{ tab_id, name, path \| null, revision, active, job_running }] }` |
| `get_document` | `{ tab_id? }` (sin `tab_id` = la pestaña activa) | `{ tab_id, name, path \| null, revision, document }` |
| `apply_document` | `{ tab_id, base_revision, document, label }` | `{ revision }` |
| `propose_document` | `{ tab_id, base_revision, document, label, timeout_s? }` | `{ decision: "applied" \| "discarded" \| "expired", revision? }` (`revision` solo con `applied`) |
| `decide_proposal` | `{ tab_id, decision: "apply" \| "discard" }` | `{ decision: "applied", revision } \| { decision: "discarded" }` |
| `open_path` | `{ path }` | `{ tab_id }` |
| `focus` | `{}` | `{}` |

- `document` es el JSON del proyecto en la forma en que lo guarda un `.tlaku` (`tlaku_doc::Document`),
  pero **con las rutas de las fuentes de datos absolutas, como en memoria** (un `.tlaku` en disco las
  guarda relativas al archivo). Las dos direcciones usan esa misma forma. Al llegar, `apply_document`
  pasa por `Document::from_json` (la misma lectura que al abrir un archivo: versión, migración,
  validación); si no carga, `invalid`.
- `revision`: cada pestaña tiene un contador que **sube con cada cambio del documento** (edición,
  deshacer, rehacer, saltar en el historial, abrir otro documento) y no con los cambios silenciosos
  de datos derivados (el contorno de un texto). Nunca baja ni se repite. `apply_document` con una
  `base_revision` distinta de la actual es un `conflict`.
- `apply_document` reemplaza el documento de esa pestaña (aunque no sea la activa) como **una sola
  entrada de historial** con la etiqueta `history.agent` («Agente: {label}» / «Agent: {label}»;
  `label` se limpia de espacios repetidos y se corta a 120 caracteres): un Deshacer quita el lote
  entero. La interfaz avisa con un aviso discreto («El agente cambió …»). Si el documento nuevo es
  igual al actual no hay entrada ni sube la revisión.
- `propose_document` (**modo propuesta**, extensión compatible de la versión 1: sigue siendo `protocol: 1`; una app anterior responde `bad_request` «unknown method» y el cliente debe decir que la app no lo soporta). Mismos parámetros y validación que `apply_document` (más `timeout_s`) y las mismas comprobaciones de arranque (`not_found`, `job_running`, `invalid`, `conflict` si `base_revision` no es la actual). **No cambia el documento**: la interfaz muestra el diseño propuesto junto al actual con **Aplicar** y **Descartar**, y la respuesta llega cuando el usuario decide:
  - `applied`: se aplicó como **una sola entrada de historial** `history.agent`, igual que `apply_document`; `revision` es la nueva.
  - `discarded`: el usuario descartó (botón, Esc); no se tocó nada.
  - `expired`: no se tocó nada porque pasaron `timeout_s` segundos sin decisión, **el documento de la pestaña cambió mientras se decidía** (edición, deshacer, abrir otro…), se cerró la pestaña o, al aplicar, la revisión ya no era la base.
  - `timeout_s`: espera del usuario en segundos, 120 por omisión, ajustada al rango 5 a 600 (un valor fuera de rango se ajusta; uno que no es entero sin signo es `bad_request`). Es la interfaz la que caduca; el lado Rust solo añade 15 s de margen por si la interfaz no responde (entonces `internal`).
  - Mientras hay una propuesta abierta en una pestaña, `apply_document` y otra `propose_document` sobre ella dan `conflict` (con `data.proposal_open: true`). Si se apaga `mcpLive` o se desmonta la interfaz con una propuesta abierta, el cliente recibe `live_disabled` y no se cambió nada. Aplicar con un trabajo en curso desde la pestaña da `job_running`.
  - **No bloquea la app**: la espera ocurre en el hilo de la conexión (la interfaz y el hilo del motor siguen libres, y la interfaz atiende otras peticiones al mismo tiempo, como lo prueba `una_propuesta_abierta_no_bloquea_otras_peticiones_ni_al_resto_del_puente`). Límite conocido: el puente solo admite **un cliente** y atiende **una petición a la vez por conexión**, así que otra petición que el mismo cliente mande mientras espera su propuesta se contesta después de la decisión. `tlaku mcp` lo avisa en la descripción de la herramienta y guarda su conexión mientras espera.
- `decide_proposal` (**decidir desde el chat**, extensión compatible de la versión 1; una app anterior responde `bad_request` «unknown method»): resuelve la propuesta abierta de esa pestaña por **el mismo camino que los botones Aplicar / Descartar** de la ventana de Tlaku. Se cierra el diálogo, el efecto es idéntico (`apply` = una sola entrada de historial `history.agent`, sube `revision`; `discard` no toca nada) y la `propose_document` que esperaba responde con la misma decisión. Gana la primera decisión, venga de la ventana o del chat. La interfaz lo atiende **sin entrar en la cola de peticiones** (como `propose_document`). Errores: `no_proposal` (esa pestaña no tiene una propuesta abierta: ya se decidió, caducó o no hubo), `busy` (`apply` con un trabajo en curso desde la pestaña: Aplicar está desactivado; la propuesta sigue abierta y `discard` sí funciona), `conflict` (el diseño cambió y la propuesta ya caducó; la `propose_document` recibe `expired`) y `bad_request` (falta `tab_id` o `decision` no es `apply`/`discard`). Como la conexión principal está ocupada esperando, el cliente lo manda por **otra conexión de decisión** (ver «Un cliente a la vez»). No toca la máquina.
- `open_path` abre un `.tlaku` como proyecto (si ya está abierto, activa su pestaña) o importa un
  diseño en una pestaña nueva (o en la activa si está vacía), con el flujo normal y **sin
  diálogos**. `tab_id` es la pestaña que queda activa.
- `focus` trae la ventana principal al frente (la resuelve Rust, sin pasar por la interfaz).

### Errores

| Código | Cuándo |
|---|---|
| `bad_request` | Método desconocido, parámetros ausentes o mal tipados, mensaje demasiado grande, `hello` repetido |
| `busy` | Ya hay otro cliente conectado (respuesta a su `hello`); o `decide_proposal` con `apply` mientras hay un trabajo en curso desde la pestaña |
| `no_proposal` | `decide_proposal` sobre una pestaña sin propuesta abierta |
| `live_disabled` | El interruptor `mcpLive` se apagó entre tanto |
| `conflict` | `base_revision` no es la actual, o hay una propuesta abierta en esa pestaña; `data: { current_revision }` (y `proposal_open: true` en el segundo caso) |
| `job_running` | La pestaña es el origen de un trabajo en curso (corriendo o en pausa) |
| `not_found` | Pestaña inexistente, o `open_path` de un archivo que no existe |
| `invalid` | Documento que no carga; archivo que no se pudo abrir o formato no soportado |
| `internal` | La interfaz no respondió a tiempo (10 s; 60 s en `open_path`; `timeout_s` + 15 s en `propose_document`) u otro fallo |
| `unauthorized` | Reservado: la app no lo manda (un token malo cierra la conexión sin responder) |

## Reenvío a la interfaz

El lado Rust no conoce el documento. Valida la forma de los parámetros y reenvía `status`,
`get_document`, `apply_document`, `propose_document`, `decide_proposal` y `open_path` a la ventana `main` con el evento `mcp://request`; la
interfaz contesta con `mcp_bridge_reply`. Una petición sin respuesta a tiempo da `internal` y una
respuesta tardía se descarta.

| Evento | Carga |
|---|---|
| `mcp://request` | `{ req, method: 'status' \| 'get_document' \| 'apply_document' \| 'propose_document' \| 'decide_proposal' \| 'open_path', params }` (`params` ya validados) |

## Comandos de Tauri

| Comando | Argumentos | Devuelve |
|---|---|---|
| `mcp_bridge_configure` | `enabled: bool` | `{ running, error: string \| null }`. La interfaz lo llama al cargar las preferencias y cada vez que cambia `mcpLive`. Encender dos veces no hace nada; un fallo (otra instancia, sin carpeta de datos) no es un error del comando: vuelve `running: false` con el motivo |
| `mcp_bridge_reply` | `req: u64`, `reply: { result? , error?: { code, message, data? } }` | `bool`: `false` si ya nadie esperaba esa respuesta |
| `open_requests_take` | — | `string[]`: archivos con los que se lanzó la app o que llegaron antes de que la interfaz estuviera lista. Desde la primera llamada, los nuevos llegan por el evento `app://open-files` |

## Instancia única y asociación de `.tlaku`

- `tauri-plugin-single-instance` (solo en `run()`): al lanzar un segundo Tlaku con un archivo, ese
  proceso entrega sus argumentos al primero y se cierra; el primero abre el archivo en una pestaña
  nueva y trae la ventana al frente. `tlaku-desktop mcp …` **no** pasa por ahí: `main.rs` lo atiende
  antes de arrancar Tauri (prueba `tests/mcp_binary.rs`), así que el plugin ni se registra.
- `bundle.fileAssociations` declara `.tlaku` (`application/x-tlaku`, rol Editor). Windows y Linux
  pasan el archivo en los argumentos; macOS lo manda como `RunEvent::Opened`.

| Evento | Carga |
|---|---|
| `app://open-files` | `{ paths: string[] }`: se abren con el flujo normal (`openPathInTab`), una por pestaña |
