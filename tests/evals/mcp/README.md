# Evaluaciones del servidor MCP con un agente real

Miden si un agente de verdad (`claude -p`) usa bien las herramientas `tlaku_*`: cuántas veces acierta,
cuántas llamadas y tokens gasta, qué herramientas fallan y qué descripciones confunden. **No corren en la
CI**: gastan tokens y necesitan una sesión de Claude Code abierta (`claude` en el PATH).

## Cómo correr

```sh
# 1. Compilar el servidor (el ejecutor lo hace solo si no pasas --skip-build)
cargo build --release -p tlaku-cli

# 2. Las 20 tareas de ajuste, una vez
node tests/evals/mcp/run.mjs --split tune

# 3. Corrida «oficial»: todas las tareas, 3 repeticiones
node tests/evals/mcp/run.mjs --split all --repeat 3

# 4. Resumen (acepta varias carpetas y las compara)
node tests/evals/mcp/report.mjs tests/evals/mcp/results/<fecha>
```

Opciones de `run.mjs`: `--split tune|holdout|all`, `--only <id>[,<id>]`, `--repeat K`, `--model <m>`
(por omisión `claude-haiku-5-5`, o la variable `EVAL_MODEL`), `--max-usd <n>` (tope de gasto de toda la
corrida, 3 por omisión: al alcanzarlo se detiene y lo dice), `--jobs <n>` (tareas en paralelo, 3),
`--out <carpeta>`, `--skip-build` y `--context`.

`--context` no corre tareas: mide cuántos tokens de entrada cuesta conectar el servidor (la primera
respuesta de una tarea trivial con y sin él). Úsalo antes y después de recortar descripciones.

### Qué hace por cada tarea

1. Crea una carpeta temporal con los fixtures de la tarea; es a la vez la carpeta permitida del servidor
   (`tlaku mcp --allow-dir <carpeta>`) y el directorio de trabajo del agente.
2. Lanza `claude -p "<prompt>" --output-format stream-json --verbose --max-turns N --strict-mcp-config`
   con **solo** `--allowedTools "mcp__tlaku__*"` y `--tools ""` (ni Bash, ni Read, ni Write), sin ajustes
   del usuario (`--setting-sources ""`).
3. Cuando termina, el verificador abre lo que dejó el agente con el propio servidor MCP por stdio y aplica
   las aserciones de `expect` (ver `verify.mjs`). No reimplementa geometría.
4. Guarda `results/<fecha>/<tarea>.jsonl` (ignorado por git): la transcripción cruda y, por cada corrida,
   una línea `eval_summary` con los `tool_use` y sus argumentos, los errores (`isError`), las llamadas con
   argumentos inválidos, `num_turns`, `usage`, `total_cost_usd`, el resultado de cada aserción y la
   respuesta final.

## Costo aproximado

Con Haiku, las 30 tareas una vez cuestan unos 0,15 USD; las tres repeticiones, unos 0,45 USD. Conectar el
servidor cuesta unos 21 000 tokens de entrada en cada sesión (son las descripciones y los esquemas de
entrada de las herramientas; el `outputSchema` no se manda al modelo). Mide el número actual con
`--context`.

## Las tareas

`tasks/*.json`, una por archivo:

```json
{
  "id": "box-basic",
  "split": "tune",
  "prompt": "I'm cutting a box out of 3 mm plywood. Outside size 120 x 80 x 50 mm ...",
  "fixture": ["heart.png"],
  "max_turns": 14,
  "expect": [
    { "type": "file", "path": "box.tlaku" },
    { "type": "doc", "path": "box.tlaku", "checks": { "part_sizes": [[120, 50]], "check_ok": true } }
  ]
}
```

- `split`: `tune` (20 tareas, con las que se ajustan las descripciones) o `holdout` (10, para validar).
- `fixture`: archivos de `fixtures/` que se copian a la carpeta de la tarea. Los PNG y SVG los genera
  `node tests/evals/mcp/gen_fixtures.mjs` con fórmulas propias: nada de terceros.
- `expect`: aserciones deterministas; los tipos y las comprobaciones de `doc` están en la cabecera de
  `verify.mjs` (tamaños de piezas, caja total, área, agujeros, texto, IoU contra una referencia,
  `check_design` limpio, imágenes, acomodo dentro de la hoja y sin solaparse; en respuestas: expresión
  regular, herramienta no usada, ningún archivo nuevo).

### Cómo agregar una tarea

1. El prompt como lo escribiría un usuario real (en inglés; unas pocas en español). No nombres la
   herramienta que debería usar el agente: se mide si la encuentra.
2. Una sola tarea tiene que tener un resultado comprobable con aserciones, no con tu opinión. Si pide
   guardar o exportar, incluye `file`.
3. Si necesita un archivo de entrada, agrégalo a `gen_fixtures.mjs` (pequeño, generado) y a `fixture`.
4. Pruébala sola: `node tests/evals/mcp/run.mjs --only mi-tarea --split all`.
5. Asígnala a `tune` o `holdout`. Una tarea nueva en `holdout` no se mira para ajustar nada.

## La regla de no ajustar con `holdout`

Las descripciones y los mensajes de error de `crates/tlaku-mcp/src/tools/*.rs` se mejoran **solo** con lo
que muestran las tareas `tune`: se leen las transcripciones que fallan, se cambia lo ambiguo o el error que
no enseña cómo corregir, se corre `tune` de nuevo. `holdout` se corre al final, una vez por ronda de
cambios, solo para medir si la mejora se generaliza; si falla algo, se **informa**, no se arregla mirando
esa transcripción (sería sobreajustar: el conjunto deja de validar). Si una tarea de `holdout` resulta tener
un defecto propio (aserción mal pensada), se corrige la tarea y se anota en el informe. Máximo 2 rondas de
cambios por pasada.

Si cambias una descripción, regenera la captura y corre las pruebas del crate:

```sh
TLAKU_BLESS=1 cargo test -p tlaku-mcp --test contract
cargo test -p tlaku-mcp
```

## Qué esperar de los resultados

- El agente es estocástico: repite (`--repeat 3`) antes de concluir algo de una tarea.
- Un fallo puede ser del verificador, no de la herramienta: lee la transcripción (`jq` sobre el `.jsonl`)
  antes de tocar una descripción.
- `report.mjs` lista también las herramientas que ningún agente usó (esperable en `open_in_app` y
  `propose_in_app`: necesitan la app abierta) y las llamadas con argumentos inválidos, que son la señal más
  clara de una descripción confusa.
