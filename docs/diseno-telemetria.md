# Diseño: telemetría de uso y errores

Estado: **propuesta** (diciembre de 2026). Nada de esto está implementado.

Objetivo: saber **qué se usa, cómo, con qué máquinas y qué falla**, para decidir qué mejorar, sin
recoger nada del trabajo ni de la persona. Servidor propio en Cloudflare (subdominio del proyecto),
dentro del plan gratis, sin SDKs de terceros (código propio, licencia MIT).

## 0. Resumen y decisiones

| Tema | Decisión |
|---|---|
| ¿Se puede apagar? | **Siempre encendida en los instaladores oficiales; no hay interruptor en la app.** Quien no la quiera compila desde el código (ver la sección 4: las compilaciones propias no mandan nada salvo que se les dé la dirección del servidor) |
| Aviso | Un aviso **único** la primera vez (no bloquea, no pide permiso): qué se manda, qué no, y enlace a la página pública. En Ayuda, «Qué datos manda Tlaku» muestra el próximo lote tal cual |
| Identificador | **Sin identificador fijo por instalación.** Un id de sesión al azar por arranque y un id **diario** al azar que se tira a medianoche. Cuenta instalaciones activas por día sin seguir a nadie de un día a otro |
| Contenido | Lista cerrada de campos (sección 2). Nunca diseños, nombres de archivo, rutas, textos, IPs, puertos, números de serie ni nombres de perfil escritos por el usuario |
| Quién envía | El proceso Rust de la app con `reqwest` (ya es dependencia), en segundo plano, en lotes. La interfaz solo anota eventos con un comando Tauri. No se toca la CSP |
| Servidor | Un Worker en `telemetria.<dominio>` (pendiente: el subdominio exacto). **Analytics Engine** para conteos de uso y **D1** para errores agrupados. Sin guardar IPs |
| Máquina | La telemetría nunca bloquea ni retrasa nada: si el envío falla, se descarta. No corre en el hilo de la máquina ni durante el envío de un trabajo |
| Tablet y MCP | No mandan nada (la tablet usa el transporte remoto y no tiene el comando; el servidor MCP no lleva telemetría) |

## 1. Preguntas que debe responder

1. ¿Cuántas instalaciones se usan cada día y semana? ¿En qué sistema, versión e idioma?
2. ¿Qué controladores se conectan (GRBL, Ruida, galvo…)? ¿Con qué firmware? ¿Cuántas conexiones fallan
   y con qué error?
3. ¿Qué funciones se usan y cuáles nadie toca? ¿Modo sencillo o completo?
4. ¿Cuántos trabajos terminan, se cancelan o acaban en alarma? ¿De qué tipo (corte, grabado, mixto)?
5. ¿Qué errores salen más, en qué versión y sistema? ¿Hay cierres inesperados?
6. ¿Se adopta cada versión nueva? ¿Por qué instalador llega la gente?

## 2. Qué se manda

### 2.1 El lote

```json
{
  "v": 1,
  "sid": "8f1c…",
  "did": "2b77…",
  "app": { "version": "0.1.5", "os": "macos", "os_major": "15", "arch": "aarch64",
           "locale": "es", "install": "dmg", "ui": "simple" },
  "events": [
    { "t": "session_start" },
    { "t": "feature", "id": "shapes.rect", "n": 4 },
    { "t": "machine", "kind": "grbl", "fw": "grbl 1.1h", "bed": "400x400", "ok": true },
    { "t": "machine", "kind": "ruida", "fw": "", "bed": "", "ok": false, "err": "ruida_no_ack" },
    { "t": "job", "kind": "grbl", "mode": "mixed", "result": "finished", "min": "5-15", "layers": "2-3" },
    { "t": "error", "code": "gcode_zero_power", "where": "machine.start" },
    { "t": "crash", "src": "rust", "at": "tlaku_raster::scan:196" }
  ]
}
```

