# Diseñar desde una tablet (fase T2a)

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
| `design_remote_configure` | `config: {enabled, ip}` | `DesignRemoteStatus` (enciende, apaga o mueve a otra IP; apagar o mover borra todas las sesiones) |
| `design_remote_new_code` | — | `DesignRemoteStatus` con un código nuevo (el anterior deja de valer) |
| `design_remote_kick` | `id` | `DesignRemoteStatus` (expulsa una tablet y libera su candado) |

`DesignRemoteStatus` (`api.ts`): `running`, `port`, `ip`, `url` (sin código), `pair_url` (con
`#pair=<código>`, la del QR; `null` si el código ya se usó o caducó), `qr_svg`, `code_expires_in_s`,
`editor` (la tablet con la conexión abierta, o `null` = libre), `sessions[]` (`id`, `label`, `ip`,
`since_ms`, `editor`, `connected`), `error`, `addrs[]`.

## HTTP

| Ruta | Auth | Qué hace |
|---|---|---|
| `GET /`, `GET /<archivo>` | no | La interfaz embebida (`asset_resolver`). 404 si el archivo no existe |
| `POST /design/pair` | código | `{"code": "<hex>"}` → cookie `tlaku_design` (`HttpOnly`, `SameSite=Strict`) y `{ok, protocol, session}`. 401 `bad_code`; 429 `locked` con `Retry-After`. Exige `X-Requested-With` |
| `GET /design/ws` | cookie | Abre el canal de edición (WebSocket) |

Todas pasan por los filtros de `remote/` (par local, `Host` IP, `Origin` propio). Cabeceras y CSP en
la sección 2 del diseño.

## WebSocket (protocolo v1)

Cliente a servidor: `{"id": n, "cmd": "<comando>", "args": {…}}`. Servidor a cliente:
`{"id", "ok": true, "result"}` o `{"id", "ok": false, "error": {"code", "message"}}`, y eventos
`hello`, `unauthorized` (cierre 4401), `busy` (cierre 4409) y `closed`. Tabla completa en la sección 3
del diseño.

Comandos permitidos (lista cerrada; el resto responde `forbidden`): `freehand_fit`, `geometry_op`,
`shape_op`, `warp_objects`, `hull_outline`, `tangent_circles`, `text_outline`, `font_capabilities`,
`list_fonts`, `generate_code`, `list_generators`, `generate_part`, `review_design`. Sus argumentos y
resultados son los de [edicion.md](edicion.md).

## Interfaz

`apps/desktop/src/api/remote.ts`: `RemoteTransport` (conexión, peticiones con `id`, estado),
`createRemoteApi` (un `LaserApi` donde solo los comandos permitidos viajan; los demás fallan al
instante con `RemoteError('not_available')`), `REMOTE_COMMANDS` (idéntica a `ALLOWED`, una prueba las
compara) y `pairWithCode`. `api/index.ts`: `ApiKind` ahora incluye `remote`, que se elige solo cuando
la compilación es `tauri` pero la página corre en un navegador sin `__TAURI_INTERNALS__`.
