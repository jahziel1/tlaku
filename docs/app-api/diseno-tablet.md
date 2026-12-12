# Diseñar desde una tablet (fases T2a y T2b-1)

Servidor HTTP + WebSocket opcional que sirve la interfaz a una tablet por la red local y deja que
llame a los comandos de **edición** (nunca a los de máquina ni a los de archivos). Diseño completo,
riesgos y lo que falta (T2b, T3): [../diseno-tablet-t2.md](../diseno-tablet-t2.md). Código:
`apps/desktop/src-tauri/src/design_remote/` (Rust) y `apps/desktop/src/api/remote.ts` (interfaz).

Es **otro servidor** que el control remoto del celular ([control-remoto.md](control-remoto.md)):
otro puerto (47803; si está ocupado, uno libre), otra autenticación y se enciende aparte. Apagado de
fábrica.

## Comandos de Tauri (solo la ventana de la computadora)

Los llama el diálogo Ayuda > «Diseñar desde una tablet…». **No están en la lista blanca de la tablet**
(una prueba lo comprueba): una tablet no puede encender ni configurar el servidor que la atiende.

| Comando | Argumentos | Devuelve |
|---|---|---|
| `design_remote_status` | — | `DesignRemoteStatus` |
| `design_remote_configure` | `config: {enabled, ip, tls?}` | `DesignRemoteStatus` (enciende, apaga o mueve a otra IP o de modo; apagar, mover o cambiar de modo borra todas las sesiones). `tls` es `true` (HTTPS, **por omisión**) o `false` (HTTP sin cifrar). Si no se puede cargar o crear la raíz, no arranca y `error` lo dice: no hay vuelta silenciosa a HTTP |
| `design_remote_tls_regenerate` | — | `DesignRemoteStatus` (T3-2). Borra la raíz, crea otra, expulsa todas las sesiones y reinicia el servidor con la misma configuración; con el servidor apagado solo cambia la raíz. Falla (promesa rechazada con el texto) si no se pudo crear la raíz; en ese caso no cambia nada. Las tablets deben instalar la raíz nueva (`root_regenerated`) |
| `design_remote_setup_open` | — | `DesignRemoteStatus` (T3-3). Abre el servidor HTTP **temporal** de instalación del certificado (puerto 47804 o el siguiente libre, en la IP del servidor) por 10 minutos; si ya estaba abierto lo reinicia con otros 10. Falla (promesa rechazada con el texto) si el servidor está apagado o en modo HTTP |
| `design_remote_setup_close` | — | `DesignRemoteStatus` (T3-3). Cierra ese puerto. También se cierra solo a los 10 minutos y al apagar o reiniciar el servidor de diseño |
| `design_remote_save_root` | `path: string` | — (T3-3). Escribe el certificado raíz en DER (sin la clave) en `path`, elegido con el diálogo de guardar; nombre sugerido `tlaku-root-<8 hex de la huella, en minúsculas>.cer`. Con el servidor apagado lee o crea la raíz de la carpeta de datos. Falla con el texto si no puede escribir |
| `design_remote_new_code` | — | `DesignRemoteStatus` con un código nuevo (el anterior deja de valer) |
| `design_remote_kick` | `id` | `DesignRemoteStatus` (expulsa una tablet y libera su candado) |
| `design_remote_reply` | `req: number`, `reply: {result?, error?: {code, message, data?}}` | — (la ventana principal contesta una petición de documento de la tablet; ver abajo) |
| `design_remote_document_changed` | `tab_id: string`, `revision: number` | `boolean` (hay una tablet escuchando esa pestaña; `false` = no hace falta avisar más) |

`DesignRemoteStatus` (`api.ts`): `running`, `port`, `ip`, `url` (sin código), `pair_url` (con
`#pair=<código>`, la del QR; `null` si el código ya se usó o caducó), `qr_svg`, `code_expires_in_s`,
`editor` (la tablet con la conexión abierta, o `null` = libre), `sessions[]` (`id`, `label`, `ip`,
`since_ms`, `editor`, `connected`), `error`, `addrs[]`.

