# Dibujo a mano

La herramienta **Dibujo a mano** (atajo `D`, en el grupo Herramientas) traza con el lápiz de una tableta, el ratón o el dedo y, al soltar, deja una **línea central limpia**: un trazo sin grosor, con pocos nodos y curvas Bézier, listo para cortar o grabar. Sirve para firmas, bocetos y rótulos hechos a mano.

## Cómo se usa

1. Elige la herramienta (`D` o el ícono del lápiz en la paleta de herramientas) y la capa en la que quieres dibujar.
2. Traza sobre el lienzo. Mientras dibujas ves la **tinta**, suavizada para quitar el temblor de la mano.
3. Al soltar, el motor ajusta el trazo y agrega **un objeto vectorial nuevo** en la capa activa, seleccionado. Es **un solo paso de historial**: un `Ctrl+Z` lo quita entero. Puedes seguir trazando sin cambiar de herramienta.
4. `Esc` a mitad de un trazo lo descarta sin dejar nada.

Un toque sin arrastrar, o un trazo diminuto, no crea nada.

## Qué hace con tu trazo

- **Reduce los puntos y ajusta curvas Bézier.** Las esquinas se conservan como nodos y los tramos suaves se vuelven curvas. Ningún punto del trazo queda más lejos del resultado que la **tolerancia**.
- **La tolerancia sigue al zoom**: unos 1,5 píxeles de pantalla (entre 0,02 y 1 mm). Si acercas la vista, el ajuste es más fiel; si la alejas, más simple. Lo que ves es lo que queda.
- **La presión solo cambia el grosor de la tinta** en pantalla. Un trazo hecho con mucha o poca presión da exactamente la misma geometría.

## Opciones de la barra

La barra que aparece sobre el lienzo tiene cinco botones de dos estados:

| Opción | Qué hace |
|---|---|
| **Cerrar solo** (encendida de fábrica) | Si el trazo termina a menos de unos 10 píxeles de donde empezó, se cierra y queda como una forma cerrada. |
| **Unir a extremos cercanos** | Si el inicio o el final queda a menos de unos 10 píxeles del extremo de otro camino **abierto** de la misma capa, el extremo se pega exactamente a él. El otro objeto no se toca; después puedes fundirlos con **Unir** (en el menú Organizar). |
| **Ángulos de 0, 45 y 90°** | Endereza un trazo casi recto (a menos de 6° de esos ángulos) para que quede exacto. Solo actúa sobre trazos que son una sola recta. |
| **Dibujar con el dedo** | Por omisión el dedo no dibuja (ver abajo). Con esta opción también deja trazos. |
| **Reconocer formas al sostener** (encendida de fábrica) | Ver «Sostener para reconocer formas», abajo. |

## Sostener para reconocer formas

Si, **sin soltar, dejas quieto el lápiz o el ratón medio segundo** (se tolera un temblor de unos 4 píxeles), el motor busca la forma de lo que trazaste. Si encuentra un **círculo**, una **elipse**, un **rectángulo** (girado o enderezado si estaba a menos de 4° de recto), una **línea** o un **polígono** de 3 a 8 lados, la tinta se reemplaza por la forma limpia como vista previa. Entonces:

- **Mover** sin soltar cambia el tamaño desde el centro (círculo, elipse, rectángulo y polígono) o mueve el extremo más cercano (línea).
- **Soltar** crea la forma: círculo, elipse y rectángulo salen como formas con sus campos editables en las propiedades de forma; la línea y el polígono, como caminos. Es **un solo paso de historial**, «Forma reconocida: <tipo>».
- **`Esc`** con la forma a la vista vuelve a la tinta, y ese trazo ya no intenta reconocer: al soltar queda el trazo ajustado de siempre.

Si no hay forma que se parezca lo bastante, la tinta sigue como estaba. Se apaga con el botón **Reconocer formas al sostener** de la barra; la elección se recuerda. El cálculo lo hace el motor (`recognize_shape`).

## Lápiz, dedos y ratón

- **Ratón y trackpad** funcionan como siempre; esta herramienta no cambia nada en las demás.
- **El lápiz dibuja y selecciona**: con las demás herramientas actúa como un ratón.
- **Con Dibujo a mano, un dedo mueve la vista** en vez de dibujar, para que apoyar la mano no deje rayas.
- **Dos dedos mueven y hacen zoom** a la vez, con cualquier herramienta. Si un primer dedo había empezado algo (una selección, un arrastre), se descarta al llegar el segundo.
- **Mientras el lápiz está apoyado se ignoran los toques** (la palma). Si el lápiz llega cuando ya hay dedos en el lienzo, esos toques se cancelan y se ignoran hasta que se levanten.
- Si el sistema cancela un trazo (por ejemplo, una notificación), se descarta sin dejar nada.

## Lo que falta o es distinto

- **No ajusta a la cuadrícula**: el trazo ajustado no se pega a ella. Las formas reconocidas al sostener tampoco (ver arriba).
- **Probado con eventos sintéticos y con el ratón**; todavía **no con una Wacom, una Surface ni un iPad reales**. Si lo pruebas con alguno, cuenta qué tal fue.
- Los eventos fusionados del lápiz (`getCoalescedEvents`) se usan cuando el navegador los ofrece; en conexiones no seguras los trazos pueden llegar con menos puntos.
- Es una herramienta del escritorio: editar desde una tableta por la red local es un trabajo futuro.
