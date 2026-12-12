# Contrato app-motor: scripts de diseño

Parte de [el contrato app-motor](README.md). Seis comandos para el diálogo «Scripts de diseño» (Herramientas >
Scripts de diseño…): dos de cálculo (`script_inspect`, `script_run`) y cuatro de «Mis scripts» (`script_mine_*`). Código: `apps/desktop/src-tauri/src/script/` (comandos y textos), `crates/tlaku-script/`
(motor) y `apps/desktop/src/features/scripts/` (diálogo). Diseño: `docs/diseno-scripts.md`. Manual:
`docs/manual/06d-scripts.md`.

## Qué es y qué no es

- Un script JavaScript (QuickJS, `rquickjs`) corre aislado y **solo produce operaciones de diseño** (el mismo
  lenguaje que `tlaku_apply_ops` del MCP). Esas operaciones se aplican a una **copia** del documento que llega
  como argumento; el resultado vuelve a la interfaz, que lo muestra como propuesta (ventana Antes / Propuesta).
- **No toca la máquina, el disco ni la red**, ni la ventana: los comandos no reciben ni devuelven nada de eso.
  `tlaku-script` no depende de ningún crate de máquina (lo comprueba `crates/tlaku-script/tests/safety.rs`).
- **Sí están en `design_remote::dispatch::ALLOWED`** (S3-B): la tablet los llama por su WebSocket con los mismos argumentos
  (`source`, `document`, `selection`, `values`; nunca rutas) y las mismas respuestas. Pasan por `script/remote.rs`: tope de
  tamaño **antes** de lanzar nada (código de más de 64 KiB, más de 5000 objetos o un diseño con demasiadas curvas, más de
  5000 ids de selección o más de 64 valores del formulario responden `status: "error"` con `desktop.script.remote_too_big`),
  el **mismo semáforo** de «un script a la vez» que la ventana de la PC (si la PC corre uno, la tablet recibe «Ya hay otro
  script en curso», y al revés) y los errores en el idioma con que saludó la tablet (el idioma se pasa al hilo bloqueante y
  al hijo). El resultado es solo una propuesta: la tablet la muestra y la aplica ella, con una entrada de historial.
- Un cálculo a la vez: si hay otro en curso, el segundo responde `error` con «Ya hay otro script en curso».
- Los errores del script **no son errores del comando**: vuelven como `{ status: "error", ... }` con texto ya
  traducido (`desktop.script.*` en `crates/tlaku-i18n/locales/{es,en}/desktop.txt`), línea y columna.

## Comandos

Ambos llevan `#[tauri::command(rename_all = "snake_case")]`.

| Comando | Argumentos | Respuesta |
|---|---|---|
| `script_inspect` | `source: string` | `{ status: "ok", meta: { api, name, description, name_en?, description_en?, params } }` o `{ status: "error", error }`. Ejecuta solo la definición (`tlaku.script({...})`), con tope de 500 ms en el motor (1,5 s en total: corre en un proceso hijo que se mata); **no** corre `run`. `params` es el formulario (ver abajo). |
| `script_run` | `source: string`, `document: Document`, `selection: string[]`, `values?: { [clave]: valor }`, `bed_mm?: [ancho, alto]` (la cama del perfil de máquina activo, o ausente/`null`; el script la lee como `tlaku.doc.bed_mm`) | `{ status: "ok", name, document, summary: { created, changed, deleted, ops }, notes: string[], stats: { ms, ops } }` o `{ status: "error", error }`. El motor y el lote corren en un proceso hijo (`<app> script-worker`) con plazo de 13 s; si se pasa, muere o contesta basura vuelve `error` (sin `line`) y el diseño no cambia |

### `params` (S2)

`meta.params` es un arreglo, en el orden en que el script los declaró (hasta 24), de
`{ key, label, label_en?, type, default, ... }`. Los campos de cada `type` (`number`, `integer`, `text`, `list`, `bool`,
`choice`, `layer`) están en `docs/diseno-scripts.md` §3.4 y en el manual; la interfaz los usa tal cual
(`ScriptParam` en `apps/desktop/src/api/types.ts`). Un error en la declaración sale como `error` con la línea y la
columna de `tlaku.script`.