Desde T3-2 también: `tls` (modo de la última configuración; apagado, el que se usará al encender; `url` y
`pair_url` salen con `https://` o `http://` según el modo), `root_fingerprint` (SHA-256 de la raíz, `AB:CD:…`),
`root_not_after` (fin de su validez, ms desde 1970) y `root_regenerated` (la raíz es nueva: se regeneró o la
guardada faltaba o no servía; dura hasta apagar el servidor). Los tres últimos solo con el servidor encendido
en HTTPS (`null`/`false` si no). La raíz vive en `<app_local_data_dir>/design_remote/tls/`. Los campos de la
instalación en la tablet llegan en T3-3: `setup_url` (`http://<ip>:<puerto>/setup`) y `setup_qr_svg` (su QR)
mientras el panel de instalación está abierto, `setup_expires_in_s` (lo que le queda, máximo 600; `null` si está
cerrado), `tls_rejects` (apretones TLS que una tablet cortó por no confiar en la raíz, desde que arrancó el
servidor), `tls_last_reject_ip` (IP del último) y `tls_trusted_once` (una tablet ya abrió una sesión HTTPS; ver
abajo). Todos en `null`/`0`/`false` con el servidor apagado o en HTTP.

`tls_trusted_once` se marca cuando un WebSocket de diseño **emparejado** se abre sobre TLS. Se guarda como el
archivo `tablet-trusted` junto a la raíz, sobrevive a reiniciar la app y se borra al regenerar (o reemplazar) la
raíz. Sirve para plegar el paso 1 del diálogo.

## HTTP

| Ruta | Auth | Qué hace |
|---|---|---|
| `GET /`, `GET /<archivo>` | no | La interfaz embebida (`asset_resolver`). 404 si el archivo no existe |
| `GET /diag.html` | no | Página de diagnóstico de la interfaz (estática, sin sesión; la única otra página `.html` que se sirve) |
| `POST /design/pair` | código | `{"code": "<hex>"}` → cookie `tlaku_design` (`HttpOnly`, `SameSite=Strict`; en HTTPS `__Host-tlaku_design` con `Secure`) y `{ok, protocol, session}`. 401 `bad_code`; 429 `locked` con `Retry-After`. Exige `X-Requested-With` |
| `GET /design/ws` | cookie | Abre el canal de edición (WebSocket) |

Todas pasan por los filtros de red (par local, `Host` IP, `Origin` propio). Cabeceras y CSP en
la sección 2 del diseño.

### Servidor de instalación del certificado (T3-3)

Servidor HTTP aparte (`design_remote/setup.rs`), **solo** mientras el panel «Instalar certificado» está abierto
(máximo 10 minutos; se cierra al cerrar el panel, al vencer o al apagar el servidor de diseño). Va en HTTP porque
la tablet aún no confía en la raíz; por eso no reparte nada secreto (la raíz es pública, sin su clave) y la
página muestra la huella SHA-256 para compararla.

| Ruta | Qué sirve |
|---|---|
| `GET /setup` | Página HTML estática bilingüe (es/en según `Accept-Language`, en por omisión), sin JavaScript. Muestra los pasos de iPad/iPhone o de Android según el `User-Agent` (los dos si no se sabe, p. ej. un iPad con Safari «de escritorio») y la huella |
| `GET /tlaku.mobileconfig` | Perfil de iOS sin firmar con una carga `com.apple.security.root` (DER), `application/x-apple-aspen-config`, UUID al azar; sin datos del usuario ni de la red |
| `GET /tlaku-root.cer` | La raíz en DER, `application/x-x509-ca-cert`, `Content-Disposition: attachment; filename="tlaku-root-<8 hex>.cer"` |