### 2.2 Campos (lista cerrada; el servidor rechaza lo demás)

| Campo | Valores | Notas |
|---|---|---|
| `v` | `1` | Versión del esquema |
| `sid` | 16 bytes al azar en hex | Nuevo en cada arranque; solo en memoria |
| `did` | 16 bytes al azar en hex | Nuevo cada día (fecha local); se guarda solo para reutilizarlo ese día |
| `app.version` | versión de la app | |
| `app.os` / `os_major` / `arch` | `macos`/`windows`/`linux`; número mayor; `x86_64`/`aarch64` | |
| `app.locale` | `es`/`en` | Idioma de la interfaz, no el del sistema |
| `app.install` | `dmg`, `msi`, `nsis`, `appimage`, `deb`, `rpm`, `flatpak`, `brew`, `winget`, `other` | Lo fija la compilación |
| `app.ui` | `simple`/`full` | Modo de la interfaz al mandar |
| `feature.id` | id de un comando del registro (`commands/definitions/`) | Conteo por sesión, no orden ni momento. Ids desconocidos para el servidor se cuentan como `other` |
| `machine.kind` | `DeviceKind` (`grbl`, `grbl_m3`, `grbl_hal`, `fluid_nc`, `grbl_lpc`, `smoothie`, `marlin`, `custom_gcode`, `ruida`, `lhy_micro`, `galvo`) | |
| `machine.fw` | firmware normalizado: minúsculas, máx. 32 caracteres, solo `[a-z0-9 ._-]` | Lo que el controlador dice de sí mismo (`Grbl 1.1h`); nada del usuario |
| `machine.bed` | área redondeada a 50 mm (`400x400`) | |
| `machine.ok` / `err` | resultado de conectar; código estable del error | Ver 2.3 |
| `job.mode` | `cut`, `raster`, `mixed`, `galvo` | |
| `job.result` | `finished`, `cancelled`, `error`, `alarm`, `interrupted` | |
| `job.min` / `job.layers` | intervalos: `<1`, `1-5`, `5-15`, `15-60`, `>60`; `1`, `2-3`, `4-8`, `>8` | Intervalos, no valores exactos |
| `error.code` | código estable (sección 2.3) | |
| `error.where` | id de comando o módulo | |
| `crash.src` / `at` | `rust`/`ui`; módulo y línea **de nuestro código** | Sin el mensaje (puede llevar rutas o textos) |

### 2.3 Errores sin datos personales

Los mensajes de error pueden llevar rutas, nombres de archivo o textos del usuario, así que **nunca se
manda el mensaje**, solo un código:

- Errores con código estable (`tlaku_i18n::coded` → `[gcode_zero_power] …`): se manda el código que da
  `split_code`.
- Errores sin código: se manda `uncoded` y el `where`. La lista de los `uncoded` más frecuentes dice qué
  errores conviene codificar después.
- Cierres: un `panic::set_hook` en Rust y `error`/`unhandledrejection` en la interfaz (hoy no existen)
  anotan `crash` con el módulo y la línea; el lote se guarda en disco y se manda en el siguiente arranque.

### 2.4 Lo que nunca se manda

Diseños, vistas previas, G-code, nombres o rutas de archivos, textos, nombres de capas, materiales o
perfiles escritos por el usuario, puertos serie, IPs o nombres de la red local, números de serie,
nombre del equipo o del usuario, ubicación, y la hora exacta de cada acción (el servidor fecha el lote).
El servidor no guarda la IP de quien manda.

## 3. Cuándo y cómo se manda

- Los eventos se acumulan en memoria y se **agregan** (un `feature` por id con su conteo).
- Se manda un lote al cerrar la app, cada 4 horas de uso y al arrancar (lo que quedó pendiente).
  Es un solo `POST https://telemetria.<dominio>/v1/batch` con JSON, de 64 KiB como máximo y 200 eventos.
