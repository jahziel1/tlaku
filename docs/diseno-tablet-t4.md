# Diseño de la fase T4: reconocer formas al sostener el lápiz

Continúa [diseno-tablet-t2.md](diseno-tablet-t2.md) y [plan-mcp-y-tablet.md](plan-mcp-y-tablet.md). Al terminar un
trazo a mano y dejar el lápiz **quieto un instante**, la herramienta de dibujo a mano propone cambiar el trazo
por la forma limpia que quiso hacer: recta, círculo, elipse, rectángulo girado o polígono de 3 a 8 vértices.
Esta fase tiene dos partes: **T4-A** (el cálculo y el comando, descritos aquí) y **T4-B** (la interfaz).

## 1. Decisiones

- **Cálculo puro en Rust** (`crates/tlaku-geom/src/recognize.rs`, ajustes en `recognize_fit.rs`), sin estado y sin
  dependencias nuevas. Comando `recognize_shape` en `apps/desktop/src-tauri/src/edit/recognize.rs`; entra en la
  lista blanca de la tablet porque no toca el documento ni el disco.
- **Se devuelve la forma, no un camino**: la interfaz decide qué objeto crea (un `shape` paramétrico del
  documento para círculo, elipse y rectángulo; un camino para recta y polígono) y deja el trazo original a un
  deshacer de distancia.
- **Sala limpia**: los ajustes se escribieron desde las ideas de los artículos (Kasa, Halíř-Flusser,
  Levenberg-Marquardt, la distancia de un punto a una elipse por bisección), no desde código de terceros.
- **Todos los errores se miden igual**: distancia **geométrica** de cada punto remuestreado al contorno de la
  forma (no el error algebraico de cada ajuste), así se pueden comparar formas distintas.

## 2. Contrato

