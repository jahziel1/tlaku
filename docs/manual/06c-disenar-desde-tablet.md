# Diseñar desde una tablet

Con esta función dibujas y editas **desde una tablet (iPad, Android, Surface…) mientras la máquina sigue conectada a la computadora**. La tablet no instala nada: abre Tlaku en su navegador, por la red local (Wi-Fi), y trabaja sobre **el diseño que tienes abierto en la computadora**. Sirve para dibujar a mano con el lápiz, acomodar piezas sobre el material con el dedo o **calcar una foto con la cámara**, y luego revisar y enviar el trabajo desde la computadora de siempre.

> **Ojo:** es una ayuda para diseñar. **Desde la tablet nunca se maneja la máquina.** Probar, enmarcar, enviar o iniciar un trabajo se hace solo en la computadora, con su lista de comprobación de siempre ([Enviar trabajos con seguridad](09-enviar-con-seguridad.md)). Se probó con un navegador y una tablet simulada; **falta probarlo con un iPad con Apple Pencil, una tablet con S Pen y una Surface reales** (ver [Límites conocidos](#límites-conocidos)).

## Antes de empezar: lo que debes saber

- **Apagado de fábrica.** Solo se enciende cuando tú lo activas, en **Ayuda > Diseñar desde una tablet…**. Mientras está apagado no se abre ningún puerto.
- **No hay HTTPS.** La conexión entre la tablet y la computadora **no está cifrada** (en una red local no se puede conseguir un certificado de confianza para una dirección privada). Quien pueda espiar esa Wi-Fi vería el código de emparejamiento y tu diseño. **Úsalo solo en tu red de casa o del taller, con contraseña; nunca en un Wi-Fi público.** El código de emparejamiento sirve una sola vez y caduca a los 2 minutos, y la computadora lo avisa en la propia ventana.
- **Solo escucha en tu red local** (nunca en internet) y exige el código del QR: otro equipo de la red no puede entrar sin él.

## Paso a paso

1. En la computadora abre el diseño que quieres editar y ve a **Ayuda > Diseñar desde una tablet…**. Pulsa **Activar**. Debe aparecer «Escuchando en 192.168.x.x:47803» y un código QR.

   Si la computadora está en varias redes (cable, Wi-Fi, VPN), elige en **Dirección de red** la misma red a la que está conectada la tablet. La opción **Automática** elige la más probable.
2. Conecta la tablet **a la misma red Wi-Fi** que la computadora.
3. Abre la cámara de la tablet, apunta al código QR y toca el enlace. Se abre el editor en el navegador de la tablet. La página queda **emparejada**: la computadora la muestra en **Tablets emparejadas** y, mientras edita, dice «Conectada y editando: …».
4. Para emparejar **otra** tablet (o la misma de nuevo), pulsa **Código nuevo**: el anterior deja de servir. **Desconectar** saca a una tablet; **Desactivar** apaga el servidor y saca a todas.

La tablet edita **la pestaña que estaba activa en la computadora** al conectarse. Si abres otro diseño en la computadora, recarga la página de la tablet.

## Qué ves y cómo se usa

- **Abajo, al alcance del pulgar:** **Deshacer** y **Rehacer** (siempre visibles), y las herramientas básicas: **Seleccionar**, **A mano** (dibujo a mano), **Formas** (rectángulo, elipse, polígono, estrella y línea), **Texto** y **Mover vista**. Al final está **Calcar una foto**.
- **El lápiz dibuja y selecciona; el dedo mueve y hace zoom.** Con «A mano», un dedo mueve la vista para que apoyar la mano no deje trazos; con las demás herramientas, el dedo actúa como un ratón. Dos dedos mueven y hacen zoom a la vez. Si apoyas la palma mientras el lápiz está sobre la pantalla, el toque se ignora.
- **Barra flotante junto a la selección:** **Duplicar**, **Girar 90°**, **Centrar en la cama**, **Ajuste magnético** y **Borrar**. Aparece **debajo** de lo seleccionado (o arriba, o al lado si no cabe) para no taparlo, y se esconde mientras arrastras.
- **Campos grandes en milímetros** encima de la barra inferior: **X**, **Y**, **Ancho** y **Alto** de la selección, con el teclado numérico de la tablet y un candado para **mantener la proporción**. Escribe el número y toca fuera del campo (o «Listo»).
- **Pulsación larga** sobre el lienzo: abre el mismo menú contextual de la computadora (agrupar, orden, alinear, voltear, duplicar…), sin las opciones que tocarían archivos.
- Con **un texto seleccionado** aparece una hoja arriba para escribirlo con el teclado de la tablet y cambiar su tamaño. Las variables, los códigos y las fuentes SHX no están en la tablet.
- Todos los controles de la tablet miden **al menos 44 px** para que se puedan tocar con el dedo.

La página usa el idioma del navegador de la tablet (español o inglés).

## Qué pasa en la computadora

- **Cada gesto se pinta al instante en la tablet** y se envía a la computadora **cuando el lápiz o el dedo se levantan** (con una pausa corta). Arriba de la tablet ves si está «Al día con la computadora».
- **Un lote, un paso de historial.** En la computadora, lo que manda la tablet queda como una entrada de **Historial** con la etiqueta «Tablet: …». **Deshacer en la computadora quita el lote entero** de esa entrada, no un trazo suelto.
- **Un solo editor a la vez.** Si otra tablet ya está editando, la segunda ve «Otra tablet está editando ahora» y no entra hasta que la primera termine o la desconectes. Si una tablet pierde la Wi-Fi, su lugar queda **reservado unos 30 segundos** para que pueda reconectarse.
- **Conflictos.** Si cambias el diseño en la computadora **mientras la tablet también lo cambia**, el cambio de la tablet se rechaza: la tablet recarga el diseño de la computadora, avisa y lo último que dibujó sin enviar se pierde (vuelve a hacerlo). Nada se sobrescribe a ciegas. Si en la computadora se **cierra la pestaña** o hay un **trabajo en curso** que sale de ella, la tablet no puede cambiarla y lo dice.
- **Sin conexión, el editor sigue.** Si se pierde la red, puedes seguir dibujando; al reconectar, la tablet vuelve a pedir el diseño: si la computadora no cambió, manda lo pendiente; si cambió, recarga y avisa. Tras varios intentos se rinde y ofrece **Reintentar**.
- Las **imágenes enlazadas desde el disco** se ven en la tablet como un marcador (la tablet no puede leer archivos de la computadora), pero **siguen intactas** en el diseño.

## Qué NO se puede hacer desde la tablet (y por qué)

La tablet solo hace **cálculo de edición**: entra geometría o texto y sale geometría o texto. **No puede:**

- **Conectar, mover, enmarcar, probar, iniciar ni enviar nada a la máquina.**
- **Abrir, importar, guardar ni exportar archivos**, ni leer o escribir carpetas de la computadora; tampoco usar la biblioteca de materiales, las preferencias, la cola o el historial de trabajos.

**Por qué:** la conexión no está cifrada y cualquier equipo de la red local que consiguiera una sesión podría, si pudiera hacer eso, mover un láser. Por eso **el servidor de la computadora rechaza esos comandos** (no solo los esconde en la pantalla): lo que no está en una lista cerrada de comandos de diseño recibe un error «no permitido» sin ejecutar nada, y una prueba automática lo comprueba contra todos los comandos de la app. Para esas cosas, usa la computadora.

## Calcar una foto con la cámara

1. Toca **Calcar una foto** en la barra inferior. La tablet abre su cámara (o el selector de fotos). Funciona mejor con **trazos oscuros sobre papel blanco**, con buena luz y la hoja plana.
2. Al elegir la foto se abre la hoja **Calcar una foto** con una vista previa y dos controles: **Umbral** (qué tan oscuro debe ser algo para contar como trazo) y **Detalle** (de 1 a 5; más detalle conserva manchas más pequeñas). Los demás ajustes del calco son los de siempre.
3. Pulsa **Calcar**. Verás «Preparando la foto…» y «Calcando en la computadora…». **Si la foto mide más de 4000 px de lado o pesa más de 12 MiB, la tablet la reduce** antes de enviarla (la hoja lo avisa).
4. El resultado entra al diseño **centrado en la cama y a un 80 % de su tamaño**, seleccionado, para que lo muevas o cambies su tamaño con los campos en mm. Es **un solo paso de historial**: deshacer lo quita. Si no encuentra trazos, prueba otro **Umbral** o más **Detalle**; con **Otra foto** eliges otra.

La foto viaja a la computadora **por sus bytes** y se vectoriza en memoria: **no se guarda en el disco de la computadora** ni se envía a ningún servicio de internet.

## Capas, piezas y códigos desde la tablet

Toca **Más** en la barra inferior: se despliegan **Capas**, **Piezas** y **Código**. Cada uno abre una hoja encima del lienzo (con una **X** para cerrarla). Todo lo que haces ahí es un cambio normal del diseño: viaja a la computadora igual que un trazo y **deshacer** lo quita.

- **Capas.** Elige la capa tocando su nombre (al abrir, aparece la de lo que tienes seleccionado). Si hay una selección en otra capa, el botón **Pasar la selección a «…»** la mueve a la capa elegida. Con los campos grandes cambias la **velocidad** (mm/min; en una máquina galvo, mm/s), la **potencia** (0 a 100 %) y las **pasadas**; con los tres botones, el **modo** (línea para cortar, relleno para grabar, imagen); y con el último botón, si la capa se **ve en el lienzo**. Un valor fuera de rango se acota solo. Cada campo cambiado es **un paso de historial**. Los materiales de la biblioteca no están aquí: viven en el disco de la computadora.
- **Piezas.** Elige un generador (caja, bisagra, engranajes…), ajusta sus medidas con los campos grandes (ya vienen con los valores de fábrica; **Valores de fábrica** los restaura) y toca **Insertar**. La hoja muestra una vista previa y el tamaño; las piezas entran a la cama en un espacio libre, en la capa de corte activa (los rótulos van a una capa nueva de poca potencia) y son **un solo paso de historial**.
- **Código.** Elige el tipo (QR, Data Matrix y los códigos de barras), escribe el contenido y ajusta el tamaño y el margen. La computadora calcula el código y lo ves en la hoja; **Insertar** lo deja en el centro de lo que ves, en la capa activa. No hay variables ni columnas de archivos, y el texto legible bajo las barras tampoco (necesita fuentes del disco de la computadora).

## Problemas comunes

| Síntoma | Qué hacer |
|---|---|
| **La tablet no abre la dirección del QR** («no se puede conectar», se queda cargando). | Casi siempre es **aislamiento de clientes** del Wi-Fi: algunas redes de invitados, routers o puntos de acceso impiden que los aparatos se vean entre sí. Conecta la tablet y la computadora a la **red principal** (no a la de invitados) o a una sin aislamiento. Comprueba que la tablet y la computadora estén en la misma red. |
| La tablet y la computadora están en la misma red pero **no conecta**. | Revisa el **cortafuegos** de la computadora: en macOS acepta «permitir conexiones entrantes» para Tlaku; en Windows, deja que Tlaku use **redes privadas** en el aviso del Firewall; en Linux, abre el puerto que muestra el diálogo (47803 por omisión). Si la computadora usa una **VPN** o varias redes, elige la **Dirección de red** correcta. |
| «**Otra tablet está editando ahora**». | Solo edita una a la vez. Espera a que termine o pulsa **Desconectar** en el diálogo de la computadora. |
| «**Esta tablet no está emparejada**» o «**El código caducó**». | El código sirve **una sola vez** y dura **2 minutos**. Pulsa **Código nuevo** en la computadora y escanea de nuevo. Una sesión sin actividad caduca a las 12 horas. |
| «**La computadora cerró esta sesión**». | Alguien pulsó **Desconectar**, apagó el servidor o cambió de dirección de red. Escanea el QR otra vez. |
| «**Se perdió la conexión con la computadora**». | Revisa la Wi-Fi de las dos. El editor sigue y reconecta solo; si se rinde, toca **Reintentar**. |
| «**La computadora cambió el diseño mientras tanto**». | Fue un conflicto: la tablet recargó. Vuelve a hacer tu último cambio. |
| La tablet muestra la página pero **el lápiz no es sensible a la presión**. | Sin HTTPS el navegador no entrega todos los datos del lápiz. Está previsto para una fase futura (ver abajo). |

## Ver la vista previa del corte (solo mirar)

1. Toca **Vista previa** en la **cabecera** (arriba a la derecha). Se abre una pantalla con el recorrido de **corte y grabado** sobre la cama de tu máquina, calculado en la computadora.
2. **Un dedo desplaza y dos dedos acercan o alejan** (también están los botones **+**, **−** y **Encuadrar la cama**). El deslizador **Avance del recorrido** muestra hasta dónde llegaría el láser y cuánto tiempo habría pasado.
3. A un lado ves el **tiempo estimado**, las distancias y los tiempos de corte, grabado y movimientos en vacío, el **orden de las capas** (con el botón de resaltar cada una en el dibujo) y las notas del motor. Con **Mostrar movimientos en vacío** y **Mostrar sobrebarrido** eliges qué se dibuja.
4. **Las imágenes enlazadas no entran en el cálculo** (la tablet no tiene los archivos de la computadora): un aviso dice cuántas quedaron fuera. Para verlas, usa la vista previa de la computadora. El recorrido parte siempre del origen absoluto, no de donde esté el cabezal.
5. Si el diseño cambia mientras la pantalla está abierta, un aviso ofrece **Actualizar**. **Volver al diseño** la cierra.

Es **solo para mirar**: no hay ningún botón para iniciar, enmarcar ni enviar. La computadora le da a la tablet el perfil de la máquina **sin puerto, dirección de red, macros ni posiciones guardadas**.

## Límites conocidos

- **Sin HTTPS** (ver arriba): úsalo solo en redes de confianza. Una fase futura traerá una autoridad de certificados propia para poder usar HTTPS, instalar la página como app y verla a pantalla completa.
- **Falta probarlo con tablets y lápices reales** (iPad con Apple Pencil, tablet Samsung con S Pen, Surface): hasta ahora se probó con un navegador a tamaño de tablet. Ningún simulador da presión ni hover.
- **Una sola pestaña por conexión** (la que estaba activa en la computadora) y **un editor a la vez**; editar varias tablets a la vez no está previsto por ahora.
- Las imágenes del disco se ven como un marcador, y no hay nodos, ni deformar, ni booleanas en la barra de la tablet (varias opciones sí salen con la pulsación larga).

---

Siguiente: [Vista previa y orden de corte](07-vista-previa.md)