Filtros: par local y `Host` IP (400 `bad_host`, 403 `not_local`); solo `GET` y `HEAD` (405 con `Allow`); cualquier
otra ruta, 404. Sin cookies. Cabeceras: CSP `default-src 'none'; style-src 'unsafe-inline'; img-src data:;
base-uri 'none'; form-action 'none'; frame-ancestors 'none'`, `nosniff`, `no-referrer`, `X-Frame-Options: DENY` y
`Cache-Control: no-store`. Los textos de la página son constantes bilingües de `setup.rs` (no del catálogo
`tlaku-i18n`); los errores cortos sí usan `tr!`.

### HTTPS (T3-2)

Con `tls: true` el mismo puerto habla TLS 1.2 y 1.3 con ALPN solo `http/1.1` (`axum-server` + `rustls`).
Cambia: el `Origin` válido es solo `https://<host>`; la CSP usa `connect-src 'self' wss://<host>`; la cookie es
`__Host-tlaku_design` con `Secure`, `Path=/` y sin `Domain`. `.webmanifest` sale como
`application/manifest+json` y `sw.js` como `text/javascript` con `Cache-Control: no-cache`. La hoja del servidor
(30 días, por IP) se renueva sola, en caliente y sin cortar conexiones. Código: `design_remote/tls/serve.rs`.

## WebSocket (protocolo v1)

Cliente a servidor: `{"id": n, "cmd": "<comando>", "args": {…}}`. Servidor a cliente:
`{"id", "ok": true, "result"}` o `{"id", "ok": false, "error": {"code", "message"}}`, y eventos
`hello` (incluye `build`: versión y commit corto de la app, `0.1.4-ab12cd3`, la misma fórmula que
`__TLAKU_BUILD__` de la interfaz), `unauthorized` (cierre 4401), `busy` (cierre 4409) y `closed`. Tabla completa en la sección 3
del diseño.

Comandos permitidos (lista cerrada; el resto responde `forbidden`): `freehand_fit`, `recognize_shape`,
`geometry_op`, `shape_op`, `warp_objects`, `hull_outline`, `tangent_circles`, `text_outline`, `font_capabilities`,
`list_fonts`, `generate_code`, `list_generators`, `generate_part`, `review_design`,
`trace_image_bytes`, `design_cut_preview`, `script_inspect` y `script_run` (scripts, S3-B: argumentos y resultados en
[scripts.md](scripts.md); un solo script a la vez en toda la app y tope de tamaño de la petición). Los demás tienen
sus argumentos y resultados en [edicion.md](edicion.md).

### Idioma de los errores

Tras el `hello` del servidor, la tablet puede mandar `{"event":"hello","lang":"es"|"en"}` (sin `id`,
sin respuesta). Desde ahí los errores de esa conexión salen en ese idioma. Un idioma que no se conoce
se ignora. Los cálculos que corren en otros hilos (salvo `trace_image_bytes`) contestan en el de la PC.

### Mensajes del documento (T2b-1)

No son comandos de Tauri ni están en la lista blanca (`dispatch` los rechaza como `forbidden`): los
atiende `design_remote/docsync.rs`, que reenvía la petición a la ventana principal por el evento
`design://request` `{req, method: "get_document" | "tablet_apply_document", params}`; la ventana
contesta con `design_remote_reply`. Sin respuesta en 10 s: `internal`.

| Mensaje | Argumentos | Resultado |
|---|---|---|
| `get_document` | `{tab_id?}` (sin él, la pestaña activa de la PC) | `{tab_id, name, revision, document, device: {id, name, bed, origin}}`. Sin ninguna ruta del disco. La pestaña queda ligada a la conexión |
| `apply_document` | `{tab_id, base_revision, document, label?}` | `{revision}`. Una sola entrada de historial «Tablet: {label}» (es) / «From tablet: {label}» (en) |
| `get_device` | `{}` | `{device: DeviceProfile}`: el perfil de la máquina activa de la PC **sin datos de conexión** (T2c-B) |