Argumentos: `{ points: [x, y][], options?: { max_rel_error?: number } }`, en mm de documento (Y hacia arriba).
Resultado: `RecognizedShape | null` (campos en [app-api/edicion.md](app-api/edicion.md#reconocer-formas-recognize_shape)).

Convenciones de los campos:

| Forma | `center` | `rx`, `ry` | `rotation_deg` | `vertices` | `closed` |
|---|---|---|---|---|---|
| `line` | punto medio | 0 | 0 | los 2 extremos | `false` |
| `circle` | centro | `rx = ry` = radio | 0 | vacío | `true` |
| `ellipse` | centro | semiejes, `rx` el **mayor** | giro del eje mayor, [0, 180) | vacío | `true` |
| `rect` | centro | semilados a lo largo del eje girado (`rx`) y del perpendicular (`ry`) | [0, 90) | las 4 esquinas, antihorarias | `true` |
| `polygon` | centroide de los vértices | 0 | 0 | 3 a 8 vértices, antihorarios | `true` |

Diferencias con el texto del contrato de partida, para quien implemente la interfaz:

- En `rect`, `rotation_deg` queda en **[0, 90)** y `rx` puede ser **menor** que `ry` (un rectángulo alto y recto
  sale con `rotation_deg = 0`, `rx` < `ry`). Así un rectángulo casi recto siempre sale con 0, sea ancho o alto.
  Dibujar «ancho 2·rx, alto 2·ry, girado `rotation_deg` alrededor de `center`» da siempre el rectángulo correcto.
- En `ellipse`, `rx >= ry` siempre (el eje mayor lleva `rotation_deg`).
- Los puntos que no son finitos se **ignoran** (no hacen devolver `null` por sí solos); el mínimo de 8 puntos
  cuenta los finitos.

## 3. Algoritmo

1. **Entrada.** Se quitan los puntos no finitos. Con menos de 8 puntos o una caja de diagonal menor de 2 mm se
   devuelve `null`. `max_rel_error` no finito vale 0,06; menor o igual a 0 no reconoce nada; se acota a 0,5.
2. **Cerrado o abierto.** Cerrado si el final queda a menos del **15 %** de la diagonal de la caja del inicio.
   Un trazo abierto solo puede ser `line` (o `null`); las cuatro formas cerradas solo compiten si está cerrado.
3. **Normalizar y remuestrear.** La caja pasa a diagonal 1 y se remuestrea a **128 puntos a paso de arco fijo**
   (el anillo incluye el cierre si está cerrado). Así el ritmo de la mano (más puntos donde frena) no pesa.
4. **Candidatas** (todas sobre los puntos remuestreados):
   - **Recta**: mínimos cuadrados totales (PCA). Los extremos son las proyecciones extremas.
   - **Círculo**: Kasa (mínimos cuadrados algebraicos con los datos centrados) y refinado con
     Levenberg-Marquardt sobre la distancia `|p - c| - r`.
   - **Elipse**: ajuste directo de Halíř-Flusser (problema de valores propios de 3x3, resuelto con la cúbica
     característica) y, si falla o no da una elipse, una elipse por momentos de segundo orden; en los dos casos
     se refina con Levenberg-Marquardt sobre la distancia exacta con signo a la elipse (bisección de Eberly para
     la distancia de un punto a una elipse). Se descarta si el semieje menor es menor del 10 % del mayor.
   - **Rectángulo girado**: el rectángulo de área mínima de la envolvente convexa, refinado con
     Levenberg-Marquardt sobre la distancia con signo al rectángulo. Si el ángulo queda a menos de **4°** de un
     múltiplo de 90°, se endereza (se vuelve a ajustar centro y lados con el ángulo fijo en 0). Se descarta si el
     lado menor es menor del 10 % del mayor.
   - **Polígono** de 3 a 8 vértices: simplificación voraz (se parte de los dos puntos más separados y se agrega
     siempre el punto más lejano de su cuerda, como Douglas-Peucker), y los vértices se refinan con
     Levenberg-Marquardt sobre la distancia con signo al contorno. Se descartan los que se cruzan a sí mismos o
     tienen una arista menor del 3 % de la diagonal. De los de 3 a 8 vértices se queda el de **menos vértices**
     cuyo error no pasa de `max(1,6 · mejor, mejor + 0,006)`: así un triángulo con temblor no sale de 7 vértices.
5. **Filtro.** Una candidata pasa si su error relativo (RMS de distancia dividido entre la diagonal original) es
   menor o igual a `max_rel_error` **y** si la forma no queda lejos del trazo: el RMS de la distancia de 128
   puntos del contorno de la forma al trazo también debe pasar el umbral. Esto evita que un ocho se confunda con
   un rectángulo (todos sus puntos quedan cerca de uno, pero el rectángulo no los cubre).
6. **Elección.** De simple a compleja: recta, círculo, elipse, rectángulo, polígono. Una candidata más compleja
   gana solo si su error es menor que **0,75** veces el de la mejor más simple (el rectángulo compite con el
   error previo a enderezarse, para que enderezar no lo haga perder contra un polígono de 4 vértices).
7. **Posprocesado.** Una elipse con `ry / rx >= 0,9` pasa a círculo (con el ajuste de círculo, si pasa el
   umbral). El resultado vuelve a mm de documento.

## 4. Umbrales

| Qué | Valor |
|---|---|
| Puntos mínimos / diagonal mínima | 8 / 2 mm |
| Cerrado | final a menos del 15 % de la diagonal del inicio |
| `max_rel_error` por omisión | 0,06 |
| Remuestreo | 128 puntos |
| Ventaja que debe tener una forma más compleja | error menor que 0,75 veces el anterior |
| Elipse a círculo | `ry / rx >= 0,9` |
| Endereza el rectángulo | a menos de 4° de un múltiplo de 90° |
| Forma «delgada» (se descarta; queda la recta) | lado menor menor del 10 % del mayor |
| Vértices del polígono | 3 a 8; arista mínima 3 % de la diagonal |

Orden de magnitud medido con las pruebas (trazos sintéticos con ruido del 2 %): círculo, elipse, rectángulo y
polígonos de 3 y 6 vértices salen con un error relativo de entre 0,003 y 0,02, muy por debajo de 0,06.

## 5. Lo que no hace

- **No reconoce arcos ni trazos abiertos que no sean rectas**: un arco, una U o una «C» muy abierta dan `null`.
- **No reconoce curvas compuestas** (un óvalo con una punta, una gota, un corazón), ni formas con huecos, ni
  varias formas en un trazo: un ocho, un garabato o una espiral dan `null`.
- **No endereza elipses** a los ejes (solo los rectángulos) ni ajusta las rectas a 0/45/90° (eso lo hace
  `freehand_fit` con `snap_angles`).
- **No detecta cuadrados ni polígonos regulares** como tales: un cuadrado sale como `rect` con `rx = ry` y un
  hexágono como `polygon` con 6 vértices; la regularización queda para otra fase.
- **No pide los vecinos del dibujo**: no pega los extremos a otros objetos ni cierra con tolerancia.
- **Redondeos**: las esquinas redondeadas de un rectángulo dibujado a mano se ignoran, y no se devuelve el radio.
- Un polígono de 4 vértices que no es rectángulo (un trapecio, un romboide) sale como `polygon`.
- Un trazo con un error entre el umbral y el doble del umbral se descarta aunque a ojo «se entienda»: la
  interfaz puede subir `max_rel_error` si quiere ser más permisiva.

## 6. Interfaz

Mientras se dibuja a mano (ratón, Wacom o lápiz de la tablet), `freehandTool` arma un temporizador de **500 ms**
desde el último punto en que el puntero se movió 4 px de pantalla o más. Al cumplirse llama a `recognize_shape`
con los puntos filtrados en mm. En la tablet el comando va por el transporte remoto (`recognize_shape` está en la
lista blanca).

- **Vista previa:** si llega una forma y el puntero sigue quieto, la tinta se reemplaza por la forma (el borrador
  del lienzo). Moverse escala la forma desde su centro (círculo, elipse, rectángulo y polígono) o mueve el extremo
  más cercano de la línea. Esc, solo en escritorio, vuelve a la tinta y ese trazo ya no se reconoce.
- **Al soltar** se crea el objeto en un solo paso de deshacer («Forma reconocida: …») y queda seleccionado:
  círculo, elipse y rectángulo como formas con parámetros (`newShapeObject`, campos editables, giro en la
  matriz); línea y polígono como caminos. Un fallo, un `null` o la preferencia apagada dejan intacto el flujo de
  `freehand_fit`.
- **Preferencias:** `recognizeShapes` (activa por omisión) y `fingerDraws` se guardan con `readPref`/`writePref`
  (`tlaku.freehand.*`); en la tablet se quedan en su navegador. En escritorio son un botón de `FreehandBar`; en la
  tablet, casillas de Más › Ajustes (`SettingsSheet.tsx`), junto a enderezar a 0/45/90°, ajuste magnético,
  cuadrícula y barra para zurdos.
- **Medir y escalar:** Más › Medir activa la herramienta de medida en la tablet. Con una línea de medida hecha,
  «Escalar a…» (`ScaleToMeasure.tsx`, lógica en `measureScale.ts`) pide la longitud real (en la tablet, siempre
  en mm) y escala la selección, o todo el diseño, por real/medida desde su centro, en un solo paso de deshacer.
  Sirve también en escritorio.
- **Límite:** en la tablet no hay Esc. Si una forma reconocida no se quería, se deshace y se vuelve a dibujar, o
  se apaga el reconocimiento en Ajustes.

## 7. Pruebas

Rust, en `crates/tlaku-geom/src/tests_recognize.rs`: círculo con ruido del 2 %; elipse 2:1 girada 30° y 150°;
rectángulo de esquinas redondeadas girado 20°, y a 2° y 88° (se endereza); triángulo, pentágono, cuadrilátero y
hexágono; recta con temblor; garabato, espiral, ocho, U y arco (nada); casi círculo (círculo) contra elipse
0,8 (elipse); densidad de muestreo desigual; escala y posición lejos del origen; umbral configurable; entradas
degeneradas (vacío, repetidos, NaN, infinitos, colineales, ida y vuelta); 30 semillas por forma; un barrido de
400 trazos aleatorios sin pánico ni NaN. Comando: `edit/recognize.rs` (tipos y JSON) y `design_remote/dispatch.rs`
(lista blanca y despacho).
