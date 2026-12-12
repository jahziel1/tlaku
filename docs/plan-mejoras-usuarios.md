# Plan de mejoras pedidas por usuarios

Fecha del análisis: 2026-10-14. Documento de planificación; **no cambia código** ni cuenta en los totales de
[cobertura](spec/cobertura/README.md). Cubre las 13 mejoras aprobadas (la 9, varias máquinas a la vez, quedó
fuera por decisión del usuario).

## 0. Cómo leer este documento

**Estado** (por mejora): *Hecho* (existe completo, no se agenda), *Parcial* (existe y falta algo concreto),
*No existe* (hay piezas reutilizables pero no la función).

**Esfuerzo**: S = hasta una semana de trabajo de un agente o persona; M = de una a tres semanas;
L = más de tres semanas o varias olas. Son estimaciones gruesas, no compromisos.

**Demanda**: se midió en dos fuentes públicas de LightBurn, con los números tal como estaban el 2026-10-14:

- **Tablero de peticiones oficial** (`lightburn.fider.io`, con votos reales; cada usuario vota una vez). Se
  consultó su API pública de solo lectura.
- **Foro** (`forum.lightburnsoftware.com`, Discourse): vistas, "me gusta" y respuestas de cada hilo.

**Límite honesto de la evidencia:** Reddit (r/lasercutting, r/lightburn) **no se pudo consultar**: la
herramienta de búsqueda rechaza `reddit.com`, y el acceso directo devuelve una página de bloqueo o error 429.
Los grupos de Facebook tampoco son accesibles. Por eso **no hay ninguna cita de Reddit ni de grupos** en este
documento; donde digo "demanda" me refiero solo al tablero oficial y al foro. Los votos del tablero son de
usuarios de LightBurn (de pago), no una encuesta de usuarios de Tlaku.

**Contexto competitivo (lo que LightBurn ya hizo, para no pedir lo que ya no diferencia):**

- LightBurn 2.1 (2026-05): *Quick Nest* (nesting por cajas rectangulares), historial de deshacer con ventana,
  generador de círculos tangentes, cámaras de red y **Cuttle integrado** (plantillas web de pago, tercero)
  — <https://forum.lightburnsoftware.com/t/lightburn-2-1-quick-nest-enhanced-camera-support-undo-history-and-more/189743>.
- LightBurn 2.2 en acceso anticipado (2026-09): *True Nest* por contorno real (**solo Pro**, de pago), *Multi
  Page Projects* (páginas dentro de un proyecto), importación de modelos 3D y una **API REST local**
  — <https://forum.lightburnsoftware.com/t/lightburn-2-2-00-early-access-true-nesting-center-line-trace-multi-page-projects-more/192504>.
- LightBurn **no tiene** (confirmado por su propio personal en 2023, sigue en el tablero): cola de trabajos,
  generador de bisagras, de cajas ni de engranajes, calculadora de costos, scripts internos ni historial de
  trabajos.

## 1. Pestañas / varios diseños en una ventana

> **Actualización (2026-10): hecho.** Las pestañas reales dentro de una ventana ya existen (fila D19 de
> [diseno.md](spec/cobertura/diseno.md), manual [03f](manual/03f-pestanas-de-documentos.md), mapa en
> [mapa.md](mapa.md)). Se eligió el «cajón por pestaña» de (c): los slices vivos son los de la pestaña activa y
> las inactivas son una foto que se intercambia; las operaciones asíncronas se fijan a su pestaña (`pinTab` /
> `runInTab`); el historial de las inactivas se acota (30 pasos, ~200 mil puntos) y se midió con un documento
> grande; la recuperación es una copia por pestaña; el trabajo en curso lleva su pestaña de origen. Lo de (b) que
> sigue pendiente: «Mostrar en la carpeta» y un menú «Ventana». **Arrastrar objetos de un documento a otro quedó
> hecho (2026-12):** se arrastra la selección del lienzo hasta una pestaña (copia; con Mayús, mueve), o con el menú de la
> pestaña / «Copiar la selección a la pestaña…» (accesible, por teclado); un solo paso de deshacer en el destino
> (`sendObjectsToTab`, `features/tabs/transfer.ts`; manual [03f](manual/03f-pestanas-de-documentos.md)). El texto de abajo es la evaluación original.

**(a) Estado: Parcial.** Existe «Nueva ventana» (`Ctrl/Cmd+Mayús+N`): fila D19 de
[diseno.md](spec/cobertura/diseno.md) (Hecho, probada con ventanas reales en `npm run smoke:tauri`). Cada
ventana es una interfaz web aparte con documento, historial y selección propios; comparten la máquina (el
estado vive en `AppState`), las preferencias (`preferences.json` más el evento `storage`) y la recuperación
(`autosave.rs`, `LiveCopies`: cada copia pertenece a una ventana). Código: `src-tauri/src/window.rs`
(`new_window`, etiqueta `doc-N`, capacidad `doc-*`), `features/shell/templates.ts`, `commands/definitions/designAdvanced.ts`.

**(b) Qué falta.** No hay barra de pestañas, ni lista de documentos abiertos, ni menú «Ventana», ni forma de
arrastrar objetos de un documento a otro (hoy sí se puede: ver la actualización de arriba; antes quedaba copiar y pegar SVG, D16). Con dos ventanas el usuario las
gestiona con el administrador del sistema operativo. Límite documentado en D19: el registro de copias vivas es
de un proceso, y dos instancias de la app no se ven.

**(c) Viabilidad.**

- *Pestañas verdaderas dentro de una ventana* exigen que el estado del documento deje de ser un único
  `useStore` (`store/document.ts` guarda `doc`, `past`, `future`; `selection.ts`, `view.ts`, `preview.ts` son
  rebanadas globales). Camino realista: un "cajón" por pestaña (documento, historial, selección, vista, ruta
  del archivo, marca de cambios) que se intercambia al cambiar de pestaña, con el motor sin cambios (el
  documento ya viaja en cada llamada). El historial guarda documentos completos (`HISTORY_POINT_BUDGET`), así
  que N pestañas multiplican la memoria: hay que repartir el presupuesto entre pestañas.
- Lo que hay que atar: un trabajo en curso debe seguir ligado a su pestaña (el registro de trabajos y la vista
  en vivo guardan el documento de origen); la recuperación automática pasa de "por ventana" a "por pestaña";
  los comandos de automatización UDP (`LOAD`) y del celular apuntan a la pestaña activa.
- *Alternativa barata:* una barra de "documentos abiertos" que lista y enfoca las ventanas `doc-N` (sin
  pestañas reales). Tauri 2 ofrece `tabbing_identifier` solo en macOS; en Windows y Linux (WebKitGTK) no hay
  pestañas nativas de ventana.
- *Coordinación:* otro agente está editando la vista en vivo (`features/live/`) y el shell; las pestañas tocan
  ambos, así que conviene agendarlas cuando ese trabajo esté integrado.
- Rendimiento: cada ventana web adicional es un WebView más con su propio proceso y memoria (no medido
  aquí); las pestañas en un solo WebView evitan ese costo.

**(d) Demanda: alta.** Tablero: «Window tabs» 33 votos (2025) <https://lightburn.fider.io/posts/4118/window-tabs>;
«Project Tabs» 24 votos (2019) <https://lightburn.fider.io/posts/639/project-tabs>; «abrir varios archivos o
pestañas» con estado *started* (2026-08) <https://lightburn.fider.io/posts/5027/i-would-like-to-be-able-to-open-multiple-files-or-tabs-simultaneously-currently>.
Foro: «Two or more windows» 8 486 vistas <https://forum.lightburnsoftware.com/t/two-or-more-windows/9774>.
LightBurn respondió con *Pages* dentro de un proyecto, no con pestañas de archivos distintos.

**(e) Esfuerzo:** L para pestañas reales (decidido); S para la barra de documentos sobre las ventanas.

**(f) Cómo se prueba sin hardware.** Pruebas de vitest sobre el cajón (cambiar de pestaña conserva
documento, historial, selección y cambios sin guardar); jsdom con axe para la barra de pestañas (accesibilidad
con teclado); `smoke:tauri` para el caso de varias ventanas; prueba de memoria con `canvas-stress.mjs` con
varias pestañas; con la máquina virtual `virtual:falcon2` se comprueba que un trabajo de la pestaña A no se
mezcla con la B.

---

## 2. Generadores de piezas (cajas, bisagras, engranajes, bandejas, uniones)

**(a) Estado: fases 2a+2b+2c+2d implementadas (Ola B, fase 1): caja con divisores y patas (también con pestañas), bandeja y cajón con divisores y guías, bisagras, engranajes con corrección de perfil, uniones sueltas y caja redondeada; falta validar con material real.** Hecho en `crates/tlaku-parts`
(geometría) y `apps/desktop/src/features/parts/` (diálogo «Herramientas > Generadores de piezas…», vista previa en vivo,
Insertar y Regenerar; manual [03g](manual/03g-generadores-de-piezas.md), mapa en [mapa.md](mapa.md)):

- **Caja con dientes:** cerrada, abierta y con tapa deslizante; medidas exteriores o interiores; ancho de diente que se
  ajusta a un número impar de celdas iguales (simétrico en cada arista); holgura de encaje (ranura − diente) aparte del
  kerf; rótulos grabados en la cara exterior. El encaje se prueba en 3D (cada punto de las losas de los paneles lo tiene
  exactamente un panel; dientes alternados, profundidad = grosor).
- **Divisores de la caja (hecho):** `dividers_x` y `dividers_y` láminas con compartimentos iguales o de anchos propios
  (`divider_widths_*`, texto libre), pestañas en ranuras de paredes, base y tapa (repartidas con el mismo reparto de dientes,
  con holgura `fit_mm`) o sueltos con juego propio, y cruces de media madera complementarios (cada uno pierde media altura
  exacta). La prueba volumétrica de la caja se amplió: con holgura 0 cada punto de una losa de panel o de divisor tiene
  exactamente una pieza (las pestañas llenan sus ranuras, los cruces se complementan) y con holgura nunca hay dos.
- **Zócalo y patas (hecho, versión sencilla):** pila de capas planas del grosor del material que se pegan bajo la base
  (marco retranqueado o cuatro cuadrados); no cambia las uniones de la caja. **Patas con pestañas en ranuras (hecho):**
  `feet = tabbed_legs`, cuatro láminas del grosor del material y la altura pedida con pestañas arriba (celdas impares del
  reparto de dientes, como los divisores) que entran en ranuras de la base, a dos grosores del borde y a un grosor de las
  muescas de los dientes; las ranuras miden la pestaña más `fit_mm`. Probado en 3D: con holgura 0 cada punto de la losa de la
  base que toca una pestaña tiene exactamente una pieza, con holgura nunca dos; choque con ranuras de divisores, caja chica y
  retranqueo, con error en el campo. Pendiente: arcos recortados en las paredes.
- **Bandeja y cajón (hecho):** generador `tray` sobre la caja abierta de dientes, con asas (muesca redondeada o ojal en dos
  lados), cajón con frente grande pegado que tapa el hueco y caja exterior abierta por el frente con el juego pedido.
  **Divisores dentro de la bandeja y del cajón (hecho):** los mismos de la caja (número a lo ancho y a lo fondo, anchos
  propios, pestañas en ranuras o sueltos, cruces de media madera); si el hueco del asa pisa una ranura de divisor, error en el
  campo del asa. **Guías del cajón (hecho, sin probar en material real):** `guides = rails`, con caja exterior: dos correderas
  pegadas a los laterales del cajón que corren en un canal de dos rieles pegados a la caja exterior (canal = alto de la
  corredera + `guide_clearance_mm`, centrado a media altura); el interior de la caja se ensancha un grosor por lado y el
  aviso da las alturas de pegado. Probado: ensanche exacto, canal = corredera + juego con la corredera centrada, y el cajón
  sin cambios.
- **Bisagra flexible:** rectas escalonadas, onda, zigzag, **ladrillo** (cortes con remate en ⊓) y **rombo** (retícula
  con puentes en los vértices), en horizontal o vertical, con puentes, margen y esquinas redondeadas; pruebas de cortes
  dentro del área, sin cruces y con separación mínima entre cortes.
- **Caja redondeada:** base y tapa de esquinas de radio `R` y un solo lateral con bisagra flexible solo en los arcos,
  unido con dientes (número par de celdas a lo largo de la línea media del grosor; muescas de corona en las curvas)
  y cerrado con cola de milano o a tope. El largo de la tira es el perímetro de la línea media (`R - T/2`), no el del
  contorno exterior. Falta validarla en material real (radio mínimo de doblez por material y patrón).
- **Uniones sueltas:** cola de milano plana (ángulo, cuello, profundidad, número, holgura) y pestaña-ranura (ranuras
  pasantes con holgura) como piezas de ejemplo; complementariedad y holgura probadas.