- Si falla, el lote va a `telemetry-queue.jsonl` en `app_data_dir` (como mucho 20 lotes o 512 KiB; se
  tiran los más viejos) y se reintenta al siguiente arranque. Sin reintentos en bucle.
- Tiempo de espera de 5 s; corre en una tarea aparte con prioridad baja. Mientras hay un trabajo en
  curso no se manda nada (se espera a que termine).
- El proxy del sistema se respeta (`reqwest` con `system-proxy`, como ya está).

## 4. Dónde se enciende

- La dirección del servidor entra **al compilar**: `option_env!("TLAKU_TELEMETRY_URL")`, que pone el
  flujo de publicación (`release.yml`) como hace `configure-updater.sh` con el actualizador. Sin esa
  variable (compilación propia, desarrollo, CI, forks) el módulo no hace nada.
- No hay preferencia ni interruptor en la interfaz. Distribuciones o forks que no la quieran compilan sin
  la variable (o con el módulo quitado); eso se dice en el `README` y en la página pública.
- Pruebas y desarrollo: `TLAKU_TELEMETRY_URL` apuntando a `wrangler dev`/`cf dev` local.

## 5. Avisar sin pedir permiso

- **Primer arranque** de una versión con telemetría: una tarjeta discreta (no un diálogo que bloquee),
  con «Tlaku manda datos anónimos de uso y errores para mejorar. Nunca tus diseños ni archivos.» y
  los botones «Ver qué se manda» y «Entendido». Se recuerda con una preferencia `telemetryNoticeSeen`.
- **Ayuda > «Qué datos manda Tlaku»**: muestra el próximo lote en JSON, tal cual saldría, y enlaza la
  página pública.
- **Página pública** en el sitio (`site/`, es y en) con la lista de la sección 2, cuánto tiempo se guarda y
  cómo compilar sin telemetría. También el capítulo del manual sobre privacidad.
- Textos en `es` y `en`.

## 6. Servidor (Cloudflare, plan gratis)

```
app ──POST /v1/batch──▶ Worker (telemetria.<dominio>)
                          ├─ valida el esquema v1 (lista cerrada, tamaños, enumeraciones)
                          ├─ Analytics Engine: un punto por (tipo, id) del lote
                          └─ D1: errores y cierres agrupados por día (upsert con contador)
```

- **Repositorio:** carpeta `telemetry/` en este repo (Worker en TypeScript, `wrangler.jsonc`, esquema,
  pruebas con Vitest). Se despliega con Wrangler, porque el proyecto tendrá su configuración.
- **Analytics Engine** (dataset `tlaku_usage`): `indexes = [tipo]`, `blobs = [tipo, id, versión, os,
  arch, locale, install, ui, kind, fw, result, mode, …]`, `doubles = [conteo]`. Guarda 3 meses solo.
  Para contar instalaciones activas, cada `session_start` lleva `did` en un blob (`COUNT(DISTINCT)` por
  día); no se cruza con nada más.
- **D1** (`tlaku_errors`): tabla `errors(day, code, where, version, os, count)` con clave primaria
  compuesta y `INSERT … ON CONFLICT DO UPDATE SET count = count + ?`. Un error repetido mil veces es una
  fila. `crashes(day, src, at, version, os, count)`, igual.
- **Retención:** un Cron Trigger diario borra filas de D1 con más de 180 días.
- **Abuso:** cualquiera puede mandar datos falsos. Se acepta (son agregados), pero se limita: tamaño
  máximo, esquema estricto, máximo 250 puntos por petición (el límite de Analytics Engine) y, si hace
  falta, límite por IP con el limitador de Workers (la IP se usa para limitar y no se guarda).
- **Respuesta:** `204` sin cuerpo; `400` con el campo que falló. La app no reintenta un `400`.

## 7. Cómo verlo

- Consultas SQL guardadas en `telemetry/queries/` para la API SQL de Analytics Engine: activos por día,
  versiones, sistemas, controladores y firmware, funciones más y menos usadas, resultado de trabajos.