Errores: `bad_request` (argumentos mal formados o no es la pestaña ligada), `not_found` (pestaña
cerrada), `conflict` (`error.data.current_revision`), `job_running` (la pestaña es el origen de un
trabajo), `invalid` (documento que no es un diseño, o con una ruta del disco: el servidor rechaza
cualquier ruta no vacía y la ventana rechaza imágenes nuevas), `internal` (la ventana no contestó).
El servidor quita estas rutas de `get_document`: `path` de la pestaña, `kind.source_path`,
`kind.variable.source`, `variable_text.csv_path` y `variable_text.sources[].path`; la ventana las
devuelve al aplicar (por id de objeto y nombre de fuente).

Evento servidor a cliente: `{"event":"document","tab_id","revision"}` cuando la PC cambia la pestaña
ligada (no cuando la cambia la propia tablet). La ventana avisa con `design_remote_document_changed`.

### `get_device` y `design_cut_preview` (vista previa del corte, T2c-B)

`get_device` es un mensaje del transporte (como `get_document`; `dispatch` lo rechaza como `forbidden`). La
ventana de la PC contesta con el perfil activo y el servidor lo **limpia** antes de dárselo a la tablet
(`edit/cut_preview.rs::scrub_device`): `connection` pasa a `serial` (fuera puerto, host, URL), y se vacían
`macros`, `positions`, `start_gcode`, `end_gcode`, `feeder.feed_gcode`, `galvo.correction.cor_file` y
`ruida.magic`. Lo demás (cama, velocidades, dialecto, galvo) queda: lo usa el cálculo. Una prueba
obliga a revisar cualquier campo nuevo del perfil.

`design_cut_preview`: `{ doc: Document, device: DeviceProfile, options: JobOptions }` →
`{ preview: JobPreview, omitted_images: number }`. Es el cálculo de `compute_job` **sin máquina ni disco**:

- **Punto de partida fijo:** siempre `start_from = absolute`, sin origen de usuario, sin transformación de
  Print & Cut ni tramos; no lee el estado de la máquina (`compute_job` usa `state.head()`; aquí no hay cabezal).
- **Sin rutas del disco:** las imágenes enlazadas se **omiten** y se cuentan en `omitted_images` (no fallan);
  se borran las rutas de datos variables y el perfil se vuelve a limpiar con `scrub_device`.
- **Límites:** 5 000 objetos, un peso de 1 000 000 de segmentos de curva (por copias virtuales), **un solo
  cálculo a la vez** en toda la app (el segundo recibe un error «ya se está calculando») y 30 s de espera.
- Errores: `bad_args`, `failed` (límite, tiempo, o el error del motor, p. ej. nada que producir o fuera de la cama).

### `trace_image_bytes`

`{ data: string (base64), settings: TraceSettings, size_mm: [number, number] }` → `{ paths, warnings }`
(como `trace_image`, [edicion.md](edicion.md)). Solo PNG o JPEG (por la firma, no por el nombre), hasta
12 MiB decodificados y dentro de los límites de píxeles de `tlaku-trace`; se calcula en memoria, sin
escribir nada. Errores `bad_args` (argumentos mal formados) o `failed` (base64 inválido, formato o tamaño no permitidos, con el mensaje en el idioma de la tablet).

## Interfaz

`apps/desktop/src/api/remote.ts`: `RemoteTransport` (conexión, peticiones con `id`, estado),
`createRemoteApi` (un `LaserApi` donde solo los comandos permitidos viajan; los demás fallan al
instante con `RemoteError('not_available')`), `REMOTE_COMMANDS` (idéntica a `ALLOWED`, una prueba las
compara) y `pairWithCode`. `api/index.ts`: `ApiKind` ahora incluye `remote`, que se elige solo cuando
la compilación es `tauri` pero la página corre en un navegador sin `__TAURI_INTERNALS__`.
