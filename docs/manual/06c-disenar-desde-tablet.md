# Diseñar desde una tablet

Con esta función dibujas y editas **desde una tablet (iPad, Android, Surface…) mientras la máquina sigue conectada a la computadora**. La tablet no instala nada: abre Tlaku en su navegador, por la red local (Wi-Fi), y trabaja sobre **el diseño que tienes abierto en la computadora**. Sirve para dibujar a mano con el lápiz, acomodar piezas sobre el material con el dedo o **calcar una foto con la cámara**, y luego revisar y enviar el trabajo desde la computadora de siempre.

> **Ojo:** es una ayuda para diseñar. **Desde la tablet nunca se maneja la máquina.** Probar, enmarcar, enviar o iniciar un trabajo se hace solo en la computadora, con su lista de comprobación de siempre ([Enviar trabajos con seguridad](09-enviar-con-seguridad.md)). Se probó con un navegador y una tablet simulada; **falta probarlo con un iPad con Apple Pencil, una tablet con S Pen y una Surface reales** (ver [Límites conocidos](#límites-conocidos)).

## Antes de empezar: lo que debes saber

- **Apagado de fábrica.** Solo se enciende cuando tú lo activas, en **Ayuda > Diseñar desde una tablet…**. Mientras está apagado no se abre ningún puerto.
- **La conexión va cifrada (HTTPS) por omisión.** Como en una red local no se puede conseguir un certificado público para una dirección privada, Tlaku crea **su propio certificado de confianza** en tu computadora y tú lo instalas **una vez en cada tablet** (ver [Conexión cifrada (HTTPS)](#conexión-cifrada-https)). Ese certificado **solo sirve para direcciones de redes privadas** (192.168.x.x, 10.x.x.x…): aunque alguien lo consiguiera, no valdría para falsificar un sitio de internet.
- **Si prefieres no instalar nada**, desmarca **Usar HTTPS (recomendado)** en el diálogo. Entonces la conexión **no está cifrada**: quien pueda espiar esa Wi-Fi vería el código de emparejamiento y tu diseño, y el navegador de la tablet limita varias funciones (cámara en vivo, pantalla completa, presión del lápiz). **Úsalo así solo en tu red de casa o del taller, con contraseña; nunca en un Wi-Fi público.** El diálogo lo avisa con «Sin cifrar».
- El código de emparejamiento sirve una sola vez y caduca a los 2 minutos.
- **Solo escucha en tu red local** (nunca en internet) y exige el código del QR: otro equipo de la red no puede entrar sin él.

## Paso a paso

1. En la computadora abre el diseño que quieres editar y ve a **Ayuda > Diseñar desde una tablet…**. Con **Usar HTTPS (recomendado)** marcado, pulsa **Activar**. Debe aparecer «Escuchando en 192.168.x.x:47803» y, debajo, **Paso 1** (instalar el certificado) y **Paso 2** (emparejar).

   Si la computadora está en varias redes (cable, Wi-Fi, VPN), elige en **Dirección de red** la misma red a la que está conectada la tablet. La opción **Automática** elige la más probable.
2. Conecta la tablet **a la misma red Wi-Fi** que la computadora.
3. **Paso 1, solo la primera vez con cada tablet:** instala el certificado de la computadora en la tablet (siguiente sección). Cuando una tablet ya confía en él y abre una sesión, el diálogo **pliega el Paso 1** solo; **Instalar en otra tablet** lo vuelve a abrir.
4. **Paso 2:** abre la cámara de la tablet, apunta al código QR y toca el enlace. Se abre el editor en el navegador de la tablet. La página queda **emparejada**: la computadora la muestra en **Tablets emparejadas** y, mientras edita, dice «Conectada y editando: …».
5. Para emparejar **otra** tablet (o la misma de nuevo), pulsa **Código nuevo**: el anterior deja de servir. **Desconectar** saca a una tablet; **Desactivar** apaga el servidor y saca a todas.

La tablet edita **la pestaña que estaba activa en la computadora** al conectarse. Si abres otro diseño en la computadora, recarga la página de la tablet.

## Conexión cifrada (HTTPS)

### Cómo funciona

Al encender el servidor con HTTPS, Tlaku crea (una vez por instalación) una **autoridad de certificados propia** y su clave, que **nunca salen de tu computadora**. Esa autoridad solo puede firmar direcciones de **redes privadas**. La tablet tiene que **confiar en ella una vez**; después abre la página con el candado, sin avisos.

El **Paso 1** del diálogo te da tres cosas:

- **Abrir la instalación:** un código QR y una dirección (`http://192.168.x.x:47804/setup`) con una guía paso a paso para la tablet y la descarga del certificado. Ese puerto **solo está abierto mientras el Paso 1 está a la vista** y como máximo **10 minutos** (el diálogo muestra la cuenta atrás); se cierra al plegar el paso, al cerrar el diálogo o al apagar el servidor.
- **La huella SHA-256** del certificado, en filas de ocho bytes.
- **Guardar certificado…**, para guardar el archivo (`tlaku-root-xxxxxxxx.cer`) y pasárselo a la tablet por **AirDrop, cable o nube**. **Es más seguro que descargarlo por Wi-Fi**, porque no pasa por la red.

### iPad (iPadOS 16.4 o posterior)

1. Escanea el QR del Paso 1 y ábrelo en **Safari**.
2. Toca **Descargar perfil** y **Permitir**.
3. Abre **Ajustes** > **Perfil descargado** > **Instalar** (pide el código del iPad; aparece una advertencia de perfil sin firmar, es normal porque lo creó tu propia computadora). Tienes unos **8 minutos** desde la descarga.
4. Ve a **Ajustes > General > Información > Ajustes de confianza de certificados** y activa la confianza total en «Tlaku (…)».

### Android (11 a 15)

1. Baja el archivo `.crt` (queda en **Descargas**), o recíbelo de la computadora con **Guardar certificado…**.
2. Abre **Ajustes > Seguridad y privacidad > Más seguridad > Cifrado y credenciales > Instalar un certificado > Certificado de CA** y toca **Instalar de todos modos**.
3. Elige el archivo.
4. Comprueba la huella en **Credenciales de usuario**.

Los nombres de los menús **cambian según el fabricante y la versión** (Samsung, Xiaomi…); busca «Instalar un certificado» o «Certificado de CA» en el buscador de Ajustes. Android exige tener un **bloqueo de pantalla** (PIN, patrón o contraseña) para instalar certificados. *(Estos pasos están tomados de la documentación de cada sistema y aún faltan probarlos en dispositivos reales.)*

### Comparar la huella

Antes de aceptar, **compara la huella**: la del diálogo de la computadora debe ser **igual** a la que muestra la tablet (en el iPad, en los detalles del perfil o del certificado; en Android, en **Credenciales de usuario**). Si no coincide, **no la instales**: alguien en la red pudo haber puesto otro archivo. Guardar el certificado con **Guardar certificado…** y enviarlo por AirDrop o cable evita ese riesgo.

### Avisos del diálogo

- **«El certificado cambió: instala el nuevo en cada tablet.»** Se regeneró la autoridad (o la guardada no servía). Cada tablet tiene que instalar la nueva.
- **«Una tablet intentó abrir y aún no confía en el certificado.»** (con su dirección, si se conoce). Esa tablet todavía no hizo el Paso 1.
- **«El certificado vence el …»** Aparece cuando faltan **30 días o menos**. Regenéralo y vuelve a instalarlo en tus tablets.

### Quitar el certificado de una tablet

- **iPad:** **Ajustes > General > VPN y gestión de dispositivos >** el perfil de Tlaku **> Eliminar perfil**.
- **Android:** **Ajustes > Seguridad > Cifrado y credenciales > Credenciales de usuario >** el certificado de Tlaku **> Eliminar**.

**«Olvidar» una tablet** desde el diálogo (**Desconectar**) solo cierra su sesión: **el certificado sigue instalado** en ella. Para invalidarlo en **todas** las tablets a la vez, usa **Regenerar certificado de confianza**: borra el certificado y su clave, crea otro, cierra todas las sesiones y reinicia el servidor. Los certificados viejos quedan inútiles porque su clave ya no existe, pero conviene quitarlos de las tablets.

### Si cambia la dirección IP de la computadora

El certificado y la app instalada van atados a la dirección (`https://192.168.x.x:47803`). Si el router le da **otra IP** a la computadora, la app instalada deja de abrir y la tablet dice que no encuentra la computadora. Lo más cómodo es una **IP fija** para la computadora o una **reserva de DHCP** en el router. Si ya cambió, abre Tlaku de nuevo desde el **QR** del diálogo (en una pestaña del navegador sigue funcionando); no hace falta repetir el Paso 1.

### La app instalable y la página de diagnóstico

Con HTTPS, el navegador de la tablet ofrece **instalar Tlaku en la pantalla de inicio** (iPad: **Compartir > Añadir a pantalla de inicio**; Android: **Instalar app**). Así se abre **a pantalla completa**, y con HTTPS se habilitan además la **cámara en vivo** para calcar, evitar que la **pantalla se apague** mientras dibujas y recibir más datos del lápiz.

Si algo de eso no funciona en tu tablet, abre **`/diag.html`** en la dirección del servidor (por ejemplo `https://192.168.1.20:47803/diag.html`). La **página de diagnóstico** dice si la conexión es segura, si el service worker está activo, qué tipo de puntero y presión da el lápiz y si el WebSocket va cifrado (`wss`). Es lo que conviene copiar al pedir ayuda.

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

**Por qué:** cualquier equipo de la red local que consiguiera una sesión (sobre todo si usas el modo sin cifrar) podría, si pudiera hacer eso, mover un láser. Por eso **el servidor de la computadora rechaza esos comandos** (no solo los esconde en la pantalla): lo que no está en una lista cerrada de comandos de diseño recibe un error «no permitido» sin ejecutar nada, y una prueba automática lo comprueba contra todos los comandos de la app. Para esas cosas, usa la computadora.

## Calcar una foto con la cámara

1. Toca **Calcar una foto** en la barra inferior. La tablet abre su cámara (o el selector de fotos). Funciona mejor con **trazos oscuros sobre papel blanco**, con buena luz y la hoja plana.
2. Al elegir la foto se abre la hoja **Calcar una foto** con una vista previa y dos controles: **Umbral** (qué tan oscuro debe ser algo para contar como trazo) y **Detalle** (de 1 a 5; más detalle conserva manchas más pequeñas). Los demás ajustes del calco son los de siempre.
3. Pulsa **Calcar**. Verás «Preparando la foto…» y «Calcando en la computadora…». **Si la foto mide más de 4000 px de lado o pesa más de 12 MiB, la tablet la reduce** antes de enviarla (la hoja lo avisa).
4. El resultado entra al diseño **centrado en la cama y a un 80 % de su tamaño**, seleccionado, para que lo muevas o cambies su tamaño con los campos en mm. Es **un solo paso de historial**: deshacer lo quita. Si no encuentra trazos, prueba otro **Umbral** o más **Detalle**; con **Otra foto** eliges otra.

La foto viaja a la computadora **por sus bytes** y se vectoriza en memoria: **no se guarda en el disco de la computadora** ni se envía a ningún servicio de internet.

## Capas, piezas y códigos desde la tablet

Toca **Más** en la barra inferior: se despliegan **Medir** (una herramienta; ver «Precisión»), **Capas**, **Piezas**, **Código**, **Scripts** y **Ajustes**. Capas, Piezas, Código, Scripts y Ajustes abren cada uno una hoja encima del lienzo (con una **X** para cerrarla). Todo lo que haces ahí es un cambio normal del diseño: viaja a la computadora igual que un trazo y **deshacer** lo quita.

- **Capas.** Elige la capa tocando su nombre (al abrir, aparece la de lo que tienes seleccionado). Si hay una selección en otra capa, el botón **Pasar la selección a «…»** la mueve a la capa elegida. Con los campos grandes cambias la **velocidad** (mm/min; en una máquina galvo, mm/s), la **potencia** (0 a 100 %) y las **pasadas**; con los tres botones, el **modo** (línea para cortar, relleno para grabar, imagen); y con el último botón, si la capa se **ve en el lienzo**. Un valor fuera de rango se acota solo. Cada campo cambiado es **un paso de historial**. Los materiales de la biblioteca no están aquí: viven en el disco de la computadora.
- **Piezas.** Elige un generador (caja, bisagra, engranajes…), ajusta sus medidas con los campos grandes (ya vienen con los valores de fábrica; **Valores de fábrica** los restaura) y toca **Insertar**. La hoja muestra una vista previa y el tamaño; las piezas entran a la cama en un espacio libre, en la capa de corte activa (los rótulos van a una capa nueva de poca potencia) y son **un solo paso de historial**.
- **Código.** Elige el tipo (QR, Data Matrix y los códigos de barras), escribe el contenido y ajusta el tamaño y el margen. La computadora calcula el código y lo ves en la hoja; **Insertar** lo deja en el centro de lo que ves, en la capa activa. No hay variables ni columnas de archivos, y el texto legible bajo las barras tampoco (necesita fuentes del disco de la computadora).

## Precisión: reconocer formas, medir y escalar

- **Sostener para reconocer.** Con **A mano**, traza un círculo, un rectángulo o una línea (aunque salga torcido) y **deja el lápiz quieto medio segundo** sin levantarlo. La tinta se reemplaza por la forma limpia: un **círculo** o una **elipse**, un **rectángulo** (con su giro, o enderezado si estaba casi recto), una **línea** o un **polígono** de 3 a 8 lados. Sin soltar, **mueve el lápiz**: en círculos, elipses, rectángulos y polígonos cambias el tamaño desde el centro; en una línea, mueves el extremo más cercano. Al **soltar** se crea la forma. Círculo, elipse y rectángulo quedan como formas con sus campos editables (**Ancho**, **Alto**, giro…); la línea y el polígono, como caminos. Es **un solo paso de historial** («Forma reconocida: círculo», etc.). Si el trazo no se parece a nada, la tinta sigue y, al soltar, queda el trazo ajustado de siempre. Se puede apagar en **Más → Ajustes**.
- **Medir.** En **Más** toca **Medir** y arrastra entre dos puntos: ves la distancia, el ángulo y Δx/Δy en milímetros. Un toque sobre una forma muestra su tamaño, perímetro y área. La medida se queda hasta que cambies de herramienta.
- **Escalar a una medida real.** Con una medida hecha, toca el botón grande **Escalar a…** que sale en el panel de medida y escribe la **longitud real** en mm con el teclado numérico (por ejemplo, la medida de una regla que salía en una foto). Se escala la **selección**, o **todo el diseño** si no hay selección, por el factor real ÷ medida, **desde el centro** de lo que se escala. Es **un solo paso de historial**, y la línea de medida se ajusta para que lea el valor real. Las capas y los objetos **bloqueados** no se escalan.
- **Scripts.** **Más → Scripts** abre una hoja con los **tres ejemplos** que trae Tlaku, los scripts **guardados en esta tablet** y **Abrir archivo** (un `.tlakuscript`). Abrir un archivo **solo carga su texto**: no se lee ni se ejecuta nada hasta que toques **Leer parámetros** (y, ahora sí, nada crea figuras hasta **Vista previa**). El código se muestra **de solo lectura** para que lo revises; para cambiarlo, usa la computadora. Ajusta los **parámetros** con el formulario (campos de toque grandes) y toca **Vista previa**: la computadora corre el script y la hoja muestra el diseño **Ahora** y la **Propuesta** lado a lado. **Aplicar** lo mete como **un solo paso de historial** («Script: nombre»; **Deshacer** lo quita de una vez); **Descartar** no toca nada. **Guardar en este dispositivo** deja el script en el navegador de la tablet (hasta 20 scripts de 64 KiB; no viaja a la computadora) y **Borrar** lo quita (pide tocar dos veces). Solo corre **un script a la vez** en toda la aplicación: si la computadora tiene uno en curso, la tablet te avisa. Un script nunca arranca ni mueve la máquina.
- **Ajustes.** **Más → Ajustes** abre una hoja con casillas grandes: **El dedo también dibuja**, **Reconocer formas al sostener**, **Enderezar trazos a 0, 45 y 90°**, **Ajuste magnético**, **Ajustar a la cuadrícula** y **Barra para zurdos** (pasa **Deshacer** y **Rehacer** al lado derecho). Los ajustes se **guardan en el navegador de la tablet**: no viajan a la computadora ni cambian los de la computadora.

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
| La tablet muestra la página pero **el lápiz no es sensible a la presión**. | Sin HTTPS el navegador no entrega todos los datos del lápiz. Usa HTTPS (ver [Conexión cifrada](#conexión-cifrada-https)) y abre `/diag.html` para ver qué datos da tu lápiz. |
| El navegador avisa que **la conexión no es privada** o la tablet **no abre la dirección `https://`**. | La tablet todavía no confía en el certificado: haz el **Paso 1** (el diálogo avisa «Una tablet intentó abrir y aún no confía»). Si ya lo hiciste y cambió el certificado (se regeneró), instala el nuevo. |
| La app instalada **dice que no encuentra la computadora**. | Cambió la IP de la computadora. Abre Tlaku de nuevo desde el QR y, para que no vuelva a pasar, dale una IP fija o una reserva en el router. |

## Ver la vista previa del corte (solo mirar)

1. Toca **Vista previa** en la **cabecera** (arriba a la derecha). Se abre una pantalla con el recorrido de **corte y grabado** sobre la cama de tu máquina, calculado en la computadora.
2. **Un dedo desplaza y dos dedos acercan o alejan** (también están los botones **+**, **−** y **Encuadrar la cama**). El deslizador **Avance del recorrido** muestra hasta dónde llegaría el láser y cuánto tiempo habría pasado.
3. A un lado ves el **tiempo estimado**, las distancias y los tiempos de corte, grabado y movimientos en vacío, el **orden de las capas** (con el botón de resaltar cada una en el dibujo) y las notas del motor. Con **Mostrar movimientos en vacío** y **Mostrar sobrebarrido** eliges qué se dibuja.
4. **Las imágenes enlazadas no entran en el cálculo** (la tablet no tiene los archivos de la computadora): un aviso dice cuántas quedaron fuera. Para verlas, usa la vista previa de la computadora. El recorrido parte siempre del origen absoluto, no de donde esté el cabezal.
5. Si el diseño cambia mientras la pantalla está abierta, un aviso ofrece **Actualizar**. **Volver al diseño** la cierra.

Es **solo para mirar**: no hay ningún botón para iniciar, enmarcar ni enviar. La computadora le da a la tablet el perfil de la máquina **sin puerto, dirección de red, macros ni posiciones guardadas**.

## Límites conocidos

- **Sin cifrar** (si desmarcas HTTPS): úsalo solo en redes de confianza. Con HTTPS hay que **instalar el certificado una vez en cada tablet**, y los nombres de los menús de iPad y Android pueden variar.
- **Falta probarlo con tablets y lápices reales** (iPad con Apple Pencil, tablet Samsung con S Pen, Surface): hasta ahora se probó con un navegador a tamaño de tablet. Ningún simulador da presión ni hover.
- **Una sola pestaña por conexión** (la que estaba activa en la computadora) y **un editor a la vez**; editar varias tablets a la vez no está previsto por ahora.
- Las imágenes del disco se ven como un marcador, y no hay nodos, ni deformar, ni booleanas en la barra de la tablet (varias opciones sí salen con la pulsación larga).

---

Siguiente: [Vista previa y orden de corte](07-vista-previa.md)