- **Uniones en una arista del diseño:** `crates/tlaku-parts/src/edge_joints.rs` aplica dedos (mismo reparto `Cells` de
  las cajas, extremos a ras), cola de milano (mismo trapecio y holgura de `joints.rs`) o pestañas con ranuras pasantes
  a una **arista recta** de un contorno cerrado de un objeto que ya existe, y la contraparte a otra arista de la misma
  longitud (otro objeto o el mismo). Las curvas de las demás aristas se conservan; la holgura va solo en el lado
  hembra. Comando `apply_edge_joint` (`src-tauri/src/edit/edge_joints.rs`: hornea el `transform`, devuelve los objetos
  con el mismo id y los errores en `error`) y diálogo «Herramientas > Uniones en arista…» (aristas por número con su
  largo y lado, vista previa con las aristas resaltadas, un solo paso de deshacer; manual
  [03g](manual/03g-generadores-de-piezas.md#uniones-en-la-arista-de-un-objeto-tuyo)). Probado: macho y hembra
  rellenan el mismo espacio sin traslape con holgura 0 y dejan `fit/2` de aire por lado con holgura; errores de arista
  curva o corta, contorno abierto, dientes que no caben, ranuras fuera del objeto, cruces y longitudes distintas. Se
  prueba en el mock y en el motor; **no se ha cortado en material real**. Pendiente: resaltar la arista sobre el
  lienzo (hoy va en la vista previa del diálogo y por número), elegir la arista con un clic, y el modo de dientes
  «caja» con las esquinas dentadas (hoy los extremos quedan a ras y la unión es de un solo plano).
- **Pieza de prueba de encaje:** placa de 13 ranuras (grosor o diente ± pasos de 0,05 mm, valores grabados) y un macho.
- **Engranajes (2c):** `crates/tlaku-parts/src/gears/` (`involute.rs` = perfil, `mod.rs` = parámetros y piezas). Engranaje recto
  de evolvente por módulo o paso diametral (14,5°/20°/25°), holgura de cabeza, juego (adelgaza cada diente `b/2`: el par
  conserva la distancia entre centros `m(z1+z2)/2`), pie con filete (tangente y sin invadir la holgura del conjugado) o
  simple, agujero redondo/con chavetero/en D y aligeramiento (agujeros o radios). Un engranaje, par, piñón con corona
  (hueco = perfil exterior con cabeza y pie intercambiados), cremallera y piñón con cremallera, engranando en un solo
  objeto o por separado. Avisos: socavado con `z < 2/sin²α` (sugiere el mínimo), punta fina, relación de contacto < 1,2,
  corona con < 8 dientes más. Pruebas: medidas nominales, puntos contra la evolvente en cartesianas, flecha ≤ tolerancia,
  simetría, sin autointersección (3 ángulos, con y sin filete y juego), el par/corona/cremallera no se traslapan en 13
  posiciones del giro y el juego es exacto (`r·δ = b/2` por lado). Sin simular el tallado: por debajo del círculo base el
  flanco sigue radial. **Corrección de perfil (desplazamiento, hecho):** `shift_mode` ninguna / automática / manual con
  `profile_shift` y `profile_shift2` (`x` de cada engranaje de un par); fórmulas de libro de texto con cremallera desplazada
  `x·m` (espesor `π·m/2 + 2·x·m·tan α`, cabeza `r + m(1 + x − Δy)`, fondo `r − m(1 − x) − c`; sin socavado con
  `x ≥ 1 − z·sin²α/2`; en un par `inv α' = inv α + 2(x1+x2)/(z1+z2)·tan α`, `a' = a·cos α/cos α'` y recorte de cabeza `Δy`;
  el aviso de socavado nombra el `x` mínimo y desaparece con el automático). No aplica a la corona ni a la cremallera sola. **Engranajes muy chicos (6 a 8 dientes, hecho):** con `shift_mode` automático, si el espesor de la cabeza `s_a = d_a·(s/d + inv α − inv α_a)` queda bajo `0,25·m`, se acorta el radio de cabeza (búsqueda por bisección sobre el flanco) hasta ese mínimo; avisa cuánto se acortó y cómo baja la relación de contacto (del par o del piñón con cremallera), y si queda bajo 1 es error. Distancia entre centros y juego no cambian. Con manual o ninguna, el error de punta se conserva y sugiere la automática. Falta cortarlo en material real.
  Probado: `x` mínimo contra la fórmula, espesor y radios exactos, flanco sobre la misma evolvente, distancia entre centros
  por Newton aparte, sin traslape en 13 giros y juego exacto con desplazamientos (incluidos los de suma cero y no), la
  relación de contacto con el ángulo de funcionamiento, y el piñón con cremallera sin choque con el mínimo. Límite: con 6 a 8
  dientes el diente acaba en punta aun con el mínimo (error; falta acortar la cabeza). Pendiente: dientes helicoidales
  y validar con corte real (holgura en madera de 3 mm).
- **Kerf:** la geometría es nominal y el kerf lo compensa la capa (`LayerSettings.kerf`, C12); el diálogo avisa que hay
  que activarlo para que las uniones encajen.
- **Registro en el documento:** `Document.generators` (grupo, generador, parámetros JSON, capas), retrocompatible.
- **Falta validar con la Falcon2:** cortar la pieza de prueba y una caja chica en madera de 3 mm; hasta entonces los
  números de holgura son un punto de partida, no un resultado medido.

Estado anterior: no existía. Lo más cercano era: 5 SVG fijos de paneles de caja con encastre en la biblioteca de arte
(`features/art/svg/cajas-*.svg`, D47; no son paramétricos). Hay piezas reutilizables:

- Kerf por capa (C12): `crates/tlaku-geom/src/kerf.rs` (`kerf_compensate`, convención explícita de signo).
- Ajustar ranuras al grosor del material (D71): `tlaku-geom/src/slots.rs`.
- Puentes (D45) y formas paramétricas guardadas en el documento: `ShapeParams` en `tlaku-doc/src/cut.rs`
  (rectángulo, elipse, polígono, estrella) con el patrón de «Propiedades de forma» (D35): los parámetros viven
  en `DesignObject.shape` y se pierden solo si se editan los nodos.
- Prueba de materiales (C55) y de intervalo (C56): base para una pieza de prueba de encaje.

**(b) Qué falta.** Un crate de geometría (`tlaku-parts`, nombre propuesto) y un diálogo por generador:

1. **Cajas con dientes (finger joints):** medidas interiores o exteriores, grosor, ancho de diente objetivo,
   tapa abierta o cerrada, tapa de levantar, divisores con media ranura, patas; salida: un objeto por panel,
   en un grupo, más la opción de acomodarlos con el nesting existente.
2. **Bisagras flexibles (living hinge):** patrones recta escalonada, ladrillo/«lattice», rombo, onda;
   parámetros: ancho y alto de la zona, largo y separación de los cortes, escalonado, esquinas.
3. **Engranajes involutos:** módulo (o paso diametral), número de dientes, ángulo de presión, holgura
   (backlash), agujero y chavetero; aviso por socavado cuando hay pocos dientes; pares con distancia entre centros.
4. **Bandejas y cajones:** variante de 1 con lados bajos, esquinas con dientes y fondo.
5. **Cola de milano y pestañas/ranuras (tabs & slots) generales:** uniones planas entre dos bordes
   cualesquiera, con holgura de ajuste.

**Regla de diseño para que sean "objetos editables":** cada pieza sale como un `DesignObject` vectorial normal
(nodos editables, capa, grupo) y los parámetros se guardan en un registro de generador en el documento
(mismo patrón que `ShapeParams`), con «Regenerar» que reemplaza el grupo. Si el usuario edita nodos, el vínculo
se rompe (como ya pasa con el rectángulo). Los textos de la interfaz van en `es` y `en`; los parámetros en mm.

**Kerf y encaje.** No duplicar la compensación: el generador entrega la geometría **nominal** (dientes del
grosor exacto) y un parámetro **«holgura de encaje»** que ensancha o estrecha solo las ranuras (positivo =
más flojo). El kerf del láser lo compensa la capa con el offset de kerf que ya existe (C12), que trata los
contornos exteriores y los agujeros con la regla par-impar; el generador debe avisar «deja la holgura en 0 si
ya usas kerf de capa, o usa uno solo». Se agrega una **pieza de prueba de encaje** (varios pares de diente y
ranura con holguras de −0,10 a +0,10 mm), igual que la prueba de materiales, para que el usuario elija su valor
en su propio material. Se avisa si el grosor pedido difiere del grosor de la receta de material elegida.

### 2.1 Proyectos revisados (licencia leída en el archivo del repositorio)

Política: copiar solo MIT, Apache-2.0, BSD, ISC o Zlib con crédito en `THIRD_PARTY.md`; GPL/LGPL/AGPL solo se
lee; propietarios solo como referencia de funciones.

| Proyecto | Licencia (verificada) | Qué es | Veredicto |
|---|---|---|---|
| [boxes.py](https://github.com/florianfesti/boxes) (florianfesti; el sitio festi.info es una instancia alojada de este mismo código) | **GPL-3.0**: `LICENSE.txt` y encabezado de `boxes/edges.py` ("version 3 ... or any later") | Python; el generador más completo (cajas, bisagras flexibles, cientos de piezas) | Solo lectura. No copiar ni traducir línea por línea |
| [TabbedBoxMaker](https://github.com/paulh-rnd/TabbedBoxMaker) | **GPL-2.0** (`LICENSE`) | Extensión de Inkscape; el origen de la mayoría de los "box makers" | Solo lectura |
| [buxtronix/living-hinge](https://github.com/buxtronix/living-hinge) | **GPL-3.0** (`LICENSE`) | Extensión de Inkscape de bisagras | Solo lectura |
| Living Hinge Creator (drphonon, inkscape.org) | GPLv3 según su ficha pública (no se leyó repositorio) | Extensión de Inkscape | Solo lectura |
| [bmsleight/lasercut](https://github.com/bmsleight/lasercut) (OpenSCAD) | **BSD-2-Clause** (`LICENSE`) | Módulo de OpenSCAD: piezas 2D con dientes que también generan el modelo 3D | Se podría adaptar con crédito, pero es código OpenSCAD pensado para 3D: aporta poco a un generador 2D |
| [wcchun1234/CutCase](https://github.com/wcchun1234/CutCase) | **MIT** (`LICENSE`, 2026, Sunny Wong) | Diseñador web de cajas con dientes, tapas y divisores; kerf y pieza de prueba de ajuste | Permitido, pero creado en 2026 con 0 estrellas y un solo autor: sin madurez ni garantías. Sirve como lista de casos (divisores, tapa de levantar) y de validaciones |
| [mylasertools-com/laser-joints](https://github.com/mylasertools-com/laser-joints) | **MIT** (`LICENSE`) | TypeScript: uniones, dientes con llave, cola de milano | Igual: 2 estrellas, de 2026 |
| [hermes98761234/laser-cut-box-generator](https://github.com/hermes98761234/laser-cut-box-generator) | **MIT** (`LICENSE`) | TypeScript: cajas y bisagras con compensación de kerf | Igual: 0 estrellas, de 2026-10 |
| [gearforge](https://github.com/1400130-collab/gearforge), [Gear-Gen](https://github.com/CodiPixelPL/Gear-Gen) | **MIT** (`LICENSE`) | Engranajes involutos a SVG/DXF (JS y Python) | Igual: 1-2 estrellas |
| crate [`for_the_love_of_gears`](https://crates.io/crates/for_the_love_of_gears) | MIT (metadatos de crates.io y GitHub; el archivo `LICENSE` de la rama principal respondió 404) | Geometría de dientes involutos en Rust, 65 descargas | Demasiado nueva; no vale una dependencia para ~150 líneas de matemática |
| crate `boxcut` | licencia "non-standard" en crates.io | SVG de cajas de cartón | No usar |
| MakerCase, Cuttle, Atomm (generador de bisagras web) | Propietarios o servicios web | — | Solo referencia de funciones (Cuttle está integrado en LightBurn 2.1) |
| jscad-gears | MIT (aviso en su código) | Engranajes para JSCAD (modelos 3D) | No aplica: no es 2D |

No existe una biblioteca permisiva **madura** (años de uso, varios mantenedores) para ninguno de los tres
generadores; las MIT que hay son de 2026, de un solo autor y con casi cero uso.

### 2.2 Recomendación concreta

**Implementación propia en Rust (crate nuevo `tlaku-parts`, MIT), con los proyectos GPL usados solo como
lectura de parámetros y casos límite**, y los MIT recientes (CutCase, laser-joints, gearforge) como contraste
de resultados, sin copiar código. Razones:

1. La geometría es conocida y corta: el involuto es una fórmula de libro (círculo base `rb = r·cos α`, curva
   `inv(θ)`; unas 150 líneas con raíz y socavado); los dientes de una caja son segmentos alternados con
   complemento A/B; los patrones de bisagra son rejillas de ranuras. Las ideas y las fórmulas no tienen
   derechos; el código sí.
2. Copiar de boxes.py (GPL-3) contaminaría el proyecto MIT. Leerlo para saber qué parámetros ofrece (muescas
   en esquinas, divisores, "burn") está permitido y es lo que la política prevé.
3. Las MIT de 2026 se pueden copiar con crédito, pero su calidad es incierta (sin uso real, sin pruebas
   conocidas, probablemente hechas con asistentes). Importar su código nos haría responsables de errores
   ajenos sin ahorrar trabajo; el contraste con ellas sí vale como prueba cruzada.
4. Resultado nativo: salida directa en `BezPath` o polilíneas de `tlaku-core`, con las pruebas del propio
   motor (booleanas de `tlaku-geom`) y objetos editables en el documento; una dependencia en JS no daría esto.
5. Si en el futuro se copia algo MIT, queda registrado en `THIRD_PARTY.md` con crédito.

### 2.3 Viabilidad y riesgos

- Computacional: trivial; todo son decenas de contornos. Riesgo real: **geometría que no encaja** por
  redondeo, esquinas en diente-contra-diente y la regla "número impar de segmentos"; por eso las pruebas con
  invariantes (abajo) y la pieza de prueba de encaje.
- Socavado en engranajes con menos de unos 17 dientes (ángulo 20°): avisar y ofrecer corrección por
  desplazamiento del perfil.
- Bisagras: el material falla si los cortes quedan muy juntos o llegan al borde; validar márgenes mínimos y
  avisar. La flexión real depende del material (no se promete un radio).
- Plataformas/WebView: ninguna limitación; el cálculo corre en el motor y no toca el WebView.

**(d) Demanda: alta.** Bisagras: «Living Hinge Creation» **83 votos** (2018, abierto)
<https://lightburn.fider.io/posts/105/living-hinge-creation>. Cajas: foro «Tabbed Box Maker Plugin» 9 484 vistas
<https://forum.lightburnsoftware.com/t/tabbed-box-maker-plugin/2848>, «Finger Joint Box» 3 559 vistas
<https://forum.lightburnsoftware.com/t/finger-joint-box/13492>, tablero «boxes.py integration» 14 votos
<https://lightburn.fider.io/posts/2072/boxes-py-integration> y «Box Generator» 8 votos
<https://lightburn.fider.io/posts/5137/box-generator>. Engranajes: «Gear Generator» 4 votos
<https://lightburn.fider.io/posts/3712/gear-generator> y foro «Making kinetic gear sets…» 3 108 vistas
<https://forum.lightburnsoftware.com/t/making-kinetic-gear-sets-is-loads-of-fun-gears-spur-planetary-design-apps-that-export-to-svg-or-dxf-drawings/109789>.
Dovetail y tabs/slots generales: sin evidencia propia (solo «Joint design», 10 votos
<https://lightburn.fider.io/posts/1221/joint-design>). LightBurn los resolvió, de momento, enviando al usuario
a Cuttle (de pago).

**(e) Esfuerzo:** L en total, por fases: 2a cajas con dientes + pieza de prueba de encaje (M), 2b bisagras
(S-M), 2c engranajes (S-M), 2d bandejas, cola de milano y uniones generales (S-M).

**(f) Cómo se prueba sin hardware.** Invariantes en pruebas de Rust: (1) los dos bordes que se unen son
complementarios (la intersección de las áreas de pieza A y pieza B es 0 y su unión cubre el lado completo);
(2) tras aplicar `kerf_compensate`, la ranura mide grosor + holgura ± tolerancia; (3) cada panel es un contorno
cerrado sin autointersecciones y cabe en el área pedida; (4) engranajes: dos del mismo módulo engranan con la
distancia entre centros esperada y el radio base cumple `rb = r·cos α`; (5) archivos dorados de SVG por
caso; (6) el resultado entra al preflight de la máquina virtual `virtual:falcon2` y da un tiempo estimado
plausible. **Con la Falcon2 Pro (la única máquina real):** cortar la pieza de prueba de encaje en madera de 3 mm
y una caja pequeña; ese es el único modo de validar los números de holgura.

---

## 3. Calculadora de costos / precio por pieza

**(a) Estado: implementada (Ola A)** en `apps/desktop/src/features/costs/` (diálogo «Costos y precio», manual `07c-costos-y-precio.md`); lo que sigue es el análisis previo. La cotización imprimible para el cliente ya está (botón «Cotización…» del diálogo: datos del taller opcionales, pieza, cantidad, precio unitario y total, validez, notas y miniatura; sin desglose interno salvo que se elija; se imprime o guarda como PDF con el diálogo del sistema). Falta comparar el factor de calibración con trabajos reales de la Falcon2. Antes: no existía; búsqueda en `apps/desktop/src` y `i18n/es`: no había costos, precios ni tarifas. Sí hay
los insumos: tiempo estimado total y por capa (`JobPreview.total_s`, `PreviewLayer.seconds`), tiempo con láser
encendido (se obtiene de `moves` y `move_times`: kind=1 con potencia mayor que 0), área de las piezas y la
cama, grosor y receta del material (biblioteca `.tlakumat`), cantidad de copias (arreglos, tiling, texto
variable) y los tiempos reales del registro de trabajos (ver mejora 4).

**(b) Qué falta.**

- Parámetros guardados (por perfil de máquina y por material): precio de la hoja y su tamaño (o precio por cm²),
  tarifa de la máquina por hora, consumo eléctrico de la máquina en W y precio del kWh, **desgaste** (costo del
  tubo o diodo ÷ horas de vida, aplicado solo al tiempo con láser encendido), mano de obra y preparación
  (diseño, ajuste, acabado, empaque), comisión de plataforma, impuesto y **margen** (% sobre costo o sobre
  precio).
- Material por **área usada** (suma de las piezas ÷ aprovechamiento del acomodo) o por **hoja completa**
  (cuántas hojas caben según el nesting).
- Cantidad: costo fijo (preparación) repartido entre las unidades y precio por unidad con descuento.
- Salida: desglose en pantalla, copia a texto, CSV y cotización imprimible; la fórmula visible, para que el
  usuario la ajuste (un vendedor quiere ver de dónde sale el número).
- Calibración con el historial: el estimador subestima ("falta calibrar con tiempos reales", C58;
  `ideas-mejoras.md` menciona 1,5x a 2x en imágenes). La calculadora debe mostrar un factor de corrección por
  máquina, calculado de `actualS ÷ estimatedS` del registro, y avisar «tiempo estimado sin calibrar».

**(c) Viabilidad.** Alta y barata: aritmética sobre datos que ya se calculan. Riesgos: (1) la precisión del
tiempo (por eso la calibración), (2) no prometer precios: es una herramienta de apoyo, con redondeos y
monedas configurables (formato de números con `Intl`, ya en `lib/platform.ts`); (3) el aprovechamiento solo es
real si se acomodó; sin acomodo, usar el área de la caja envolvente y decirlo. Sin dependencias externas ni
limitaciones de plataforma.

**(d) Demanda: media-alta.** Tablero: «Automatic cost calculation» 30 votos
<https://lightburn.fider.io/posts/768/automatic-cost-calculation>; «Add Simple Cost Estimator to Preview Window»
27 votos <https://lightburn.fider.io/posts/510/add-simple-cost-estimator-to-preview-window>. Foro: «Any experience
with laser cost estimation software?» (801 vistas; los vendedores usan hojas de cálculo propias)
<https://forum.lightburnsoftware.com/t/any-experience-with-laser-cost-estimation-software/24437>.

**(e) Esfuerzo:** S (calculadora con tarifas y desglose), M con precios por material, cotización exportable y
calibración con el registro.

**(f) Cómo se prueba.** Pruebas unitarias con entradas conocidas (casos a mano: una hoja, tiempo fijo, margen
del 30 %); pruebas con diseños del corpus y la máquina virtual para el tiempo; propiedad: el precio crece de
forma monótona con tiempo, área, margen y cantidad. **Con la Falcon2:** comparar el tiempo estimado con el real
de 3 o 4 trabajos para fijar el factor de calibración (el historial lo anota).

---

## 4. Cola de trabajos e historial de trabajos

**Actualización (ola C, 2026-10-15): hecho en lo principal.** El historial pasó a un archivo JSONL de la carpeta de datos
con los ajustes, el material, la miniatura y las notas de cada trabajo, filtros, «Repetir con estos ajustes» y CSV; y
la cola guiada existe (`features/queue`). Lo que sigue en (a) a (c) es el análisis previo; el diseño final y lo que
quedó fuera están en «Estado actual» al final de esta sección.

**(a) Estado: Parcial (historial) y No existe (cola).**

- **Historial:** «Registro de trabajos» (M51, Ayuda > Registro de trabajos…): `features/help/jobLog.ts` +
  `JobLogDialog.tsx`; hasta 200 entradas con fecha, máquina, documento, tiempo estimado y real, resultado y
  mensaje, y marca de interrupción con punto de control para continuar. Vive en `localStorage` (`tlaku.jobLog`).
- **Repetir:** «Repetir con el alimentador» (M47, Parcial): `features/feeder/repeat.ts` y `jobFlow.ts` repiten
  el **mismo** trabajo de 2 a 99 veces con avance del material entre vueltas, solo para máquinas tipo GRBL.
  El tiling (M39) envía tramos en serie y los retoma tras un cierre. Continuar un trabajo interrumpido existe
  (punto de control en `interrupted-job/`).
- **Cola con varios archivos:** no existe.

**(b) Qué falta.**

- *Historial:* no guarda **los ajustes usados** (capas, velocidad, potencia, pasadas, receta de material), ni
  el tamaño, ni el número de copias; no se puede filtrar, buscar, exportar a CSV ni abrir el proyecto desde la
  fila. Está en `localStorage` del WebView (no sobrevive igual que `preferences.json`, que sí está en la
  carpeta de configuración) y no se comparte con el celular ni con los respaldos. Debe pasar a un archivo
  en la carpeta de datos con escritura atómica (`write_atomic`) y límite razonable.
- *Cola:* lista ordenada de elementos (archivo `.tlaku`, máquina, receta de material, copias); cada elemento se
  calcula con su propio preflight; **pausa programada entre elementos** para cambiar el material, con
  confirmación («Material cambiado, iniciar») y reencuadre opcional; estado visible; reordenar, saltar,
  quitar; retomar la cola tras un cierre (hecho: ver «Estado actual»).
- **Seguridad (innegociable):** la cola **nunca arranca sola un elemento que cambia de material o de archivo**;
  cada inicio pasa por el diálogo de inicio y la lista de comprobación (M53). El avance automático solo se
  permite para repeticiones del mismo trabajo con el mismo material (como `repeat.ts`, cuya primera vuelta sí
  se confirma). Un láser desatendido es un riesgo de incendio; esta decisión reduce la "cola" a una cola
  guiada, no a un modo desatendido.

**(c) Viabilidad.** La orquestación es de interfaz (como `repeat.ts`: `watchJobEnd`, `waitIdle`) sobre una
máquina que ya admite un trabajo a la vez. Dependencias: poder cargar y calcular un documento que no es el
abierto (el documento viaja en cada llamada al motor, así que es posible) y, si hay pestañas, definir de
qué pestaña sale cada elemento. La cola vive en la sesión; solo su definición se guarda en un archivo.

**(d) Demanda: media (historial alta).** «A history of jobs» **71 votos** (2018)
<https://lightburn.fider.io/posts/181/a-history-of-jobs>; «Put job in queue» 7 votos
<https://lightburn.fider.io/posts/691/put-job-in-queue>; foro «Job Queues, Multiple Pages, & Automation»: el
personal responde que LightBurn no tiene cola
<https://forum.lightburnsoftware.com/t/job-queues-multiple-pages-automation/99152>. El pedido de cola es pequeño
(1 a 7 votos en tres publicaciones); el de historial, grande.

**(e) Esfuerzo:** historial enriquecido S-M; cola guiada M.

**Estado actual (ola C, 2026-10-15).**

- *Historial (hecho):* `src-tauri/src/job_history.rs` (JSONL `job-history.jsonl` en `app_data_dir`, escritura atómica,
  rotación por tope, líneas dañadas aparte, comandos `job_history_*`) y `features/help/jobLog*.ts`. Guarda fecha, máquina,
  documento y ruta, pestaña de origen, estimado y real, resultado (terminado, cancelado, con error, interrumpido o en curso:
  el trabajo se guarda al empezar y la app lo marca interrumpido si se cerró a mitad), capas con velocidad, potencia,
  pasadas, modo e intervalo (y ángulo, bidireccional, aire, ancho de corte), material reconocido en la biblioteca, área,
  longitud de corte, miniatura SVG y notas. Tope configurable (`jobHistoryMax`, 1000 por omisión) y migración del
  `localStorage` viejo. La calculadora de costos sigue calibrándose con él. **Fuera:** compartirlo con el celular o con los
  respaldos `.tlakubundle`, y el número de copias del alimentador (el trabajo de «Repetir con el alimentador» se anota como
  uno por cada envío).
- *Repetir con estos ajustes (hecho):* abre el documento (o ofrece la pestaña activa si ya no existe), muestra qué ajustes
  de las capas cambian, aplica con un paso de deshacer tras confirmar y **nunca envía nada**.
- *Cola guiada (hecha):* lista de pestañas abiertas o archivos `.tlaku` con copias y un aviso por paso; **siempre se detiene
  entre trabajos** (también entre copias del mismo documento) y pide confirmar material o pieza, área despejada y la lista de
  comprobación configurada, con encuadre opcional; confirmar abre el diálogo de inicio normal (preflight y lista de
  comprobación incluidos), así que la cola no tiene ningún camino que envíe por sí sola. Un trabajo fallido o cancelado
  detiene la cola. Reordenar, saltar, quitar, pausar, progreso total y estimado. El celular la ve (tarjeta de solo lectura) y
  confirma el siguiente solo con las reglas de «iniciar» (checklist en el teléfono con una casilla extra de material, encuadre
  en la PC y documento de la pestaña activa); si no, solo desde la PC. La vista en vivo muestra el paso. La definición y el
  avance se recuerdan (solo archivos; una pestaña sin guardar no se puede reabrir). **Retomar tras un cierre: hecho.** Si la cola
  quedó a medias (alguna copia hecha o un trabajo en la máquina), al abrir se ofrece **Retomar donde iba** / **Más tarde** /
  **Empezar de nuevo** / **Descartar**; los archivos que ya no existen se saltan y los que cambiaron (huella del contenido) se
  avisan; la copia que estaba en la máquina al cerrar no cuenta como hecha. Retomar deja la cola en el paso, pidiendo la
  confirmación y el diálogo de inicio de siempre: nunca envía sola (`queueResume.ts`, `QueueResumeDialog.tsx`).
  **Fuera:** la receta de material por elemento y la máquina por elemento (todos
  usan la máquina y los ajustes de su documento), y avanzar automáticamente
  entre copias (descartado a propósito por seguridad; para eso está «Repetir con el alimentador»).

**(f) Cómo se prueba.** Vitest sobre el modelo de la cola con una máquina simulada; pruebas de la app con
`virtual:falcon2@5` y el reloj simulado de `tlaku-emu` (`clock.rs`): dos elementos, pausa, confirmación,
cancelación a media cola, error de uno que no arrastra al siguiente; prueba de que ningún camino inicia sin
confirmación. El historial se prueba con trabajos virtuales y migración desde `localStorage`.

---

## 5. Biblioteca de materiales de la comunidad

**(a) Estado: Hecho en lo técnico (Ola D, 2026-10-15); la firma del catálogo está implementada (2026-12-11) y falta que el autor cree la llave y la active (ver `docs/publicar.md`, «Firma del catálogo de materiales»); faltan aportes reales.** Existe la biblioteca de materiales (C54, `.tlakumat` versionado, prueba de materiales
C55) y unos 134 ajustes de fábrica con fuente y confianza (`crates/tlaku-doc/data/materials-default.json`).
Existe el **flujo de aportes sin servidor:** el formulario `.github/ISSUE_TEMPLATE/material_settings.yml`,
el flujo `community.yml` (comenta un resumen y el aviso de seguridad, sin escribir nada), el script
`scripts/community/issue-to-preset.mjs` (una persona convierte el issue en `community/materials/<n>.json`),
el validador `tlaku-doc/src/community.rs` (`cargo test -p tlaku-doc community`: campos, rangos, clase de
máquina contra vatios, licencia CC0) y `build.rs`, que **compila los aportes dentro de la app** con la
etiqueta «Comunidad (sin verificar)». Menú Ayuda > «Compartir ajustes de material…» abre el formulario ya
lleno (`features/help/githubForms.ts`), sin enviar nada solo.

**Hecho en la ola D (opción A del plan, sin servidor propio).**

- **Catálogo publicado:** `crates/tlaku-doc/src/community_catalog.rs` define el índice versionado
  (`schema` `tlaku.community-materials`, `version` 1, `entries` con material, grosor, rol y modo, `operation`
  calculada, máquina declarada y su clase/potencia, `machine_model` del catálogo de máquinas de Tlaku, ajustes,
  notas, alias, fecha, versión de Tlaku y `verified_by` con sus confirmaciones). El ejemplo
  `cargo run -p tlaku-doc --example community_catalog` lo compila desde `community/materials/` y lo usan
  `pages.yml` (publica `catalog/v1/index.json` en GitHub Pages) y `ci.yml` (lo valida en cada cambio).
- **Navegador en la app:** botón «Explorar la comunidad…» del panel Materiales (`features/materials/Community*`).
  Filtra por máquina (por omisión la activa con su modelo y su potencia; con la advertencia de que otra máquina o
  potencia es solo orientativo), material, grosor y operación; detalle con confirmaciones; «Usar» copia a Mis
  materiales con su origen; «Aplicar a la capa seleccionada» pregunta antes y se puede deshacer.
- **Red:** comandos de Rust `community_catalog_cached` (sin red) y `community_catalog_refresh` (un GET a un destino
  fijo, https, sin cookies, con tope de tamaño y redirecciones solo al mismo sitio); se llama solo al abrir el
  navegador o pulsar «Actualizar», con caché local (`community-catalog.json`, `ETag`) para trabajar sin conexión.
  La CSP y el alcance de `opener` no cambiaron; `reqwest` ya estaba en el árbol por el actualizador. Contrato en
  `docs/app-api/materiales.md`.
- **Seguridad:** el índice se valida (tamaño, versión, número de entradas, rangos de cada valor) antes de
  mostrarse o guardarse; es solo datos y nada se envía a la máquina sin la revisión y el envío normales.
- **Aportar y moderar:** «Compartir este ajuste…» arma el formulario de GitHub (con la versión de Tlaku) y un
  borrador JSON sin datos personales; no envía nada. La revisión, las confirmaciones y que «misma máquina» se
  declara y no se demuestra están en `community/materials/README*.md` y `CONTRIBUTING*.md`.

**(b) Qué falta.**

- Hoy `community/materials/` **no tiene ningún aporte** (solo los README): el catálogo se publica vacío y el navegador lo dice con un estado vacío que invita a compartir (no se inventan ajustes de ejemplo).
- ~~Un **navegador dentro de la app** (buscar por material, grosor, operación, clase de máquina; ver notas y
  foto; «Usar en mi capa») que se actualice **sin esperar una versión nueva** de la app.~~ Hecho (ola D); la foto queda en el enlace al issue.
- Un catálogo publicable: un JSON generado en CI a partir de `community/materials/` y publicado en GitHub
  Pages, con versión y firma. **Hecho con versión y firma:** `pages.yml` firma `index.json` (Ed25519, formato
  minisign, vía `tauri signer`) con el secreto `CATALOG_SIGNING_KEY` y publica `index.json.sig`; la app
  (`community_catalog/signature.rs`, con `minisign-verify`, que ya estaba en el árbol) la verifica antes de usar el
  catálogo y, si falta o es mala, conserva la última copia buena con un aviso. **Transición:** mientras
  `src-tauri/catalog.pub` esté vacío se acepta sin firma (la CI sin secreto publica sin firma y no se rompe).
  **Falta (del autor):** crear la llave, cargar los secretos y pegar la clave pública; pasos en `docs/publicar.md`.
- Señales de confianza: cuántas personas lo confirmaron y en qué máquinas. **Hecho** (`confirmations`, «Verificado por N personas»).

**(c) Viabilidad y alojamiento sin servidor propio.**

| Opción | Cómo | Pros | Contras |
|---|---|---|---|
| **A. Recomendada: catálogo estático en GitHub Pages + revisión por PR** | CI genera `catalog/v1/index.json` desde `community/materials/*.json` y lo firma (minisign; `minisign-verify` ya está en el árbol por el actualizador); la app lo baja **desde Rust** (`reqwest` 0.13 ya está en `Cargo.lock` por el actualizador), lo guarda en caché en la carpeta de configuración y lo mezcla como «Comunidad» | Cero servidores; revisión humana ya definida; trazable (cada aporte es un issue y un PR); funciona sin conexión (la biblioteca integrada sigue allí) | Moderación manual (cuello de botella si crece); un aporte tarda lo que tarde el PR |
| B. Lo que ya hay (compilado en la app) | Sin cambios | Sin red | Solo se actualiza con cada versión |
| C. Servicio propio (base de datos, cuentas) | — | Votos y reportes en vivo | Rompe "sin servidor propio", datos personales, costos, moderación 24/7 |
| D. Hilos o Discussions de GitHub | Texto libre | Barato | No estructurado; no se puede validar ni importar |

- **CSP del WebView:** `connect-src 'self' ipc:` bloquea cualquier `fetch` externo desde la interfaz. Es una
  ventaja de seguridad: la red se hace solo desde Rust, con un comando de solo lectura y destino fijo; no hay
  que ampliar la CSP ni el alcance de `opener`.
- **Pages:** el flujo `pages.yml` solo publica si `PAGES_ENABLED = true` y ahora publica `site/` a mano; habría
  que añadir el paso del catálogo (y comprobar los límites de Pages: 1 GB y ancho de banda blando, de sobra para
  un JSON de cientos de KB).
- **Privacidad:** la descarga solo revela la IP a GitHub (igual que la búsqueda de actualizaciones). Nada de
  identificadores ni telemetría; la actualización del catálogo se activa a mano o con una preferencia
  explícita. Enviar un aporte sigue siendo abrir el formulario en el navegador con la cuenta del usuario.
- **Moderación:** mantener el paso humano (el README ya lo define: sentido de los valores, coherencia con la
  foto, nada inseguro). Añadir reglas automáticas en la CI: rangos por clase de máquina (ya en `community.rs`),
  duplicados casi iguales, materiales que no deben cortarse con láser (PVC, cuero con cromo...), y rechazo de
  potencias imposibles.
- **«Misma máquina»:** no se puede **demostrar** (los datos son autodeclarados). Lo posible: (1) clase de
  máquina y vatios coherentes (ya validado), (2) modelo normalizado contra el catálogo de máquinas de la app
  (21 modelos), (3) niveles de confianza: «sin verificar» → «confirmado por N personas» cuando N reportes
  independientes (issues/comentarios del formulario de confirmación) coinciden, (4) en la app, filtrar por
  «mi máquina» y avisar cuando el ajuste es de otra clase. No sustituye la prueba en desecho que ya exigen los
  textos de seguridad.
- **Riesgo de producto:** una biblioteca sin aportes no sirve. Precondición razonable: tener decenas de aportes
  antes de construir el navegador (o poblarlo con los de fábrica, que ya traen fuente).

**(d) Demanda: media (implícita).** No encontré una petición directa de "biblioteca online" en el tablero; lo
que hay es la costumbre de compartir bibliotecas a mano en el foro: «LightBurn material library for 80W MOPA
Fiber Laser» 4 352 vistas y 20 "me gusta"
<https://forum.lightburnsoftware.com/t/lightburn-material-library-for-80w-mopa-fiber-laser/160217>;
«Recommended speed and power» 7 331 vistas
<https://forum.lightburnsoftware.com/t/recommended-speed-and-power/6979>; y en el tablero «Choose from Material
Library within Cut/Layer Settings» 27 votos <https://lightburn.fider.io/posts/1064/choose-from-material-library-within-cut-layer-settings>
(sobre la biblioteca local, no la compartida).

**(e) Esfuerzo:** M (catálogo + firma + descarga + navegador + pruebas), más el proceso de moderación.

**(f) Cómo se prueba.** Pruebas del catálogo (esquema, firma válida y alterada, versión mayor desconocida,
archivo dañado) con un servidor HTTP local, como ya hacen las pruebas de cámara de red
(`edit/camera/tests/network.rs`); la mezcla con la biblioteca local sin pisar recetas propias; la CI valida
los JSON con `cargo test -p tlaku-doc community`. No necesita hardware; la utilidad real se ve cuando alguien
usa un ajuste en su láser (primero la Falcon2 con ajustes ya conocidos).

---

## 6. Scripts / plugins con JavaScript en sandbox

**Avance: Hecho (S1 en v0.1.6, S2 y S3 en v0.1.8).** El motor (`crates/tlaku-script`, `rquickjs`) corre en un proceso
hijo con plazo y tope de memoria; la API (`tlaku.script`, `tlaku.doc` con `outline` y `bed_mm`, `tlaku.ops.*` con
`importSvg` desde memoria, `tlaku.geo`, `tlaku.measure`, `tlaku.rng`), `params` con formulario, el diálogo con editor
resaltado, ejemplos, «Mis scripts», la hoja de la tablet y una galería de recetas en el manual. Falta probar la
tablet y los instaladores reales. Ver
`docs/diseno-scripts.md`, `docs/app-api/scripts.md` y `docs/manual/06d-scripts.md`.

**(a) Estado (antes de S1): No existía.** Hay tres piezas cercanas: la **automatización UDP** (M54: `PING`, `LOAD`, `START`,
`STATUS`, `STOP`; `START` abre el diálogo y no arranca solo), el **control remoto por celular** (M56) y el
registro de comandos de la interfaz (`CommandDef`, `ALL_COMMANDS`). **La lista permitida de la ola 7 (IA) no
está implementada:** la ola 7 es solo el plan de `docs/plan-completo.md` (sección «Ola 7»); no hay código con
esa lista (búsqueda `allowlist` sin resultados en `apps/desktop/src`).

**(b) Qué falta.** Un crate `tlaku-script` con el motor, una **API de diseño** mínima y una interfaz:

- La API solo describe operaciones de diseño: crear formas, mover/escalar/rotar, duplicar, alinear, booleanas,
  ajustes de capa, leer el documento (solo lectura). **Sin** acceso a máquina, archivos, red, preferencias
  ni automatización (las mismas exclusiones del plan de la ola 7).
- Las operaciones no se aplican una a una: el script devuelve un **lote de operaciones** que la interfaz
  muestra en una vista previa y aplica con **un solo paso de deshacer**, igual que el plan para la IA. Así la
  lista permitida y la vista previa se escriben una vez para scripts y para IA.
- Límites: tiempo (interrupción por reloj), memoria, profundidad de recursión y tamaño del lote. Sin
  `eval`, `import` dinámico, `fetch`, temporizadores ni acceso a módulos del sistema.
- Editor sencillo con ejemplos; guardar scripts en el documento (opcional, apagado de fábrica) y en una
  biblioteca de scripts del usuario.

**(c) Viabilidad: motores y licencias (verificadas en crates.io y en los repositorios).**

| Motor | Licencia | Lenguaje de la implementación | Sandbox | Observaciones |
|---|---|---|---|---|
| **Boa** (`boa_engine` 0.22) | Unlicense OR MIT | Rust puro | Sin acceso a nada por omisión; límites de iteraciones y recursión configurables | Más lento que QuickJS, de sobra para scripts de diseño; cruza a ARM64 sin compilador de C |
| **rquickjs** 0.14 (envoltorio de QuickJS) | MIT | C (QuickJS) con envoltorio en Rust | Límite de memoria y gancho de interrupción propios de QuickJS | Rápido y pequeño; requiere compilar C en cada objetivo (macOS universal, Windows, ARM64) y el motor es C con `unsafe` |
| Worker aislado en el WebView | — | JS del propio WebView | Sin DOM, pero en el mismo proceso; `Worker.terminate()` corta, **sin límite de memoria** | La CSP actual (`script-src 'self'`) obliga a ampliarla para un Worker en `blob:` o archivo propio; el Worker comparte la red de la CSP (`connect-src ipc:`); conviene no abrir ninguna superficie hacia `invoke` |
| quickjs-emscripten (QuickJS en WASM) | MIT en el código; GitHub lo marca "NOASSERTION" | C → WASM | Memoria acotada por WASM, dentro de un Worker | Ensamblar un WASM firmado y su carga bajo la CSP es trabajo extra |

**Recomendación:** motor **en Rust, fuera del WebView**: empezar con **Boa** (memoria segura, sin C, simple en
CI) y pasar a `rquickjs` solo si la velocidad no alcanza. Razones: los límites duros (tiempo y memoria) se
imponen mejor del lado de Rust, el WebView sigue sin ejecutar código del usuario (la CSP no se toca) y el
script queda sin camino hacia el código de la máquina, que vive en el mismo proceso.

Riesgos: (1) un script puede producir diseños enormes: límite de objetos y puntos; (2) scripts compartidos
por terceros son código ajeno: nunca se ejecutan al abrir un documento, solo con acción explícita; (3) la API
es un contrato público: versionarla desde el principio; (4) depende del trabajo de la ola 7 (lista
permitida, vista previa, un solo deshacer) o de hacerlo antes y que la IA lo reutilice.

**(d) Demanda: alta en votos, pero de usuarios avanzados.** «Control lightburn from a script» **114 votos**
(2018) <https://lightburn.fider.io/posts/205/control-lightburn-from-a-script>; «Open Api or Interface for
external Script or Extension Programming» 79 votos <https://lightburn.fider.io/posts/1089/open-api-or-interface-for-external-script-or-extension-programming>;
«Incorporate a Plugin Architecture» 40 votos <https://lightburn.fider.io/posts/256/incorporate-a-plugin-architecture>.
LightBurn respondió en 2.2 con una **API REST local** (<https://github.com/LightBurnSoftware/LightBurn-REST>), es
decir, control externo, no scripts internos con sandbox; la propuesta de Tlaku es distinta (extender el
diseño desde dentro, sin tocar la máquina).

**(e) Esfuerzo:** L (motor, API, límites, editor, documentación, pruebas de seguridad).

**(f) Cómo se prueba.** Sin hardware por completo: pruebas de Rust del sandbox (bucle infinito se corta por
tiempo; asignación enorme se corta por memoria; los nombres `fetch`, `require`, `eval`, `Function(...)`,
`globalThis.process` no existen); prueba de que el lote devuelto solo contiene operaciones de la lista (y que
agregar un comando de máquina nuevo al registro **no** lo hace visible, como pide el plan de la ola 7); pruebas
de aplicación en un paso de deshacer; ejemplos de la documentación ejecutados como pruebas.

---

## 7. Acomodo (nesting) por forma real, giros y retazos

**(a) Estado: Hecho (hojas, retazos y veta incluidos); la agrupación por capa también (ver abajo); queda, si se decide, un motor alterno.** Corrección a la premisa: el acomodo "par-impar"
de `tlaku-geom` (`nesting`) es solo la regla de contención (piezas y huecos). El **nesting real es el crate
`tlaku-nest`** (D76, Hecho): polígonos de no-ajuste por suma de Minkowski de partes convexas (`ops.rs`,
`convex.rs`), ajuste interior del contenedor, colocación voraz por gravedad o abajo-izquierda, **recocido
simulado** con tope de tiempo (1 a 600 s) sobre orden y rotaciones, **giros** (ninguno, 0/90/180/270, cada
cierto ángulo o libre), espejo opcional, **piezas dentro de los huecos de otras**, contenedor de forma
cualquiera (un objeto cerrado hace de material, por lo tanto **un retazo irregular ya sirve**), progreso en
vivo, cancelar, determinismo por semilla y pruebas (`tests.rs`: separación, rotaciones, contenedor
irregular, hueco). Tope de 2000 copias. UI: `features/nest/`, comando `arrange.nest`. Es decir: **ya compite
con "True Nest" de LightBurn 2.2, que es solo Pro y de pago.** Con la mejora 7 se sumaron **varias hojas**
(`nest_sheets`), **retazos** como inventario local con sobrante automático y **giros por pieza** (veta y sin
giro); los detalles y su medición están en (g).

**(b) Qué había que hacer y cómo quedó** (la fila D76 reconocía: "no hay veta, orden de corte propio ni varias hojas"):

- **Varias hojas: hecho.** Cuando no cabe todo, el acomodo sigue en hojas nuevas iguales al contenedor
  (`nest_sheets`, tope 50), cada una con su aprovechamiento; **decisión:** cada hoja queda como una **zona aparte
  del lienzo** (en fila a la derecha, la primera donde está) con un contorno de referencia `hoja-N` en la capa de
  guías, y **no** como grupo, porque la app no tiene grupos anidados y regrupar disolvería los grupos que el
  usuario ya tenía (por ejemplo los de un generador, que perderían su «Regenerar»); tampoco como pestañas, porque
  las copias nuevas de una hoja tendrían que escribirse en otro documento (más estado compartido y riesgo con
  `pinTab`). Se envía una hoja por separado seleccionándola con un recuadro.
- **Retazos como inventario: hecho.** `remnants.json` local (contorno real o rectángulo, material, grosor); al
  acomodar se prueban antes que una hoja nueva si coinciden material y grosor, y al terminar cada hoja ofrece
  guardar su sobrante (hoja menos piezas con margen, sin astillas). Un retazo irregular ya servía de contenedor.
- **Veta (dirección de la fibra): hecho.** Por pieza o grupo: según las opciones, sin giro o solo 0° y 180°
  (`PieceRotation`); la pieza se dibuja con la veta en horizontal. No hay veta a ángulos arbitrarios.
- **Respeta** cantidades por pieza, separación y margen (pruebas de reparto sin solapes y a distancia).
- **Agrupación por capa: hecho** (opción «Agrupar por capa» del diálogo; `NestPiece.group`, `grouped.rs`). Se resolvió sin tocar
  la búsqueda: las piezas se acomodan por **fases**, un grupo tras otro (orden de capas del documento) sobre el espacio que
  dejó el anterior (contenedor de forma libre, ya soportado), así que cada capa forma un bloque contiguo y las capas se
  cortan en el orden de las fases desde la esquina de origen. Entre grupos se respeta la separación y el margen; un grupo
  posterior rellena huecos que dejó el anterior. **Límites:** el orden real de ejecución lo sigue decidiendo la lista de
  capas o el modo automático de la máquina (el acomodo solo agrupa en el espacio); cada grupo se acomoda por separado, así
  que la utilización puede bajar algo frente a mezclar todo; con una sola capa la opción no cambia nada.
- **Calidad medida: hecho** (g). Resultado: entre 4 y 20 puntos por debajo del estado del arte en las instancias
  clásicas; razonable en piezas de uso común.

**(c) Viabilidad: opciones permisivas y licencias (leídas en cada repositorio).**

| Proyecto | Licencia real | Veredicto |
|---|---|---|
| [SVGnest](https://github.com/Jack000/SVGnest) | **MIT** (`LICENSE.txt`, J. Qiao 2015); usa Clipper (Boost) | Permitido; JS; último cambio en 2024-02. El crate ya cita la idea (no se copió código) |
| [Deepnest original (Jack000)](https://github.com/Jack000/Deepnest) | **Sin archivo de licencia** en el repositorio | No usar: sin licencia no hay permiso |
| [deepnest-next](https://github.com/deepnest-next/deepnest) | `LICENSE` es MIT, pero **`LICENSES.md` declara `main/deepnest.js` como GPLv3** (el núcleo del acomodo) y partes Boost | **No copiar**; solo lectura. Aviso: "Deepnest es MIT" es engañoso |
| [jagua-rs](https://github.com/JeroenGar/jagua-rs) (Rust, motor de colisiones, publicado en INFORMS J. Comput.) | **MPL-2.0** (`LICENSE`) | Copyleft **por archivo**: usable como **dependencia sin modificar**; `deny.toml` ya permite `MPL-2.0`. No copiar sus archivos dentro de crates nuestros |
| [sparrow](https://github.com/JeroenGar/sparrow) (Rust, heurística del estado del arte para 2D irregular) | **MIT** (`LICENSE`); depende de jagua-rs (MPL-2.0) | Solo resuelve "strip packing" (una tira de alto fijo y largo variable): no cubre hojas rectangulares múltiples ni contenedores irregulares con huecos |

**Recomendación:** **no reemplazar** `tlaku-nest`. Ya se midió (g): queda entre 4 y 20 puntos por debajo de
`sparrow` en las instancias clásicas de ESICUP (que tiene mucho más cómputo y una búsqueda por solapes), pero
hojas múltiples, retazos y veta ya funcionan sobre el motor propio y en piezas típicas de láser (cajas con
dientes, rectángulos, formas irregulares) el aprovechamiento es de 73 a 90 %. Si más adelante se quiere cerrar la
brecha, evaluar `sparrow` + `jagua-rs` como **motor alterno opcional** (dependencia de Cargo, sin copiar
archivos; la MIT de sparrow y la MPL de jagua-rs no afectan al código de Tlaku mientras no se modifiquen sus
archivos); no resuelve hojas rectangulares múltiples ni contenedores irregulares, así que habría que mantener
`tlaku-nest` para esos casos.

**(d) Demanda: alta, y ya cubierta.** «Auto-arrange objects on available material» **113 votos**
<https://lightburn.fider.io/posts/235/auto-arrange-objects-on-available-material>; «For the new nesting
feature, I would like to be able to nest irregular polygons» (retazos que no son rectángulos)
<https://lightburn.fider.io/posts/4931/for-the-new-nesting-feature-i-would-like-to-be-able-to-nest-irregular-polygons>;
foro «True Nesting in LightBurn» <https://forum.lightburnsoftware.com/t/true-nesting-in-lightburn/192508>.
LightBurn ya respondió (Pro de pago), así que lo que Tlaku ofrece gratis es diferencial.

**(e) Esfuerzo:** M para hojas múltiples + retazos + veta; L si se decide integrar `sparrow`.

**(f) Cómo se prueba.** Pruebas existentes más propiedades (nada se solapa, todo dentro del contenedor, la
separación se respeta, misma semilla = mismo resultado); banco de aprovechamiento sobre instancias públicas
y compararlo con valores publicados de SVGnest/sparrow; hojas múltiples con casos construidos a mano
(reparto exacto). Sin hardware; con la Falcon2, cortar un acomodo real en un retazo.

**(g) Medición (banco `crates/tlaku-nest/examples/nest_bench.rs`).** Instancias públicas de «strip packing»
(ESICUP: albano, dagli, fu, jakobs1/2, mao, marques, shapes0/1, shirts, swim, trousers) en el formato JSON de
`sparrow`/`jagua-rs`; **no se incluyen** en el repositorio (licencia no explícita): se descargan de
`data/input/*.json` de <https://github.com/JeroenGar/sparrow> (MIT) y se pasan con `--dir`. Una tira de alto fijo
y largo libre; **densidad = suma de áreas / (alto × largo usado)**; cada pieza con sus giros permitidos (0, 0/180
o 0/90/180/270) y sin separación. «Sparrow» es la densidad publicada en los registros de su propio repositorio
(`data/records/final_best_*.svg`), con muchísimo más cómputo: es un techo, no una meta. Corrida de 10 s por
instancia, semilla 1, máquina de desarrollo compartida (los tiempos son orientativos):

| Instancia | Piezas | Antes | Después | Sparrow |
|---|---:|---:|---:|---:|
| albano | 24 | 82,7 % | 83,1 % | 89,8 % |
| dagli | 30 | 80,2 % | 83,7 % | 90,2 % |
| fu | 12 | 82,6 % | 83,8 % | 92,4 % |
| jakobs1 | 25 | 65,3 % | 81,7 % (60 a 82 según la semilla) | 89,2 % |
| jakobs2 | 25 | 68,9 % | 68,9 % | 87,7 % |
| mao | 20 | 76,5 % | 78,6 % | 86,9 % |
| marques | 24 | 83,3 % | 86,5 % | 92,0 % |
| shapes0 | 43 | 57,0 % | 57,8 % | 70,0 % |
| shapes1 | 43 | 61,4 % | 65,4 % | 76,7 % |
| shirts | 99 | 83,8 % | 84,5 % | 90,9 % |
| swim | 48 | 66,2 % | 66,7 % | 79,8 % |
| trousers | 64 | 84,7 % | 84,1 % | 92,6 % |
| **Media** | | **74,4 %** | **77,1 %** | **86,5 %** |

Casos propios (tira de ancho fijo, giros de 90°, separación 1 a 2 mm): caja con dientes 100×80×60 ×4: 73,5 → 75,2 %;
engranajes (6 tamaños ×2): 45,9 → 47,4 %; 30 formas irregulares (giros cada 30°): 75,2 → 77,1 %; 40 rectángulos al
azar: 85,3 → 90,2 %; reparto en hojas de 300×200 de 6 cajas y 6 engranajes (42 piezas): 8 hojas, 63,1 % global.
Con un tope fijo de 400 evaluaciones y 3 semillas (resultado reproducible) la media de las 12 instancias pasa de
74,2 a 76,1 %: la mejora no depende del reloj. Un tiempo 4 veces mayor aporta solo ~0,4 puntos más: la búsqueda
satura por la representación (orden y giros sobre una colocación voraz), no por falta de tiempo.

**Qué se cambió en el algoritmo (sin reescribirlo):** (1) el recocido ya no termina por estancamiento cuando aún
está caliente: solo para si lleva el doble de evaluaciones que las que costó hallar la mejor (mínimo 200 + 4 n);
(2) cada cierto número de evaluaciones sin mejora vuelve a la mejor solución en vez de seguir alejándose; (3) los
intercambios y movimientos de orden son casi siempre locales (cerca en la lista), con saltos largos el 30 % de las
veces; (4) una hoja o retazo donde no cabe ninguna pieza se abandona al instante (antes habría gastado todo su tiempo). **Probado y descartado** (sin
mejora medible): un término de compacidad en el costo, partir del mejor de varios órdenes iniciales (por lado
mayor, alto, ancho), sesgar las mutaciones hacia el final del orden y pulir cada solución reinsertando las
piezas más extremas con las demás fijas (no puede mejorar nada: el hueco que quedaría ya estaba libre cuando la
voraz las colocó). Donde queda la brecha (shapes, swim, jakobs2)
es en piezas con muchos encajes que una colocación voraz no resuelve; cerrarla pide otra clase de búsqueda
(minimizar solapes, como `sparrow`).

---

## 8. Vista previa realista (textura y tono según potencia)

**(a) Estado: Hecho en su versión reducida (Ola D: vista previa «por tonos»); quedan las texturas, la foto con la cámara y el fondo de la vista en vivo.** Implementado: selector **Normal / Por tonos** y material en la barra de la vista previa (`features/tonal/`, `preview/PreviewBar.tsx`), simulación en el motor (`tlaku-pipeline/src/tonal.rs` sobre la rejilla de energía de `tlaku-raster/src/tonal.rs`, comando `tonal_preview`), curva por material (`tlaku-doc/src/tonal.rs`, 8 materiales y «personalizado») con **calibración desde la cuadrícula de la prueba de materiales** (indicar a qué tono se parece cada celda; se guarda en `MaterialLibrary.tones` de la biblioteca local), M3 contra M4 con la aceleración del perfil, imágenes con los puntos reales del procesado y detalle al acercar el zoom. **Modelo de tono:** dosis `D` = pasadas × (potencia/100) ÷ (velocidad en mm/s × ancho), con el ancho = intervalo (relleno e imagen) o ancho del punto (línea); oscuridad `1 − exp(−(D/D₀)^γ)` (monótona, acotada, sin NaN); color = mezcla de `base` a `burn`. **Rendimiento medido** (release, `large_image_job_renders_fast`): foto de 240 × 240 mm a 0,1 mm (2,76 M de movimientos; calcular el trabajo 0,38 s) = 0,19 s la hoja entera a 2048 px y 0,20 s una zona con zoom. **Límites declarados:** el perfil de máquina no tiene ancho de punto (se pide en la barra, 0,1 mm por omisión); las esquinas, el enfoque, el aire y el lote no se simulan; los valores de partida son estimaciones del proyecto, **sin contrastar con un grabado real** (falta la prueba en la Falcon2 de abajo); la calibración es a ojo (sin foto de cámara); la vista en vivo no usa la simulación como fondo. Lo siguiente era el estado antes de esta implementación: **Parcial.** La vista previa (C57, `features/preview/`, `draw.ts`) dibuja en Canvas2D los trazos
de corte, grabado, viajes y overscan, con reproducción en tiempo real, y modula el **trazo por nivel de
potencia** (`POWER_LEVELS`, `LEVEL_ALPHA`). Las imágenes se previsualizan ya procesadas y tramadas
(`tlaku-raster/preview.rs`, `preview_image`). La fila C57 lo dice: "no hay sombreado continuo por potencia".

**(b) Qué falta.** Simular el aspecto final: color del material (de la receta: madera clara, acrílico negro,
cuero), tono del quemado según potencia y velocidad (curva calibrable por receta), anchura real del haz
(kerf) y del grabado (intervalo), y textura opcional (veta, grano). Útil para mostrar al cliente y para
elegir potencia antes de quemar.

**(c) Viabilidad: limitada y se debe acotar.**

- Es un **modelo**, no una predicción: el resultado real depende de lente, enfoque, aire, humedad y lote del
  material. Un "realismo" que promete lo que la máquina no da es peor que no tenerlo. Debe llamarse
  *simulación aproximada*, con la curva de tono calibrable con la prueba de materiales (mide el tono real de
  una cuadrícula con una foto o a ojo).
- Rendimiento: Canvas2D soporta el trazo con alfa por nivel; la textura y el mezclado por píxel piden WebGL
  o `OffscreenCanvas`. WebGL en WebKitGTK/Raspberry Pi es desigual; hay que mantener la vista simple como
  alternativa.
- Texturas: **sala limpia y licencias:** no usar fotografías de terceros; generar texturas procedimentales
  propias (ruido de veta) o CC0 con crédito. Peso de instalador pequeño.
- Rendimiento: 10 000 objetos ya son el límite medido en Canvas2D (`pruebas-estres.md`); el
  sombreado por píxel de una cama completa debe limitarse a la zona visible.

**Recomendación: reducir** a *vista tonal*: color de material por receta + tono de quemado por potencia/velocidad
(curva por receta) + grosor de línea a escala, en Canvas2D, sin texturas fotográficas. Las texturas
procedimentales quedan como extra opcional.

**(d) Demanda: baja.** «Method to set actual material end result color for the material library» 4 votos
<https://lightburn.fider.io/posts/2532/method-to-set-actual-material-end-result-color-for-the-material-library>;
«Patterns and/or Editable Color pallet…» 5 votos <https://lightburn.fider.io/posts/1437/patterns-and-or-editable-color-pallet-to-help-you-see-what-your-project-will-look-like>;
foro «Shade according to power preview bug?» 2 638 vistas
<https://forum.lightburnsoftware.com/t/shade-according-to-power-preview-bug/11058>. No hay evidencia de un
reclamo fuerte de "realismo"; lo más cercano es ver el tono por potencia (que LightBurn ya tiene).

**(e) Esfuerzo:** M (vista tonal con color de material y curva por receta); L si se añaden texturas y WebGL.

**(f) Cómo se prueba.** Pruebas unitarias de la curva potencia→tono (monótona, acotada, sin NaN);
capturas de pantalla comparadas (`apps/desktop/scripts/screenshots.mjs`); mediciones de tiempo de dibujo con
`canvas-stress.mjs`. **Con la Falcon2:** quemar la cuadrícula de la prueba de materiales, medir el tono real y
ajustar la curva por defecto para las recetas de diodo; sin esa prueba el realismo es una suposición.

---

## 10. Historial de versiones del proyecto

> **Implementado (Ola C, 2026-10-15).** Qué se hizo y qué se decidió: cada guardado conserva antes lo que tenía el
> archivo (`versions_capture`, aparte del guardado: si falla avisa y el proyecto se guarda igual), instantáneas
> automáticas por pestaña con archivo y cambios (5 min), versiones con nombre («Guardar versión…», nunca se borran
> solas) y la versión «antes de restaurar». Almacén por proyecto (identificado por su ruta absoluta: el `.tlaku` no
> tiene id propio, mover el archivo empieza otro historial), **por omisión en la carpeta de datos de la app**
> (no viaja con una nube ni un correo; configurable a una carpeta oculta junto al archivo), gzip (`flate2`, ya
> usada por `tlaku-export`), escritura atómica con el `meta` al final, sin repetir lo que no cambió. Retención: todas
> las de 24 h, una por día 30 días, una por semana 26 semanas, topes de 200 MB y 500 versiones, sin tocar la más
> nueva ni las con nombre. UI: Archivo > Historial de versiones… (lista con miniatura, vista previa, qué cambiaría al
> restaurar, restaurar como pestaña nueva o reemplazando con confirmación y un solo paso de deshacer, resaltar,
> borrar, historial de un archivo cerrado), manual 03h y [contrato](app-api/versiones.md). **Queda fuera:** «abrir
> como copia» con ruta propia (se abre como pestaña sin archivo), id estable del proyecto (renombrar pierde el hilo,
> aunque el historial viejo sigue en «Otros proyectos con historial»), hash de las imágenes referenciadas (se
> documenta que no se protegen) y la prueba de archivos grandes con `tlaku-bench`.

**(a) Estado (antes de implementarse): Parcial.** Hay deshacer con historial saltable (D13, D14: `HistoryPanel.tsx`; hasta un
presupuesto de puntos, `HISTORY_POINT_BUDGET`, por sesión), copia de recuperación automática
(`autosave.rs`: una copia por documento, con tope de número y tamaño, huérfanas tras cierre inesperado) y
escritura atómica de proyectos (`write_atomic`). **No hay versiones anteriores tras guardar:** guardar
sobrescribe `.tlaku` y el historial de deshacer muere al cerrar.

**(b) Qué falta.** Instantáneas al guardar (y opcionalmente por tiempo), en una carpeta de datos por
proyecto, con retención (las últimas N, más una por día durante M días, tope de tamaño), una lista con fecha y
resumen («+3 objetos, capa 2 cambió»), vista previa de miniatura, **restaurar** (reemplaza el documento
actual, como un paso deshacible) y **abrir como copia**. Comparación simple (cantidad de objetos y capas
cambiados).

**(c) Viabilidad.** Alta. El documento es JSON versionado; la mayoría de los proyectos pesa poco (las imágenes
se **referencian por ruta** y no viajan dentro, por lo que una instantánea no las protege si el archivo
cambia o se borra: hay que decirlo o guardar un hash). Riesgos: crecimiento del disco (tope y compresión),
proyectos sin ruta (recuperación ya los cubre), sincronización por nube (instantáneas en la carpeta de datos,
no junto al archivo), privacidad (contienen el diseño del cliente: borrarlas al borrar el proyecto es una
opción). Se apoya en `autosave.rs` y en `write_atomic`.

**(d) Demanda: baja-media.** «Version control» 12 votos (2018) <https://lightburn.fider.io/posts/449/version-control>;
«Save incremental» 11 votos <https://lightburn.fider.io/posts/2835/save-incremental>; «Settings History /
Timeline» 14 votos <https://lightburn.fider.io/posts/3493/settings-history-timeline>; «A Lossless Undo after
saving a project» 4 votos <https://lightburn.fider.io/posts/4042/a-lossless-undo-after-saving-a-project>.
Foro: «Lost a project, how to recover?» 4 977 vistas
<https://forum.lightburnsoftware.com/t/lost-a-project-how-to-recover/52774>. LightBurn 2.1 añadió una ventana
de historial de deshacer pero no versiones tras guardar.

**(e) Esfuerzo:** M.

**(f) Cómo se prueba.** Pruebas de Rust de la política de retención (con relojes simulados), de escritura
atómica y de límites; pruebas de la interfaz de restauración como un solo paso de deshacer; caso de proyecto
sin ruta; archivos grandes con `tlaku-bench`. No necesita hardware.

---

## 11. Linux ARM64 (Raspberry Pi) y paquetes Flatpak/Snap

**(a) Estado: No existe (solo x86_64).** `.github/workflows/release.yml` genera macOS (universal), Windows (NSIS
y MSI) y Linux (`.deb` y `.AppImage`) únicamente en `ubuntu-22.04` (x86_64); `ci.yml` corre en Linux/macOS/
Windows y la prueba de humo de la app real bajo Xvfb (`smoke-tauri.sh`). `tauri.conf.json` ya activa
`createUpdaterArtifacts` y los destinos `deb` y `appimage`.

**(b) Qué falta.**

- **ARM64 (aarch64):** una entrada más en la matriz del flujo con el runner `ubuntu-22.04-arm`
  (alojado por GitHub, gratis en repositorios públicos y **disponible de forma general desde 2025-08**:
  <https://github.blog/changelog/2025-08-07-arm64-hosted-runners-for-public-repositories-are-now-generally-available/>).
  Se instalan las mismas dependencias que en x86 (`libwebkit2gtk-4.1-dev`, `libudev-dev`, etc.). Compilar de
  forma nativa evita la limitación documentada por Tauri: **linuxdeploy no sabe hacer AppImage de ARM por
  compilación cruzada** (<https://v2.tauri.app/distribute/appimage/>); cruzar con QEMU sirve pero es muy lento.
- **Flatpak:** manifiesto, metadatos AppStream, fuentes de Cargo y npm generadas para compilar sin red
  (requisito de Flathub), entorno `org.gnome.Platform`, y permisos de dispositivo para el puerto serie y USB
  (el K40 y el galvo usan `nusb`) — guía oficial: <https://v2.tauri.app/distribute/flatpak/>.
- **Snap:** no se recomienda (ver (c)).

**(c) Viabilidad.**

- **ARM64 con `.deb` y AppImage: alta.** Las dependencias son Rust puro más `serialport` (con `libudev`) y
  `nusb` (Rust puro); Raspberry Pi OS 64 bits (Bookworm) trae `libwebkit2gtk-4.1` y una glibc (2.36) igual o
  más nueva que la de Ubuntu 22.04 (2.35) con la que se compila, así que el binario corre. La prueba de humo
  se repite en el mismo runner. Riesgos: (1) **Raspberry Pi 3 y anteriores o sistemas de 32 bits no están
  cubiertos** (solo aarch64: Pi 3B+, 4, 5 con SO de 64 bits); (2) **rendimiento del lienzo** en WebKitGTK sobre
  una Pi: Canvas2D con miles de objetos podría ir lento y WebKitGTK tiene problemas conocidos de composición
  por GPU en algunas Pi (hace falta una variable de entorno de respaldo; no lo he podido comprobar sin una Pi);
  (3) el actualizador de Tauri debe publicar la entrada `linux-aarch64` en `latest.json` (lo hace
  `tauri-action`).
- **Flatpak: media.** Es la vía de distribución preferida en muchas distribuciones, pero exige mantenimiento
  continuo (revisión de Flathub, fuentes sin red, permisos amplios de dispositivo `--device=all` que Flathub
  revisa, el usuario aún necesita estar en el grupo `dialout`/`uucp`), y la actualización automática del
  propio programa debe quedar desactivada (el actualizador solo se registra si la compilación lo configura:
  `updater.rs::is_configured`, una compilación de Flatpak simplemente no lo configuraría).
- **Snap: no conviene.** Con confinamiento estricto el puerto serie requiere conectar a mano la interfaz
  `serial-port` o una aprobación de la tienda; el modo clásico necesita revisión; da poco frente a `.deb` +
  AppImage + Flatpak.

**(d) Demanda: media.** Tablero: «ARM compatible Linux software» 49 votos
<https://lightburn.fider.io/posts/888/arm-compatible-linux-software>; «Please prioritize a Linux version of
LightBurn» 13 votos <https://lightburn.fider.io/posts/4888/please-prioritize-a-linux-version-of-lightburn>.
Foro: «LightBurn running on Raspberry Pi - Now working» **19 097 vistas, 152 respuestas, 44 "me gusta"**
<https://forum.lightburnsoftware.com/t/lightburn-running-on-raspberry-pi-now-working/89375> (la gente
ejecuta LightBurn de x86 en Pi con emulación). No encontré peticiones de Flatpak ni Snap (búsqueda `flatpak`
en el tablero: 0 resultados).

**(e) Esfuerzo:** ARM64 `.deb` + AppImage: S; Flatpak: M (más mantenimiento); Snap: no se agenda.

**(f) Cómo se prueba.** El flujo en el runner ARM compila, ejecuta las pruebas de Rust y la prueba de humo
con Xvfb; una instalación del `.deb` en un contenedor `arm64` (Docker con QEMU) comprueba dependencias. **Sin
Pi real no se mide rendimiento**: se declara *experimental* hasta que alguien de la comunidad la pruebe
(plantilla `machine_report.yml`). Con la Falcon2: conectarla desde una Pi, si alguien la presta.

**(g) Avance del Flatpak (Ola D, mejora 11b): preparado, sin probar en Linux real.** Hecho: manifiesto
`packaging/flatpak/io.github.jahziel1.tlaku.yml` (runtime `org.gnome.Platform//50`, reempaqueta el `.deb` de la
Release: estrategia A), AppStream es/en validado con `appstreamcli --pedantic`, `.desktop` validado,
ícono SVG, `flatpak.yml` (x86_64 y aarch64, adjunta los `.flatpak` al borrador; lo llama `release.yml`) y
el actualizador desactivado dentro del sandbox (`updater.rs::in_flatpak`, `updatesManagedByStore`,
con pruebas). Permisos: red, `--device=all` (serie, USB, cámara), `dri`, y tres carpetas XDG por la
vista previa `asset://`. **Falta:** probarlo en Linux (sobre todo si `serialport` ve los puertos dentro
del sandbox); id decidido: `io.github.jahziel1.tlaku` (antes `org.tlaku.app`, que exigía dominio en Flathub; la app
migra sola sus datos con `id_migration.rs`); regla udev para K40 y galvo. Snap sigue descartado.
**Estrategia B (compilar desde fuentes), escrita el 2026-12-11, sin compilar en Linux:** manifiesto
`packaging/flatpak/io.github.jahziel1.tlaku.fuentes.yml` (extensiones `rust-stable` y `node24`, sin red),
`scripts/flathub-fuentes.sh` (genera `cargo-sources.json` y `node-sources.json` con `flatpak-builder-tools`;
probado aquí: 716 crates y 363 paquetes npm), `.github/workflows/flatpak-fuentes.yml` (solo a mano) y
`release-version.mjs flathub-fuentes` / `after --fuentes` (carpeta del PR a Flathub con etiqueta y commit).
Falta compilarla en Linux (la extensión de Rust trae 1.98.1 y el repositorio fija 1.99.0) y que Flathub la acepte;
detalle en `docs/publicar.md#estrategia-b-compilar-desde-fuentes`.

---

## 12. Respaldo y sincronización de ajustes entre computadoras

**(a) Estado: Hecho en su versión reducida (respaldo a carpeta + importar con vista previa).** Ver «Implementado» al final de esta sección. Antes de la mejora: Parcial (por archivo, manual). El paquete `.tlakubundle` (M4, Hecho) lleva máquinas con sus
macros y posiciones, máquina activa, biblioteca de materiales, cámaras (calibración y configuraciones, sin
credenciales), arte propio, preferencias y atajos; al importar muestra una vista previa por secciones con
casillas y no escribe nada hasta confirmar; las configuraciones, materiales y dibujos se mezclan sin pisar lo
local. También están `.tlakuprefs` (D99), `.tlakuset` (respaldos de `$n` de GRBL, M25), `.tlakumat`
(materiales) y las preferencias en `preferences.json`. Código: `features/bundle/`, `settings/bundle.ts`,
`src-tauri/src/prefs.rs` (`export_user_bundle`, `import_user_bundle`).

**(b) Qué falta.**

- **Respaldo automático a una carpeta elegida** (por ejemplo la de iCloud, Dropbox o Syncthing): escribir
  `tlaku.tlakubundle` ahí al cambiar los ajustes o al cerrar, con la versión y la fecha.
- **Detección al abrir:** si el archivo de la carpeta es más nuevo que lo último importado en esta
  computadora, ofrecer «Importar cambios» con la misma vista previa de siempre (nunca aplicar en silencio).
- Lo que **no viaja** hoy: presets de imagen propios (C51, dicho en la fila M4), plantillas (carpeta propia),
  registro de trabajos, fuentes de una línea importadas, puertos y cámaras, que dependen de la computadora.
- Separar qué es de la persona y qué es de la computadora: preferencias de interfaz y recetas de material son
  portables; puertos serie, ids de dispositivo de cámara y rutas no (hoy `remoteEnabled` ya está en
  `NEVER_IMPORTED`).

**(c) Viabilidad.** Alta si se limita a **respaldo y restauración** por archivo o carpeta. La
sincronización bidireccional en vivo no es recomendable: conflictos entre dos computadoras, relojes
desalineados y clientes de nube que ven archivos temporales (`write_atomic` usa `.tmp` + renombrar, aceptable pero
puede dejar un `.tmp` a medias en la carpeta compartida). En Flatpak o con macOS en sandbox la app solo ve la
carpeta que el usuario eligió con el diálogo. Los secretos (URL de cámara con usuario) ya se omiten.

**Recomendación: reducir** a «Respaldo automático a carpeta + importar al abrir con vista previa»; sin fusión
automática de configuraciones divergentes.

**(d) Demanda: baja.** «default folder options in settings for saving files AND prefs» 5 votos
<https://lightburn.fider.io/posts/356/default-folder-options-in-settings-for-saving-files-and-prefs>; «Merge
material libraries» 4 votos <https://lightburn.fider.io/posts/1577/merge-material-libraries>; foro «Adding a 2nd
PC, shared resources, setup checklist?» 128 vistas
<https://forum.lightburnsoftware.com/t/adding-a-2nd-pc-shared-resources-setup-checklist-different-lb-versions/138572>.

**(e) Esfuerzo:** S-M.

**(f) Cómo se prueba.** Pruebas del modelo de importación existente (`bundle.test.tsx`) ampliadas con el caso
«archivo más nuevo / igual / más viejo» y con carpetas de prueba temporales; dos "computadoras" simuladas con
dos carpetas de configuración. Sin hardware.


**Implementado (2026-10, versión reducida aprobada).**

- **Formato:** el `.tlakubundle` pasa a la **versión 2** (el motor lee la 1 y la 2): suma `costs` (por máquina, venta y
  perfiles de material), `remnants`, `templates` e `history` (opcional). Sin secciones nuevas se sigue escribiendo la versión 1,
  así lo abre cualquier versión. Las macros y posiciones ya viajaban dentro de `devices`; la calibración de cámara, en `cameras`.
- **Respaldo a carpeta** (`src-tauri/src/backup/`, `features/backup/`): **Archivo > Respaldo de ajustes…** y **Respaldar ajustes
  ahora**. Carpeta elegida con el diálogo; al cerrar y/o al abrir si pasaron N días; nombre fechado
  `tlaku-respaldo-AAAA-MM-DD_HH-MM-SS.tlakubundle` (UTC); rotación de los últimos N (1–100, por omisión 10) que solo toca archivos
  con ese nombre; escritura atómica (`.tmp` + renombrar) y sin rotar si la escritura falla; carpeta ausente: avisa una vez por
  sesión y sigue (no se crea la carpeta). Estado propio en `backup.json` (la ruta no viaja en los paquetes).
- **Sin secretos:** la interfaz no incluye el acceso del control remoto ni credenciales de cámara, y el motor lo vuelve a
  comprobar (rechaza campos `token`/`password`/`secret`/`apikey`… y URL con usuario y clave; ver `docs/app-api/preferencias.md`).
- **Importar con vista previa:** por categoría (máquinas, materiales, costos, retazos, plantillas, cámaras, arte, preferencias,
  historial) muestra nuevo/distinto/igual, deja marcar qué importar y, donde hay choques por id o nombre, elegir **reemplazar**,
  **conservar ambos** (se renombra el que entra) u **omitir**. Antes de aplicar se guarda un respaldo local del estado actual
  (`respaldos-locales/`, los últimos 5); si no se puede, no se aplica nada.
- **Detección al abrir:** si el respaldo más nuevo de la carpeta es posterior a lo último respaldado o visto aquí y lo hizo otra
  instalación (`install_id`), pregunta (**Revisar…**, **Ahora no**, **Omitir este respaldo**); nunca aplica solo y, mientras esté
  pendiente, pausa los respaldos automáticos para no taparlo.
- **Límites conocidos:** no es sincronización en vivo ni fusiona cambios divergentes; la detección usa la hora del nombre del
  archivo (un reloj adelantado puede parecer «más nuevo»); el paquete se limita a 32 MiB (el historial y las plantillas pesadas
  pueden pasarse: el aviso sugiere quitar el historial); el costo por máquina no tiene «conservar ambos» (lleva el id de la
  máquina: con esa opción se conservan los costos locales). En Flatpak o macOS en sandbox solo se ve la carpeta del diálogo.
- **Pruebas:** Rust (`backup/tests.rs`: contenido, rotación, atomicidad, sin secretos, versión, detección) y vitest
  (`features/backup/backup.test.tsx`, `features/bundle/extras.test.ts`, `importV2.test.tsx`: vista previa de diferencias,
  selección por categoría, conflictos, respaldo previo, detección con dos «computadoras» simuladas por el mock).
---

## 13. Texto avanzado

**(a) Estado: Hecho en su núcleo (ola A); queda lo listado como pendiente.** Funciones OpenType por texto (`TextObject.features`), fuentes variables con deslizador por eje (`variations`), mayúsculas forzadas, espacio entre palabras y alineación vertical (también sobre trayecto) ya están: el motor lee GSUB/GPOS/`fvar` (`tlaku-text/src/opentype.rs`, comando `font_capabilities`) y el panel solo ofrece lo que la fuente trae, con vista previa. **Ola siguiente (2026-12-11):** derecha a izquierda (árabe y hebreo: orden bidireccional UAX #9 con `unicode-bidi`, tramos dados forma por separado con `harfrust` en su dirección, unión de letras, paréntesis espejados, `TextObject.direction` auto/ltr/rtl), **kerning manual** por hueco (letra por letra) y por par (`TextObject.kerning`, milésimas de em, también en fuentes de una línea), y los **nombres propios de los `ssNN`** (parámetros de la función en GSUB y tabla `name`; el panel los muestra). Pruebas con una fuente sintética propia (`tests/fixtures/TlakuTest-Bidi.ttf`, la genera `make_bidi_font.py` sin dependencias) en `tests/bidi.rs`. Pendiente: alineación X sobre el trayecto (centrar/ajustar), dos arcos con un control, distorsión libre, estilos mezclados en un bloque; en derecha a izquierda, partir líneas por ancho (no hay ajuste de línea automático), kashida/justificación del árabe y reparto del kerning por letra en los límites entre tramos de distinta dirección, y falta probarlo con una fuente árabe/hebrea real (solo se probó con la sintética). La dirección y el kerning manual también están en la operación `add_text` del MCP y de los scripts (`direction` y `kerning`, mismos límites que el panel: pares de dos caracteres, valores de -1000 a 1000, hasta 200 pares y 500 huecos), en `tlaku_list_objects` y en `tlaku.measure.text`; el MCP se probó con la fuente sintética y los scripts con letras latinas (las fuentes del sistema no son reproducibles). Lo siguiente era el estado antes de la ola A: **Parcial, y mejor que LightBurn en varios puntos.** Tlaku usa `rustybuzz` 0.20 (HarfBuzz en Rust)
y `ttf-parser` 0.25 (`crates/tlaku-text`): formas de texto con kerning, ligaduras (se apagan solo cuando hay
espaciado entre letras), varias líneas, alineación, tamaño/espaciados, negrita y cursiva, **texto curvado** en
un arco de hasta ±360° (D39, `bend_deg`), **texto sobre un trayecto** con desplazamiento y voltear lado (D40),
texto soldado (D38), fuentes de una línea Hershey (15) y SHX (D41), y **texto variable** (D42). En el código
actual `shape_and_extract` (`layout.rs`) solo pasa a HarfBuzz las características de apagado de ligaduras.

**(b) Qué falta.**

- **Funciones OpenType:** ligaduras discrecionales, versalitas (`smcp`), alternativas estilísticas (`ss01`…`ss20`),
  `calt`, numerales (`lnum`/`onum`/`tnum`), fracciones, `swsh`. Se pasan como `rustybuzz::Feature` por
  intervalo; hace falta un campo en `TextSpec` (y en `TextObject` del documento) y un selector que **liste lo
  que cada fuente trae** (leyendo las tablas GSUB).
- **Fuentes variables:** `rustybuzz::Face::set_variations` existe en 0.20.1; faltan: leer los ejes (`fvar`),
  ofrecer controles de peso/ancho/inclinación, listar instancias con nombre, y aplicar la variación también a
  la extracción de contornos (`ttf-parser` con su característica `variable-fonts`); hoy `library.rs` elige una
  cara por peso 400/700 y `resolve` avisa cuando no hay negrita.
- **Texto sobre curva:** lo que hay no cubre: alineación del texto respecto del trayecto (centrado, justificado
  al largo, "ajustar al trayecto", dentro/fuera de una forma cerrada), texto en dos arcos (arriba y abajo de un
  sello) con un solo control, orientación de las letras (perpendiculares o rectas) y una vista que muestre el
  ancla.
- Lo que la fila D37 declara pendiente: alineación vertical, mayúsculas forzadas, derecha a izquierda (árabe,
  hebreo).
- Texto con estilos mezclados dentro de un mismo bloque (Fider 3743, 18 votos): no existe.

**(c) Viabilidad.** Alta para las funciones OpenType (HarfBuzz ya las implementa) y media para las variables
(riesgo en la lista de instancias por plataforma: `fontdb` 0.23 no expone ejes; leer `fvar` con `ttf-parser`;
fuentes variables del sistema pueden estar enlazadas a un archivo `.ttc`). Derecha a izquierda necesita
reordenamiento bidireccional (otro crate de licencia permisiva) y es de poca demanda aquí. Riesgo de
reproducibilidad: el mismo documento en dos computadoras debe dar el mismo contorno; las fuentes del sistema
varían, así que conviene guardar la **familia, estilo y características** y avisar de fuentes ausentes (ya
existe un aviso para fuentes ausentes).

**(d) Demanda: media.** «Alternate glyphs from opentype fonts» **33 votos** (20 comentarios)
<https://lightburn.fider.io/posts/666/alternate-glyphs-from-opentype-fonts>; kerning «Kerning tool for text» y
«Character Kerning» 13 votos cada uno <https://lightburn.fider.io/posts/1843/kerning-tool-for-text>; texto sobre
curvas: foro «Adding curved text within an outer and inner circle» 2 575 vistas
<https://forum.lightburnsoftware.com/t/adding-curved-text-within-an-outer-and-inner-circle/64859>, «Fitting
text to path» 2 141 vistas <https://forum.lightburnsoftware.com/t/fitting-text-to-path/26339>. Para **fuentes
variables** no encontré una petición específica.

**(e) Esfuerzo:** S-M para funciones OpenType y mejoras de texto sobre trayecto; M para fuentes variables.

**(f) Cómo se prueba.** Fuentes de prueba libres (SIL OFL) incluidas como fixtures de `tlaku-text`:
una con ligaduras y alternativas, una variable; pruebas de contorno (el contorno con `ss01` cambia y es igual
entre ejecuciones), pruebas de compatibilidad del documento (campos nuevos con valor por omisión, versión
del documento), capturas. Sin hardware.

---

## 14. Numeración y datos variables desde CSV

**(a) Estado: Hecho (ola A: varios CSV, imágenes/logotipos y QR/códigos variables, vista previa por fila y revisión de datos; ola B: filas elegidas y ajustes de capa desde el CSV; ola C: buscar y reemplazar en bloque, filas «hechas» y «hornear»; ola D: potencia y velocidad distintas por copia dentro de un mismo trabajo).** D42/M38 (Hecho): variables entre llaves
(`{serie:6}`, `{csv:Nombre}`, `{fila}`, fecha y hora con formato, número de copia, desplazamiento `@N`), diálogo
«Texto variable» con serie (paso, dígitos, hexadecimal), CSV (UTF-8, separador detectado, hasta 100 000
filas), avance **solo tras un trabajo que termina bien** (deshacible), «Una copia por fila», plantilla guardada
en el proyecto, resolución antes de previsualizar, enviar o exportar, y bloqueo del envío si un nombre no se
entiende. Código: `features/variables/`, `edit/variables.rs`, `tlaku-doc` (`VariableText`: un `csv_path`, una
`csv_row`, `serial`). Manual: `04b-texto-variable.md`.

**(b) Qué falta (los límites que la propia fila reconoce, más los que piden los usuarios).**

- ~~**Más de un CSV por proyecto**~~ **Hecho** (`VariableText.sources`; la principal manda, las demás se repiten o bloquean si son más cortas).
- ~~**Imágenes y logotipos variables**~~ **Hecho** para objetos imagen (`ImageObject.variable`); una forma SVG por fila queda pendiente.
- ~~**QR y códigos de barras variables**~~ **Hecho** (`VectorObject.code`, se regeneran al enviar); QR serializados con `{serie}` en el contenido.
- ~~**Variables de ajuste de capa** (velocidad, potencia) desde una columna del CSV~~ **Hecho (ola B)** (`VariableText.layer_vars`, por color de capa; `features/variables/layerVars.ts`). Una celda vacía, que no es número o fuera de los límites de los campos de la capa (potencia 0-100 %, velocidad 1-60 000 mm/min; o potencia menor que la mínima de la capa) **bloquea el envío** con la fila, la capa y el dato (se eligió bloquear y no recortar, igual que con los ajustes a mano). **Ola D (potencia distinta por copia):** con varias filas en el mismo trabajo («una copia por fila») cada copia lleva su valor: al resolver (enviar, previsualizar, exportar) la capa se parte en una capa derivada por cada valor distinto, solo en el trabajo resuelto (el documento no se toca). Ver el punto «Potencia y velocidad distintas por copia» más abajo. Con el modo producción, un proyecto con ajustes de capa desde el CSV siempre muestra la lista de inicio completa.
- ~~**Selección de filas** (rango inicial-final, lista, saltar vacías)~~ **Hecho (ola B)** (`VariableText.row_filter` y `skip_empty`; `features/variables/rows.ts`, `RowsPanel.tsx`): `5-20`, `3, 7, 9-12`, `5-`, `-20`, saltar las filas vacías en una columna. La fila actual sigue siendo una fila real del CSV; con una selección, «siguiente» y el avance tras un trabajo van por la lista, «una copia por fila» toma las siguientes de la lista, «Revisar datos» mira solo las elegidas, y el diálogo de inicio (`StartPieces`) dice cuántas piezas y qué filas salen y cuántas quedan; si el trabajo pide más filas de las que quedan, el envío se bloquea. Nada arranca fuera del diálogo de inicio de siempre. **Pendiente:** un filtro por valor de columna (hoy solo «saltar vacías»). Las filas «hechas» y el reemplazo en bloque salieron en la ola C (abajo).
- ~~**Buscar y reemplazar en bloque**~~ **Hecho (ola C)** (`features/variables/replace.ts`, `BulkPanel.tsx`): cambia un trozo de las plantillas de todos los textos variables (texto, ruta de imagen variable, contenido de código y plantillas de potencia/velocidad de capa) con vista previa de cuántas cambian (y cuántas no se podrían resolver con la fila actual); un solo paso de deshacer. Solo literal, sin comodines.
- ~~**Filas «hechas»**~~ **Hecho (ola C)** (`VariableText.done_rows` y `skip_done` en `tlaku-doc`; `features/variables/done.ts`): al terminar bien un trabajo (`advanceAfterJob`) las filas grabadas quedan marcadas en el proyecto (no en el CSV), también con el avance apagado; se ven en la tabla, se quitan a mano y con «Saltar las filas hechas» `selectRows` las deja fuera (si no queda ninguna, error `allDone` y el envío se bloquea). Cambiar el CSV principal las borra. Con 100 000 filas la selección y el marcado cuestan unos milisegundos (prueba en `doneRows.test.ts`).
- ~~**«Hornear» a texto fijo con un clic**~~ **Hecho (ola C)** (`bake.ts`): la fila actual, los objetos elegidos o todos; lo que no se puede resolver se deja y se avisa; las llaves del dato se escapan. Un paso de deshacer.
- ~~**Potencia y velocidad distintas por copia** dentro de un mismo trabajo~~ **Hecho (ola D)** (`features/variables/layerVars.ts` `resolveLayers`, `copies.ts`; `VariableText.copy_marks` en `tlaku-doc`). Se eligió resolver con capas derivadas, sin tocar el motor ni el formato de los objetos: por cada capa con valores desde el CSV se calcula el valor de cada copia que tiene objetos en ella; la copia 1 se queda con la capa original y cada valor distinto de las demás crea una capa derivada (copia de la original con todos sus ajustes, color casi idéntico que nada más usa, nombre «Capa (35,5 %)», colocada junto a la original) a la que pasan los objetos de esas copias. Las filas con el mismo valor comparten capa. Con orden forzado (`order`), las derivadas ocupan posiciones seguidas y las demás capas forzadas se corren (el planificador, con posiciones repetidas, las pondría al revés). Qué copia es un objeto: sus propias variables de fila (`@N`), si no la marca de `copy_marks` que deja «Una copia por fila» (también a contornos fijos y a la selección original); sin ninguna de las dos la copia es indeterminada y, si los valores de su capa cambian entre copias, el envío se bloquea (mensaje con la capa y cuántos objetos; no se adivina la potencia); un trabajo gasta tantas filas como copias aunque no haya texto variable. Los límites y el preflight no cambian (valor inválido bloquea con fila, capa y dato; solo se leen las copias que tienen objetos en la capa). Se quitó el bloqueo «el valor cambia entre filas». **Limitaciones:** un objeto sin variables de fila ni marca (proyecto anterior, copiado y pegado a mano) en una capa con valores distintos entre copias bloquea el envío hasta rehacer las copias o moverlo de capa; las sub-capas de la capa original conservan su propia potencia (no salen del CSV); el nombre de las capas derivadas no se traduce (lleva solo el nombre de la capa y el valor). Pruebas: `variables/layerCopies.test.ts` y `tlaku-pipeline/tests/potencia_por_copia.rs`. **Sin verificar en máquina real:** no se cortó material con esto.
- La sintaxis es propia y no se traduce desde LightBurn (decisión de sala limpia); no se pide cambiarla.

**(c) Viabilidad.** Alta: toda la resolución ocurre en la interfaz antes de enviar (`jobResolve.ts`), así que
extenderla no toca el motor, salvo que el QR variable se mueva al motor (`tlaku-codes`) para generarse al
resolver; el cuidado está en el costo con miles de filas y en que el resultado de la vista previa coincida con
el G-code (hay pruebas de eso para el texto). Imágenes variables: cuidado con rutas relativas, tamaños
distintos (ajuste a la caja del objeto original) y archivos faltantes (avisar y bloquear el envío, como ya hace
el texto con un nombre desconocido).

**(d) Demanda: la más alta de la lista.** «Multiple csv per project» **270 votos**
<https://lightburn.fider.io/posts/2163/multiple-csv-per-project>; «Variable Image / Logo Support in Variable
Text (CSV Merge)» **142 votos** (2026-04) <https://lightburn.fider.io/posts/4758/variable-image-logo-support-in-variable-text-csv-merge>;
«Serialized QR Code» 12 votos <https://lightburn.fider.io/posts/3013/serialized-qr-code>. Foro:
«Using 'auto-increment variable text'…» 2 444 vistas
<https://forum.lightburnsoftware.com/t/using-auto-increment-variable-text-option-in-the-modifier-menu/43971>.
LightBurn no las tiene (una "Variable icon/image" figura como *planned*, 12 votos).

**(e) Esfuerzo:** M (varios CSV, rango de filas y QR variable: S-M cada uno; imágenes variables: M).

**(f) Cómo se prueba.** Pruebas existentes de `features/variables/` ampliadas (resolución con dos CSV,
columnas ausentes, filas vacías, 100 000 filas); coincidencia vista previa-G-code en la máquina virtual;
imágenes variables con fixtures sintéticos; bloqueo del envío ante rutas faltantes. **Con la Falcon2:** grabar
un lote de 3 placas con serie y logotipo distinto sobre material de desecho.

---

## 15. Tabla resumen

| Mejora | Estado | Viabilidad | Demanda | Esfuerzo |
|---|---|---|---|---|
| 1. Pestañas | **Hecho** (v0.1.0: pestañas de documentos en una misma ventana, `features/tabs/`; «Nueva ventana» en el menú, D19; arrastrar/copiar/mover objetos entre pestañas) | Media (rediseño del estado por documento) | Alta (33, 24 votos; 8 486 vistas) | L (S la barra de documentos) |
| 2. Generadores de piezas | **Hecho en lo técnico (v0.1.0 a v0.1.8 y siguientes)**: cajas con dientes, divisores, patas con pestañas, bandejas con divisores y guías de cajón, bisagras, engranajes con corrección de perfil (y cabeza acortada sola con 6 a 8 dientes), uniones y caja redondeada en `crates/tlaku-parts`; uniones en una arista de un objeto del diseño (dedos, cola de milano, pestañas); falta validar con material real y elegir la arista sobre el lienzo | Alta (propio, sin dependencias) | Alta en bisagras (83 votos) y cajas (14 y 8 votos; miles de vistas); media-baja engranajes | L (por fases) |
| 3. Calculadora de costos | **Hecho**, con cotización imprimible para el cliente | Alta | Media-alta (30 y 27 votos) | S-M |
| 4. Cola e historial | **Hecho** (historial en archivo con ajustes, cola guiada, retomar tras un cierre) | Alta (historial), media (cola guiada) | Historial alta (71 votos); cola baja (7 votos) | S-M historial, M cola |
| 5. Biblioteca comunitaria | **Hecho en lo técnico (Ola D)**: catálogo publicado, navegador y caché sin conexión; **firma Ed25519 implementada** (inactiva hasta que el autor cree la llave y la ponga en `catalog.pub`); faltan aportes reales (0) | Alta técnicamente; depende de la masa crítica | Media implícita (foros) | M |
| 6. Scripts en sandbox | **Hecho (S1 v0.1.6; S2 y S3 v0.1.8):** motor aislado en proceso hijo, `params`, ayudas, ejemplos, «Mis scripts», tablet y recetas | Media-alta (`rquickjs` compila y pasa `cargo deny`; usa las operaciones del MCP) | Alta en votos (114, 79, 40), usuarios avanzados | L |
| 7. Nesting | **Hecho** (`tlaku-nest`, con varias hojas, retazos, veta y agrupación por capa; medido contra ESICUP) | Alta | Alta, ya cubierta (113 votos; LightBurn lo cobra en Pro) | L solo si se cambia de motor |
| 8. Vista previa realista | **Hecho en su versión reducida (Ola D, 2026-10-15): vista «por tonos» aproximada, calibrable; sin texturas** (antes: Parcial, tono por potencia en trazos) | Media-baja si es "realista"; media si es tonal | Baja (4 y 5 votos) | M (tonal), L (texturas) |
| 10. Historial de versiones | **Hecho (Ola C, 2026-10-15)**; antes: Parcial (deshacer y recuperación; no tras guardar) | Alta | Baja-media (12, 11, 14 votos) | M |
| 11. Linux ARM64 / Flatpak / Snap | **Hecho: Linux ARM64 (v0.1.0, 30ba3bce) y Flatpak (v0.1.0, 8116e99c)**; para Flathub, estrategia B (compilar desde fuentes) escrita, sin compilar en Linux; Snap no se hace | ARM64 alta; Flatpak media; Snap no conviene | Media (49 votos; 19 097 vistas) | S ARM64, M Flatpak |
| 12. Respaldo y sincronización | Hecho (respaldo a carpeta + importar con vista previa; versión reducida) | Alta si se reduce a respaldo en carpeta | Baja (5 y 4 votos) | S-M |
| 13. Texto avanzado | **Hecho en su núcleo** (OpenType, variables, derecha a izquierda, kerning manual, nombres de `ssNN`); quedan alineación sobre trayecto, dos arcos, distorsión y estilos mezclados | Alta (OpenType), media (variables) | Media (33 votos) | S-M |
| 14. Datos variables CSV | **Hecho** (varios CSV, imágenes, códigos, filas elegidas, ajustes de capa, buscar y reemplazar en bloque, filas «hechas», «hornear» y potencia/velocidad distintas por copia) | Alta | **Muy alta** (270 y 142 votos) | M |

## 16. Orden recomendado por olas (después de «pestañas»)

Criterios: **valor para quien vende** (hacer productos, cotizar, producir lotes), **demanda medida**, **riesgo**
(seguridad de la máquina, estado compartido, dependencias de terceros) y **dependencias entre mejoras**. Se
numeran como olas continuas tras la 7 (IA, opcional); donde la IA y los scripts comparten la lista permitida
conviene que la ola 7 llegue antes.

**Ola A: terminar lo que ya existe y tiene más votos (riesgo bajo, valor alto).**

1. **14. Datos variables:** varios CSV, imágenes/logos variables, QR variable, rango de filas. Es la demanda
   más alta (270 y 142 votos), el motor y la interfaz ya existen y el cambio es acotado.
2. **13. Texto avanzado:** funciones OpenType y mejoras sobre trayecto primero; fuentes variables después.
3. **3. Calculadora de costos:** pequeña, usa solo datos ya calculados y se vende sola a quien cotiza. Se
   deja lista la entrada para la calibración del historial (ola C).
4. **11a. Linux ARM64** (`.deb` y AppImage): solo CI, sin tocar el producto; puede hacerse en paralelo en
   cualquier momento. Etiquetar como experimental.

**Ola B: generadores (diferencial fuerte, trabajo largo pero sin riesgo de seguridad).**

5. **2a-2b: cajas con dientes + pieza de prueba de encaje, y bisagras flexibles.** Es lo más pedido de los
   generadores (83 votos de bisagras; cajas con miles de vistas) y lo que más usa quien vende cajas y
   organizadores. Antes: la mejora 7 (acomodo) ya permite poner los paneles en una hoja.
6. **2c-2d: engranajes, bandejas, cola de milano, uniones generales** (más espaciado, menos demanda).

**Ola C: producción y negocio.**

7. **4. Historial enriquecido** (ajustes, tamaño, copias; a archivo; CSV) y después la **cola guiada**. El
   historial va primero porque la calculadora (mejora 3) y la cola lo necesitan y porque es la demanda mayor
   del par (71 votos).
8. **10. Historial de versiones.** Barato sobre la infraestructura de recuperación; protege el trabajo de
   quien vende por encargo.
9. **7. Mejoras de nesting (hecho):** hojas múltiples, retazos como inventario y veta; con el costo de la mejora 3
   calculado sobre material usado.

**Ola D: comunidad y alcance.**

10. **12. Respaldo a carpeta** (reducido) y, si hay demanda, **11b. Flatpak**.
11. **5. Biblioteca comunitaria (hecho el catálogo y el navegador, sin firma):** falta reunir aportes con el flujo
    actual (hoy hay cero) y, cuando haya masa crítica (decenas), decidir si se firma el catálogo.
12. **8. Vista previa tonal** (reducida; **hecha**): útil para mostrar al cliente; sin prisa por su baja demanda.

**Ola E: extensibilidad.**

13. **6. Scripts en sandbox**, **después** de la ola 7 (IA) o junto con ella, porque comparten la lista
    permitida, la vista previa de operaciones y el paso único de deshacer. Es lo de mayor riesgo y mayor
    esfuerzo, para usuarios avanzados.

**Dependencias que justifican el orden:**

- Calculadora (3) → mejor con historial (4, calibración del tiempo) y con nesting (7, aprovechamiento).
- Generadores (2) → usan el nesting existente y la ayuda de ranuras (D71); no dependen de nada nuevo.
- Cola (4) → depende del historial y, si hay pestañas, de definir de qué pestaña sale cada elemento.
- Scripts (6) y IA (ola 7) → comparten lista permitida y vista previa; hacerlos por separado duplica el trabajo.
- Biblioteca comunitaria (5) → depende de que existan aportes; hoy hay cero.
- Pestañas (1) → conviene que la vista en vivo del otro agente esté integrada antes de tocar el estado global.

## 17. Lo que NO es viable o conviene reducir

- **Snap (11): no se agenda.** El confinamiento complica el puerto serie y el USB; aporta poco frente a
  `.deb`, AppImage y Flatpak. Flatpak queda opcional y de mantenimiento.
- **Vista previa «realista» (8): reducir a vista tonal.** Una simulación fotográfica del resultado promete lo
  que una máquina, un lente y un lote de material no garantizan; las texturas piden WebGL (desigual en
  WebKitGTK/Raspberry Pi) y arte propio. Solo hay un reclamo débil de usuarios (4 y 5 votos).
- **Sincronización en vivo (12): no se hace;** se reduce a respaldo y restauración por carpeta con vista
  previa. Los conflictos entre computadoras, los puertos y las cámaras (propios de cada PC) lo hacen frágil.
- **Cola de trabajos (4): reducir a «cola guiada».** Nunca avanza sola cuando cambia el material o el
  archivo; cada inicio pasa por el diálogo y la lista de comprobación. Un modo desatendido contradice las
  reglas de seguridad del proyecto (un láser sin vigilancia es un riesgo de incendio).
- **Biblioteca comunitaria (5): viable pero prematura.** Sin aportes no hay valor. Además, **"la misma
  máquina" no se puede demostrar**: solo hay clase, vatios y modelo declarados, y niveles de confianza por
  confirmaciones.
- **Scripts (6): viable, pero lo último.** Sin sandbox bien probado no se publica; sin Web Worker; sin
  scripts que se ejecuten al abrir un documento.
- **Nesting (7): no se reescribe.** Ya existe y es competitivo; se midió y se amplió (hojas, retazos, veta). No copiar nada de
  deepnest (su núcleo es GPLv3 pese a que el repositorio se anuncie como MIT) ni usar el Deepnest original (sin
  licencia).
- **Generadores: sin biblioteca externa.** No hay opción permisiva madura; la GPL (boxes.py,
  TabbedBoxMaker, living-hinge) solo se lee.
- **Texto de derecha a izquierda (13):** fuera de este paquete salvo que aparezca demanda; necesita
  reordenamiento bidireccional y pruebas con hablantes.
- **Pestañas (1):** decidido; ver los riesgos de memoria y de coordinación con la vista en vivo.

Nada de esta lista está ya completo, salvo el nesting en su núcleo (7) y la parte básica de los datos variables
(14); esas dos solo se agendan por sus huecos.

## 18. Notas de método y límites

- Licencias: leídas en el archivo `LICENSE`/`COPYING` de cada repositorio (no en menciones de terceros), salvo
  donde se indica «según su ficha» o «metadatos de crates.io». Verificadas el 2026-10-14; las licencias
  pueden cambiar, así que se debe volver a leer el archivo antes de copiar nada y anotarlo en `THIRD_PARTY.md`.
- Demanda: el tablero `lightburn.fider.io` y el foro `forum.lightburnsoftware.com` solo representan a usuarios
  de LightBurn; Reddit y Facebook no se pudieron consultar. Las cifras son de la fecha de consulta.
- Rendimiento en Raspberry Pi y comportamiento del resultado físico (generadores, vista tonal) **no están
  medidos**; la única máquina real es una Creality Falcon2 Pro de 22 W (diodo), así que cualquier prueba física
  de CO2, fibra o galvo queda sin validar.
- Este documento no sustituye `docs/validacion-hardware.md`: toda función nueva que mueva o dispare la máquina
  debe sumar sus pruebas allí.
