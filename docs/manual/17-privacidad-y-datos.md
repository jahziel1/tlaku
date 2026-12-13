# Privacidad y datos que manda Tlaku

Los instaladores oficiales de Tlaku mandan **datos anónimos de uso y errores** para decidir qué mejorar: qué se usa, con qué máquinas y qué falla. **Nunca tus diseños ni tus archivos.** Este capítulo dice exactamente qué se manda, qué nunca, cuánto se guarda y cómo verlo. La misma información está en la [página pública de privacidad](https://jahziel1.github.io/tlaku/privacidad/).

> **No hay un interruptor en la aplicación.** Tlaku es software libre: quien no quiera mandar nada compila el programa desde el código y esa compilación no manda nada (ver [Compilar sin telemetría](#compilar-sin-telemetria)).

## En corto

- Son **conteos y códigos** de una lista cerrada. Nada de tu trabajo.
- **No hay cuenta ni un identificador que te siga**: cada arranque lleva un número al azar y cada día otro, que se tira a medianoche.
- **El servidor no guarda tu dirección IP.**
- Los errores se guardan 180 días y los conteos de uso 3 meses.
- Puedes ver el próximo lote, tal cual saldría, en **Ayuda > Qué datos manda Tlaku…** (ver [Cómo verlo en la app](#como-verlo-en-la-app)).

## Qué se manda

Un lote es un JSON pequeño (64 KiB y 200 eventos como máximo). El servidor **rechaza cualquier campo que no esté en la lista** y cualquier texto con rutas.

**Datos de la instalación, en cada lote:**

| Campo | Qué es |
|---|---|
| Versión | La versión de Tlaku. |
| Sistema | Windows, macOS o Linux, y el número mayor del sistema (en Linux, el del kernel). |
| Procesador | Solo el tipo (`x86_64` o `aarch64`). |
| Idioma | El de la interfaz de Tlaku, no el del sistema. |
| Cómo se instaló | El tipo de instalador (`dmg`, `msi`, `nsis`, `appimage`, `deb`, `rpm`, `flatpak` u `other`). |
| Modo | Si la interfaz estaba en modo sencillo o completo. |
| Identificadores | Dos números al azar: uno por arranque y otro por día. |

**Eventos:**

| Evento | Qué lleva |
|---|---|
| Inicio de sesión | Solo que Tlaku se abrió. |
| Uso de funciones | El nombre interno de un comando (por ejemplo, el de dibujar un rectángulo) y cuántas veces se usó en la sesión. Ni el orden ni la hora. |
| Máquina | El tipo de controladora (GRBL, Ruida, K40, galvo…), el firmware que ella dice de sí misma (solo en las de tipo GRBL o Marlin; en Ruida, K40 y galvo va vacío porque su texto lleva números de tarjeta o de USB), el área de trabajo redondeada a 50 mm y si la conexión salió bien o con qué código falló. **Las máquinas virtuales no se anotan.** |
| Trabajo | El tipo de controladora, el tipo de trabajo (corte, grabado, mixto o galvo), cómo terminó (terminado, cancelado, con error, con alarma o interrumpido) y, en **intervalos**, la duración («5 a 15 minutos») y el número de capas («2 a 3»). Nunca valores exactos. |
| Error | Un código estable (como `gcode_zero_power`) y el lugar donde ocurrió (un comando o un módulo). **Nunca el texto del mensaje**, porque puede llevar rutas o nombres: un error sin código sale como `uncoded`. |
| Cierre inesperado | Si Tlaku se cierra por un fallo: si fue en el motor o en la interfaz, y el módulo y la línea **de nuestro propio código** (como `tlaku_raster::scan:196`). Sin mensaje y sin rutas. |

## Lo que nunca se manda

- Tus diseños, vistas previas ni el G-code.
- Nombres o rutas de archivos.
- Textos, nombres de capas, de materiales o de perfiles que hayas escrito tú.
- Puertos serie, direcciones IP ni nombres de tu red local.
- Números de serie.
- El nombre de tu equipo o de tu usuario.
- Tu ubicación.
- La hora exacta de cada acción: el servidor pone la fecha del lote.
- Los mensajes de error: solo su código.

El servidor tampoco **guarda la dirección IP** de quien manda un lote.

## Sin identificador fijo

Tlaku **no tiene un identificador de instalación** que dure de un día a otro. Usa dos números al azar:

- **De sesión:** nuevo en cada arranque; solo vive en la memoria.
- **Del día:** nuevo cada día (por la fecha local); se guarda en un archivo pequeño solo para reutilizarlo ese día y se reemplaza al cambiar la fecha.

Así se cuentan las instalaciones activas por día sin seguir a nadie de un día al siguiente.

## Cuándo se manda

- **Al abrir Tlaku** (lo que quedó pendiente) **a los 15 minutos de abrirlo** (así cuenta también quien lo prueba una sola vez) y luego **cada 4 horas de uso**, en segundo plano.
- **Nunca mientras hay un trabajo en marcha** en la máquina: se espera a que termine.
- **Al cerrar no se espera a la red:** el lote en curso se guarda en el disco y sale en el siguiente arranque, así que cerrar Tlaku nunca se retrasa.
- Sin internet o con el servidor caído, el lote espera en una cola en el disco (20 lotes o 512 KiB como máximo; se tiran los más viejos) y se reintenta al siguiente arranque.
- La tablet ([Diseñar desde una tablet](06c-disenar-desde-tablet.md)) y el [servidor MCP](06b-servidor-mcp.md) no mandan nada.

## Dónde se guarda y cuánto tiempo

| Qué | Dónde | Cuánto tiempo |
|---|---|---|
| Conteos de uso | Cloudflare Analytics Engine | 3 meses |
| Errores y cierres inesperados, agrupados por día con un contador | Cloudflare D1 | 180 días |

Es un servidor propio del proyecto (Cloudflare Workers), sin SDKs ni servicios de analítica de terceros.

## Cómo verlo en la app

- **La tarjeta del primer arranque.** La primera vez que abres una versión que manda datos, una tarjeta discreta (abajo a la izquierda del lienzo) lo avisa, con los botones **Ver qué se manda** y **Entendido**. No bloquea nada ni pide permiso, y solo aparece si esa compilación de verdad manda datos.
- **Ayuda > Qué datos manda Tlaku…** abre un diálogo con una explicación corta, el **próximo lote en JSON con formato, tal cual saldría**, un botón **Copiar** y el enlace a la página pública. Arriba del lote dice si **esa compilación manda datos o no**. Si el lote aún no tiene mucho, es porque se arma con lo ocurrido desde el último envío.

## Compilar sin telemetría

El interruptor es de compilación: los instaladores oficiales se compilan con la variable `TLAKU_TELEMETRY_CONFIG_URL`. **Sin esa variable el módulo no hace nada: ni red ni disco.** Una compilación propia, hecha desde el código sin esa variable, no manda nada y **Ayuda > Qué datos manda Tlaku…** lo dice. Quien reparta Tlaku (una distribución, un paquete de Linux, un fork) puede compilarlo así.

## El código

- El módulo de la app: `apps/desktop/src-tauri/src/telemetry/` (arma los lotes, los guarda y los manda).
- El servidor y su esquema cerrado: `telemetry/` y `telemetry/schema/v1.json`.
- El diseño, con las razones de cada decisión: `docs/diseno-telemetria.md`.

Siguiente: [Índice](00-indice.md)
