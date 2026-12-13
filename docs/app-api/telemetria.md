# Contrato app-motor: telemetría

Parte de [el contrato app-motor](README.md). Tres comandos para anotar eventos de uso y errores y mostrar
«Qué datos manda Tlaku». Código: `apps/desktop/src-tauri/src/telemetry/`. Diseño y campos permitidos:
[../diseno-telemetria.md](../diseno-telemetria.md); esquema cerrado: `telemetry/schema/v1.json`.

## Qué es y qué no es

- **Sin interruptor en la interfaz.** El interruptor es de compilación: `TLAKU_TELEMETRY_CONFIG_URL`
  (`option_env!`) es la dirección del JSON `{"v":1,"endpoint":"https://..."}`. Sin ella el módulo **no hace
  nada de red ni de disco** y solo acumula en memoria (para `telemetry_preview`). Solo en compilaciones de
  depuración se acepta también la variable de entorno del mismo nombre, en tiempo de ejecución.
- Los comandos **nunca fallan hacia la interfaz**: un evento inválido se ignora en silencio (en depuración se
  imprime el motivo en la consola de Rust). La interfaz tampoco muestra nunca un error de estos comandos.
- **No están en `design_remote::dispatch::ALLOWED`:** ni la tablet ni el MCP mandan telemetría.
- Quien envía es Rust (`reqwest`, `User-Agent: Tlaku/<versión>`, 5 s), en una tarea de tokio aparte: al
  arrancar (la cola de `telemetry-queue.jsonl`, que incluye el lote guardado al cerrar) a los 15 minutos de abrir (así cuenta también quien la usa una sola vez) y luego cada 4 horas de uso.
  **Nunca mientras hay un trabajo en curso** (Rust lo sabe por la conexión activa: GRBL con `is_streaming`;
  Ruida, K40 y galvo por su estado `Run`/`Hold`/`Home`; la interfaz no tiene que avisar). Al cerrar la app el
  lote en curso se escribe en la cola de disco **sin esperar a la red**.
- `204` = listo; `4xx` = se descarta; `5xx` o fallo de red = a la cola (20 lotes o 512 KiB como máximo, se
  tiran los más viejos). `sid` nuevo por arranque (memoria); `did` nuevo por día local (`telemetry-day.json`).

## Comandos

