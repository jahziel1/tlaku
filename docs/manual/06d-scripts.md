# Scripts de diseño

Un **script** es un programa corto en JavaScript que arma figuras y textos por ti: una rejilla de agujeros, letras en círculo, una placa con varios nombres. Lo escribes (o lo recibes de otra persona), pulsas **Vista previa**, ves qué haría y decides si lo aplicas.

> **Ojo:** un script **solo diseña. Nunca toca la máquina:** no puede conectarla, moverla, enmarcar ni iniciar un trabajo, y tampoco leer ni escribir archivos ni usar internet. Eso no depende de una revisión: esas funciones simplemente no existen dentro del script.

## Antes de empezar: lo que debes saber

- **Nada se ejecuta solo.** Abrir el diálogo, abrir un archivo `.tlakuscript` o hacerle doble clic **no ejecuta nada**. El script corre únicamente cuando pulsas **Vista previa**.
- **Revisa el código de un script ajeno** antes de ejecutarlo, como con cualquier programa. Al abrir un archivo, Tlaku te lo recuerda.
- **Corre aislado:** sin internet, sin archivos, con un máximo de **2 segundos** y de memoria. Si se pasa o se equivoca, ves el error con su línea y tu diseño no cambia.
- **Tú decides:** el resultado se muestra en la misma ventana Antes / Propuesta que usa el servidor MCP. Aplicar hace **un solo paso** en el historial («Script: …»): un **Deshacer** quita todo. Descartar no cambia nada.
- Si cambias el diseño mientras miras la propuesta, esta **caduca** y vuelves a pulsar Vista previa. Con un trabajo en curso desde esa pestaña no se puede aplicar.

## Paso a paso

1. Ve a **Herramientas > Scripts de diseño…**. La primera vez trae un script de ejemplo.
2. Escribe o pega tu script. A la izquierda ves los números de línea.
3. Si hay objetos seleccionados, el script los ve (`tlaku.doc.selection`); si no, ve todo el diseño.
4. Pulsa **Vista previa**. Aparece la ventana Antes / Propuesta con lo nuevo resaltado.
5. **Aplicar** o **Descartar**. Al aplicar, el diálogo se cierra; al descartar, vuelves a tu código.
6. **Guardar…** deja el código en un archivo `.tlakuscript` (texto UTF-8) y **Abrir…** lo carga de nuevo.

Si algo falla, el mensaje dice la **línea y la columna** y esa línea se marca en rojo en el editor.

## Cómo es un script

```js
tlaku.script({
  api: 1,
  name: 'Fila de círculos',
  description: 'Cinco círculos de 10 mm separados 15 mm.',
  run() {
    const { ops } = tlaku;
    for (let i = 0; i < 5; i++) {
      ops.addShape({ shape: 'circle', at: [10 + i * 15, 10], d_mm: 10 });
    }
  },
});
```

- Un archivo define **un** script con `tlaku.script({ api, name, description, run })`. Sin esa llamada, o con dos, da error.
- Las medidas van en **milímetros**; el origen está **abajo a la izquierda** y **Y crece hacia arriba**.
- `tlaku.doc` es el diseño **de solo lectura**: `layers`, `objects`, `selection` y `bounds_mm`.
- `tlaku.ops.*` son las operaciones de diseño. Son las mismas del servidor MCP (`tlaku_apply_ops`): `addShape`, `addText`, `transform`, `boolean`, `offset`, `close`, `delete`, `duplicate`, `setLayer`, `simplify`, `removeSmall`, `bridges`, `split`, `fillHoles` y `polarArray`. Cada una devuelve el id de lo que crea, para usarlo en la siguiente.
- El orden de las operaciones importa; todas se aplican juntas o ninguna.

## Límites

| Qué | Límite |
|---|---|
| Tiempo de la vista previa | 2 segundos |
| Memoria | 32 MiB |
| Operaciones | 1000 por script |
| Tamaño del código | 64 KiB |

No existen `eval`, `import`, `fetch`, temporizadores, `Math.random` ni nada asíncrono: una misma vista previa da siempre el mismo resultado.

## Problemas comunes

- **«El archivo no llama a tlaku.script»:** falta la llamada que define el script.
- **«El script tardó más de 2 s»:** hay un bucle muy largo o infinito; revisa la condición de salida.
- **«El script crea más de 1000 operaciones»:** divide el trabajo en varios scripts o junta formas con una sola operación (por ejemplo `path` con datos SVG).
- **La vista previa no se abre:** hay un trabajo en curso desde esa pestaña, o ya hay otra propuesta abierta.
- **Qué viene después:** parámetros con formulario, ayudas de geometría y ejemplos incluidos, y usarlos desde la tablet, están planeados y todavía no existen.

Para el detalle técnico y el diseño de la seguridad, ver `docs/diseno-scripts.md` en el repositorio.
