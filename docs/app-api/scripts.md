# Contrato app-motor: scripts de diseño

Parte de [el contrato app-motor](README.md). Dos comandos para el diálogo «Scripts de diseño» (Herramientas >
Scripts de diseño…). Código: `apps/desktop/src-tauri/src/script/` (comandos y textos), `crates/tlaku-script/`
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
| `script_run` | `source: string`, `document: Document`, `selection: string[]`, `values?: { [clave]: valor }` | `{ status: "ok", name, document, summary: { created, changed, deleted, ops }, notes: string[], stats: { ms, ops } }` o `{ status: "error", error }`. El motor y el lote corren en un proceso hijo (`<app> script-worker`) con plazo de 13 s; si se pasa, muere o contesta basura vuelve `error` (sin `line`) y el diseño no cambia |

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

## Archivos `.tlakuscript`

Texto UTF-8. Se leen y escriben con `read_settings_backup` / `write_settings_backup` (la extensión `tlakuscript` se
agregó a las admitidas, junto a `tlakuset`, `tlakuruida`, `txt` y `csv`). Abrirlos desde fuera
(`app://open-files`) **solo los carga en el diálogo**; nunca los ejecuta.

## Cómo aplicar

`proposeScriptResult` (`features/mcpLive/handlers.ts`) abre una propuesta con `source: 'script'`, sin plazo. Aplicar
llama a `applyAgentDocument(doc, nombre, 'script')`: **una** entrada de historial con la etiqueta `history.script`.
Las propuestas de script no las puede decidir el agente del MCP (`decide_proposal` solo ve las del agente).