`values` (opcional) son los valores del formulario. **Rust los valida y acota** contra la declaración antes de llamar a
`run` (`crates/tlaku-script/src/params.rs`): número recortado a `min`/`max`, entero redondeado, texto cortado a
`max_length`, lista sin líneas vacías y cortada a `max_items`, capa vacía = `default`, valor que falta = `default`,
claves no declaradas ignoradas. Un tipo equivocado o una opción desconocida vuelve como `error` (sin línea). Sin
`values`, todo toma su `default`.

`error` es `{ message: string, line: number \| null, column: number \| null }`. La interfaz marca la línea en el editor.

Límites (`tlaku_script::Limits`): 2 s de ejecución, 32 MiB de memoria, 256 KiB de pila, 1000 operaciones, 64 KiB de
código, 4 MiB de operaciones en JSON y 10 s para aplicar el lote.

### `bed_mm` (S3-C)

`bed_mm` es solo `[ancho, alto]` en mm: ni el nombre del perfil, ni el puerto, ni nada más de la máquina. La interfaz lo saca
de `activeBedMm()` (`features/scripts/bedMm.ts`: el perfil activo del almacén, o `null` si no hay ninguno; en la tablet es el
perfil que ya recibió con el documento). Rust lo acepta si son dos números finitos entre 1 mm y 100 m; si no, el script ve
`null`. **Cómo cruza al hijo:** en su propio campo, `worker::Request::Run { bed_mm: Option<[f64; 2]> }` (`#[serde(default)]`);
`compute_with` lo pone ahí y el hijo llama a `tlaku_script::run_script_full`. Nada viaja dentro de `values`: una clave
llamada `$tlaku_bed_mm` en `values` es una clave no declarada más. La tablet puede mandar `bed_mm` en `script_run` (campo
opcional de la petición); es solo un dato de lectura.

## «Mis scripts» (S3-C)

La carpeta propia de la app: `<datos de la app>/scripts/<nombre>.tlakuscript` (`app_data_dir`). **Solo texto: nada de esto
ejecuta ni inspecciona un script.** Todos llevan `#[tauri::command(rename_all = "snake_case")]` (`script/mine.rs`) y **no**
están en la lista de la tablet (la tablet guarda los suyos en su `localStorage`).

| Comando | Argumentos | Respuesta |
|---|---|---|
| `script_mine_list` | — | `[{ name, saved_at_ms, size_bytes }]` por nombre (sin distinguir mayúsculas). No lee el contenido: la descripción de un script la da `script_inspect` cuando la persona lo abre. |
| `script_mine_load` | `name: string` | El código (texto). Error si no existe o pesa más de 64 KiB. |
| `script_mine_save` | `name: string`, `source: string` | `{ name, saved_at_ms, size_bytes }` con el nombre **ya saneado**. Reemplaza si existe. Error si el código pesa más de 64 KiB, si el nombre queda vacío o si ya hay 500. Escritura atómica. |
| `script_mine_delete` | `name: string` | `null`. Borrado normal (la app no tiene papelera); no es error que no exista. La interfaz pide una segunda pulsación. |

**Nombres:** se quita la extensión `.tlakuscript`, los separadores, `:*?"<>|` y los caracteres de control se cambian por `_`,
se quitan puntos y espacios de los bordes, se corta a 80 caracteres y un nombre reservado de Windows (`con`, `nul`, `com1`…)
lleva un `_` delante; un nombre que queda vacío (`..`, `   `) es un error. El archivo siempre queda **dentro** de la
carpeta (`../../x` → `_.._x`). Lo que no es un archivo normal (un enlace simbólico, una carpeta) no cuenta: ni se lista, ni se
lee, ni se borra. **Importar y exportar** no son comandos: la interfaz usa el diálogo de archivos con `read_settings_backup`
(tope de 256 KiB) y `write_settings_backup`, y guarda/lee con los comandos de arriba.

## Archivos `.tlakuscript`

Texto UTF-8. Se leen y escriben con `read_settings_backup` / `write_settings_backup` (la extensión `tlakuscript` se
agregó a las admitidas, junto a `tlakuset`, `tlakuruida`, `txt` y `csv`). Abrirlos desde fuera
(`app://open-files`) **solo los carga en el diálogo**; nunca los ejecuta.

## Cómo aplicar

`proposeScriptResult` (`features/mcpLive/handlers.ts`) abre una propuesta con `source: 'script'`, sin plazo. Aplicar
llama a `applyAgentDocument(doc, nombre, 'script')`: **una** entrada de historial con la etiqueta `history.script`.
Las propuestas de script no las puede decidir el agente del MCP (`decide_proposal` solo ve las del agente).