| Comando | Argumentos | Respuesta |
|---|---|---|
| `telemetry_record` | `event: TelemetryEvent` | nada. Valida contra la lista cerrada (`feature`, `machine`, `job`, `error`, `crash`; **no** `session_start`, que anota Rust al arrancar). Un campo sobrante, un valor fuera de la lista o un texto con `/`, `\` o `:` (salvo `crash.at`) lo hace ignorar. `feature` se suma por id; el resto se encola (hasta 200 eventos por lote). |
| `telemetry_set_context` | `locale: "es" \| "en"`, `ui: "simple" \| "full"` | nada. Idioma de la interfaz y modo (`ask` cuenta como `full`) del próximo lote. Otros valores se ignoran. |
| `telemetry_preview` | (ninguno) | `{ enabled: boolean, batch: TelemetryBatch }`. El próximo lote **tal cual saldría** (sin sacarlo de la memoria) y si esta compilación manda datos. Con `enabled: false` nada sale aunque el lote exista. |

Tipos (`apps/desktop/src/api/types.ts`: `TelemetryEvent`, `TelemetryBatch`, `TelemetryPreview`) escritos a mano
sobre el esquema v1; la copia en Rust es `telemetry/schema.rs`. Una prueba (`tests.rs`) compara los patrones y las
enumeraciones de Rust con `telemetry/schema/v1.json` y valida todo lote armado contra ese JSON.

## Cómo anotar desde Rust (T-3)

```rust
use crate::telemetry::{self, Event};
telemetry::record(Event::Feature { id: "shapes.rect".into(), n: 1 });
telemetry::record(Event::Error { code: "gcode_zero_power".into(), place: "machine.start".into() });
```

`record(event: Event)` valida y descarta lo inválido; es barato y se puede llamar desde cualquier hilo. Para
`machine` y `job` hay ayudas que pasan lo que la app sabe a los valores permitidos: `normalize_firmware`,
`bed_label`, `minutes_bucket`, `layers_bucket`. `error` no lleva conteo en el esquema: cada vez es un evento. Los códigos que son un estado normal y no una falla no se anotan (`EXPECTED_CODES` en `lib/telemetryEvents.ts`: hoy `nothing_to_send`, que devuelve el cálculo del trabajo con el lienzo vacío al abrir; lo encontró la prueba contra el servidor real del 2026-12-11).

## Qué se anota y dónde (T-3)

Cada tipo de evento se anota en **un solo punto** (sin duplicar). Los ayudantes están en
`apps/desktop/src/lib/telemetry.ts` (`trackFeature`, `trackError`, `trackMachine`, `trackJob`,
`installCrashHooks`) y arman el evento con `lib/telemetryEvents.ts`, que garantiza la forma del esquema: solo ids,
códigos estables, intervalos y listas cerradas; **nunca un mensaje, una ruta ni un nombre**.

| Evento | Qué lleva | Dónde se anota |
|---|---|---|
| `feature` | `id` del comando (camelCase pasado a snake_case: `arrange.alignDialog` → `arrange.align_dialog`; uno que no cumpla el patrón va como `other`) y `n: 1` | `commands/registry.ts`, `CommandRegistry.run`. Menús, barras, atajos, paleta y menú contextual pasan todos por `run`. Un comando no disponible no se anota. Se manda un evento por ejecución (sin búfer en la interfaz: Rust ya suma por id y así no se pierden conteos al cerrar) |
| `machine` | `kind` (`DeviceKind`), `fw`, `bed` y `ok`; si falló, `err` = código estable (`uncoded` si no trae) y `fw`/`bed` vacíos | `store/machine/slice.ts`, `connect` (bien: tras el `connect` del motor; mal: en el `catch`). Una máquina virtual (`virtual:`/`virtualnet:`) **no se anota**. `fw` solo se manda para las máquinas tipo GRBL/Marlin (minúsculas, `[a-z0-9 ._-]`, 32 como mucho); en Ruida, K40 y galvo va vacío porque su texto de firmware lleva el número de tarjeta o el id del USB. `bed` = área del perfil redondeada a 50 mm |
| `job` | `kind`, `mode`, `result`, `min`, `layers` | `features/help/jobLog.ts`, `finish` (todo final de trabajo pasa por ahí; el kind sale de la máquina activa al empezar y no se anota en máquinas virtuales). `mode`: `galvo` si la máquina es galvo; si no, `cut` (capas de línea), `raster` (relleno o imagen) o `mixed`. `result`: `finished`, `cancelled`, `error`, o `alarm` (alarma de la máquina en pleno trabajo, `noteJobAlarm`). `min`/`layers` en los intervalos del esquema. `interrupted`: un trabajo que la app dejó a medias (cierre, corte de luz) se anota al reabrir, en `useJobLog.load` (`trackInterrupted`), con el `kind` que la entrada del historial guarda desde que empezó y la duración hasta el último latido (sin latido, `<1`); entradas sin `kind` (virtuales o anteriores a este cambio) no se anotan |
| `error` (comandos) | `code` = el `[codigo]` estable del error de Rust (`uncoded` si no trae), `where` = nombre del comando de Tauri (`export_gcode`) | `api/tauri.ts`, `call` (rama aparte del rechazo; el rechazo original sigue igual para quien llamó). Se omiten `telemetry_*` (un bucle) y `connect` (ya va en `machine.err`) |
| `error` (excepciones de JS en un comando) | `code` `uncoded` (o el `[codigo]` si el mensaje lo trae), `where` = id del comando | `CommandRegistry.run`, solo si lo lanzado es un `Error` (los rechazos de Tauri son texto y ya los anotó `api/tauri.ts`) |
| `error` (máquina) | `where` = `machine.job` (un trabajo termina en error: el código sale del mensaje crudo del motor) o `machine.connection` (la conexión se cae con error) | `store/machine/slice.ts`, `onJob` y `onConnection` (no en máquinas virtuales para `machine.job`) |
| `crash` (Rust) | `src: "rust"`, `at` = `módulo::archivo:línea` de **nuestro** código (`tlaku_raster::scan:196`; `other:0` si el pánico es de terceros o la ruta no se reconoce) | `telemetry/crash.rs`, `install_panic_hook` (lo instala `start`; encadena el gancho anterior). Nunca lee el mensaje. Anota el evento y **escribe la cola de disco en el acto** (`Telemetry::record_crash_now`, con `try_lock`: si el pánico ocurre con el candado en la mano no se bloquea y ese cierre se pierde) |
| `crash` (interfaz) | `src: "ui"`, `at` = `Archivo.tsx:línea` (solo el nombre del archivo; en el paquete minificado, `index-xxxx.js:columna`; `unknown:0` si no se puede) | `lib/telemetry.ts`, `installCrashHooks` (lo instala `main.tsx`): `error` y `unhandledrejection`. Una vez por arranque por cada `at` y 20 como mucho. De un rechazo solo cuentan los `Error` de JS; el aviso inofensivo `ResizeObserver loop` se ignora |

- **Límite por repetición:** un mismo (`code`, `where`) se anota como mucho 3 veces por arranque, para que un
  error en bucle no inunde el lote (`MAX_SAME_ERROR` en `telemetryEvents.ts`).
- **La tablet no anota nada:** con el transporte `remote` (`getApiKind() === 'remote'`) todos los ayudantes son un
  no-op, los ganchos de cierre no se instalan y `telemetry_*` no está en `REMOTE_COMMANDS`.
- **Nunca interrumpe:** cada anotación es «dispara y olvida», se traga cualquier falla y nunca muestra nada.
- Los ids de comando, los códigos y los lugares se prueban contra los patrones del esquema
  (`lib/telemetryEvents.test.ts` recorre todo el registro y todos los nombres de comando de Tauri).
