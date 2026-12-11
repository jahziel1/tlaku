# Telemetría de Tlaku: el servidor

Un Worker de Cloudflare (`telemetria`, en <https://tlaku-telemetria.xolotlworks.com>) que recibe lotes de uso y errores de
la app y los guarda sin datos personales. El diseño completo está en
[`docs/diseno-telemetria.md`](../docs/diseno-telemetria.md); este archivo es solo para operarlo.

```
POST /v1/batch  →  valida contra schema/v1.json  →  D1 (errores y cierres agrupados)  +  Analytics Engine (conteos)
```

- **Esquema v1** (`schema/v1.json`): lista cerrada, compartida con la app (Rust). Todo lo que no esté se rechaza.
- **Límites:** 64 KiB y 200 eventos por lote. Respuestas: `204` bien; `400` con el campo (`{"error","field","reason"}`);
  `405` otro método; `404` otra ruta; `413` demasiado grande; `415` si no es JSON; `500` si falla D1 (la app reintenta).
- **Sin IPs:** el código no lee la IP ni ninguna cabecera salvo `Content-Type` y `Content-Length`. No hay `console.log`
  ni observabilidad activada. (Cloudflare ve la IP en su borde, como en cualquier sitio; este Worker no la guarda.)
- **Muestreo:** la variable `SAMPLE_RATE` de `cloudflare.config.ts` (de 0 a 1, por `did`). El peso (`1 / SAMPLE_RATE`)
  queda en `double2` de cada punto y las consultas lo multiplican.
- **Retención:** un cron diario (03:17 UTC) borra de D1 lo de más de 180 días. Analytics Engine borra solo a los 3 meses.

## Archivos

| Ruta | Qué es |
|---|---|
| `cloudflare.config.ts` | Configuración para el CLI `cf` (cuenta, Worker, enlaces D1 y Analytics Engine, cron) |
| `src/index.ts` | `fetch` (`POST /v1/batch`) y `scheduled` (retención) |
| `src/validate.ts` | Validación contra el esquema |
| `src/store.ts` | Qué se guarda: puntos de Analytics Engine y filas de D1 (la posición de cada `blob` está en su cabecera) |
| `schema/v1.json` | Esquema v1 |
| `migrations/` | Migraciones de D1 |
| `queries/` | Consultas guardadas: `01` a `07` para Analytics Engine, `08` a `11` para D1 |
| `test/` | Pruebas (Vitest con el plugin de Workers de Cloudflare, dentro del runtime real) |

## Desarrollo

```sh
cd telemetry
npm ci
npm test            # pruebas en el runtime de Workers (D1 y Analytics Engine locales)
npm run typecheck   # genera los tipos de los enlaces y corre tsc
```

Servidor local: `npx cf dev` (`http://localhost:8787/v1/batch`; la app lo usará con un archivo de configuración de
prueba, ver la sección 4 del diseño).

## Desplegar (lo hace el coordinador; ejecutar desde `telemetry/`)

`cf` usa **`cloudflare.config.ts`** (no hay `wrangler.jsonc`) y la cuenta va fijada ahí (`accountId`). Hay una sesión
iniciada con `cf auth login`; comprobarla con `npx cf auth whoami`.

Una sola vez:

```sh
# 1. Crear la base de datos D1 (el nombre debe ser el de cloudflare.config.ts)
npx cf d1 create --name tlaku_errors

# 2. Sacar su identificador (D1 lo pide para migrar) y aplicar las migraciones
DB_ID=$(npx cf d1 list | jq -r '.[] | select(.name == "tlaku_errors") | (.uuid // .id)')
npx cf d1 migrations apply "$DB_ID" --dir migrations
```

Para cada despliegue:

```sh
# 3. Construir y comprobar sin subir nada
npx cf deploy --dry-run

# 4. Desplegar (queda en https://tlaku-telemetria.xolotlworks.com; el cron se registra solo)
npx cf deploy

# 5. Probar
curl -i -X POST https://tlaku-telemetria.xolotlworks.com/v1/batch -H 'content-type: application/json' \
  -H 'user-agent: Tlaku/0.0.0' -d '{}'          # debe dar 400 {"error":"invalid", ...}
```

Notas:

- Si el paso 4 no encuentra la base por nombre, pon su identificador en `cloudflare.config.ts`:
  `bindings.d1({ name: "tlaku_errors", id: "<uuid>" })`.
- El dataset de Analytics Engine (`tlaku_usage`) se crea con la primera escritura. Si la cuenta nunca usó Analytics
  Engine, puede pedir activarlo una vez en el panel (Workers y Pages, Analytics Engine).
- Nuevas migraciones: `npx cf d1 migrations create <mensaje>`, se editan y se aplican con el paso 2 **antes** de
  desplegar el código que las usa.
- Cambiar el muestreo: `SAMPLE_RATE` en `cloudflare.config.ts` y paso 4.
- **Direcciones:** `https://tlaku-telemetria.xolotlworks.com` (dominio propio, `domains` en `cloudflare.config.ts`) y,
  de respaldo, el `workers.dev` de la cuenta. La app usa la de `site/telemetria.json`.
- **User-Agent:** `workers.dev` tiene Browser Integrity Check y no se puede apagar: una petición sin un User-Agent
  aceptable puede recibir el error 1010 antes de llegar al Worker. La app manda `User-Agent: Tlaku/<versión>`.

## Ver los datos

```sh
# Analytics Engine (conteos): consultas 01 a 07
npx cf analytics-engine sql query --file queries/01-activos-por-dia.sql

# D1 (errores y cierres): consultas 08 a 11
npx cf d1 query "$DB_ID" --sql "$(cat queries/09-errores-mas-frecuentes.sql)"
```

Las consultas de Analytics Engine multiplican por `_sample_interval` (muestreo propio de Cloudflare) y por `double2`
(nuestro `SAMPLE_RATE`). El conteo de instalaciones activas es `COUNT(DISTINCT blob18)` (el `did` diario, solo en
`session_start`) por el peso medio.

## Licencias de las dependencias

Solo herramientas de desarrollo y de prueba; nada de ellas va dentro del Worker desplegado. Todas son MIT, Apache-2.0,
ISC, BSD o 0BSD, con dos excepciones que se usan solo como herramienta local y no se redistribuyen:
`lightningcss` (MPL-2.0, lo trae Vite) y `@img/sharp-libvips-*` (LGPL-3.0, lo trae el simulador local de Workers).
No se copian ni se modifican. Revisión: `THIRD_PARTY.md`.