- Errores: `wrangler d1 execute tlaku_errors --remote --command "…"` o las mismas consultas.
- Más adelante, si hace falta: una página privada (Cloudflare Access) que dibuje esas consultas.

## 8. ¿Cabe en el plan gratis?

Límites gratis por día (comprobados en diciembre de 2026): Workers 100 000 peticiones;
Analytics Engine 100 000 puntos escritos y 10 000 consultas; D1 100 000 filas escritas y 5 millones
leídas, 5 GB. Desde septiembre de 2026, D1 rechaza consultas al pasar el límite hasta medianoche UTC.

| Por instalación activa y día | Estimación |
|---|---|
| Peticiones | 1 a 3 |
| Puntos de Analytics Engine | 20 a 40 (un punto por tipo e id, no por clic) |
| Filas de D1 | 0 a 3 |

Con unas 30 de puntos por instalación, **el límite que manda es Analytics Engine: unas 2 500 a 3 000
instalaciones activas al día**. Peticiones y D1 dan para mucho más. Si se acerca, el Worker muestrea con
una variable `SAMPLE_RATE` (por `did`, así una instalación entra o no entra entera ese día) y las
consultas multiplican. Pasar al plan de pago de Workers (5 USD al mes) sube los límites.

## 9. Riesgos

| Riesgo | Mitigación |
|---|---|
| **Ley en la UE (RGPD y ePrivacy).** Guardar o leer datos en el equipo para fines que no son estrictamente necesarios suele exigir consentimiento, y un identificador seudónimo cuenta como dato personal | Sin identificador fijo, solo diario y de sesión; sin IPs guardadas; datos agregados; aviso y página pública. **Aun así, mandar sin poder apagarlo es la parte con más riesgo en la UE: conviene consultarlo antes de publicar** |
| Rechazo de la comunidad (proyecto libre que «llama a casa» sin opción) | Transparencia total: código y esquema públicos, «Ver qué se manda», compilar sin la variable no manda nada |
| Distribuciones y tiendas (Flathub, Homebrew, winget) con reglas sobre telemetría | Revisar sus reglas antes de publicar; la variable de compilación permite un paquete sin telemetría si alguna lo pide |
| Datos falsos o abuso del punto de entrada | Esquema estricto, tamaños, límite por IP, muestreo |
| Pasar el límite gratis | Muestreo por `did`; los eventos que no entran se pierden sin afectar a la app |
| Retrasar la máquina | Nunca en el hilo de la máquina; no se manda durante un trabajo; un fallo se descarta |

## 10. Fases

1. **T-1 Servidor:** `telemetry/` con Worker, esquema v1, Analytics Engine, D1, cron, pruebas y consultas.
   Despliegue en el subdominio.
2. **T-2 App, base:** módulo `telemetry` en `src-tauri` (cola, lotes, envío, `did`/`sid`, variable de
   compilación), comando `telemetry_record` (en `api/`, mock sin efecto y fuera de la lista blanca de la
   tablet), `session_start`, versión, sistema e instalador. Prueba con un servidor local.
3. **T-3 Eventos:** conteo de comandos desde el registro, conexión de máquina, trabajos, errores
   codificados, ganchos de cierre (Rust e interfaz).
4. **T-4 Aviso y transparencia:** tarjeta del primer arranque, Ayuda > «Qué datos manda Tlaku», página
   del sitio, manual y `README`.
5. **T-5 Publicación:** `TLAKU_TELEMETRY_URL` en `release.yml`, notas de la versión.

Pruebas: el esquema v1 vive en un JSON compartido; Rust comprueba que todo lote que arma lo cumple, el
Worker que rechaza lo que no; una prueba revisa que ningún lote lleve rutas (busca `/`, `\\`, `:` fuera de
`crash.at`) ni textos del documento.
