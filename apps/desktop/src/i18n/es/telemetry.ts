/**
 * Datos anónimos de uso y errores: la tarjeta del primer arranque y Ayuda > «Qué datos manda Tlaku…».
 * Diseño: `docs/diseno-telemetria.md`. Todas las claves empiezan con `telemetry.`.
 */
export const telemetry = {
  'telemetry.cmd': 'Qué datos manda Tlaku…',

  // ---- tarjeta del primer arranque ----
  'telemetry.notice.title': 'Datos anónimos',
  'telemetry.notice.text': 'Tlaku manda datos anónimos de uso y errores para mejorar. Nunca tus diseños ni archivos.',
  'telemetry.notice.see': 'Ver qué se manda',
  'telemetry.notice.ok': 'Entendido',

  // ---- diálogo ----
  'telemetry.title': 'Qué datos manda Tlaku',
  'telemetry.intro': 'Tlaku cuenta cómo se usa y qué falla para decidir qué mejorar. Son conteos y códigos, no tu trabajo: no hay cuenta, no hay un identificador que te siga de un día a otro y el servidor no guarda tu dirección IP.',
  'telemetry.sends.title': 'Lo que sí se manda',
  'telemetry.sends.1': 'La versión de Tlaku, tu sistema operativo y su número mayor, el tipo de procesador, el idioma de la interfaz, cómo se instaló y si usas el modo sencillo o el completo.',
  'telemetry.sends.2': 'Cuántas veces se usó cada comando (por ejemplo «rectángulo»), sin el orden ni la hora.',
  'telemetry.sends.3': 'El tipo de máquina que conectas (GRBL, Ruida, galvo…), el nombre que ella dice de su firmware (solo en las tipo GRBL o Marlin), el área de trabajo redondeada a 50 mm y si la conexión salió bien o con qué código falló.',
  'telemetry.sends.4': 'Cómo terminó cada trabajo (terminado, cancelado, con error o con alarma), el tipo (corte, grabado, mixto) y la duración y el número de capas solo en intervalos, como «5-15 minutos».',
  'telemetry.sends.5': 'Códigos de error estables y, si Tlaku se cierra por un fallo, el módulo y la línea de su propio código. Nunca el texto del mensaje.',
  'telemetry.never.title': 'Lo que nunca se manda',
  'telemetry.never.text': 'Diseños, vistas previas ni G-code; nombres ni rutas de archivos; textos, nombres de capas, de materiales o de perfiles; puertos, direcciones IP ni nombres de tu red; números de serie; el nombre de tu equipo o de tu usuario; tu ubicación ni la hora exacta de cada acción.',
  'telemetry.noid': 'No hay un identificador fijo de tu instalación: cada arranque lleva un número al azar y cada día otro, que se tira a medianoche. Sirve para contar instalaciones activas por día sin seguir a nadie.',
  'telemetry.state.on': 'Esta compilación de Tlaku manda estos datos: al abrir, a los 15 minutos y luego cada 4 horas de uso, nunca mientras hay un trabajo en marcha ni al cerrar.',
  'telemetry.state.off': 'Esta compilación de Tlaku no manda nada: no trae la dirección del servidor. Abajo ves el lote de ejemplo como saldría en una compilación oficial.',
  'telemetry.batch.title': 'El próximo lote, tal cual saldría',
  'telemetry.batch.hint': 'Se arma con lo ocurrido desde el último envío y se actualiza al abrir este diálogo.',
  'telemetry.batch.loading': 'Leyendo el próximo lote…',
  'telemetry.batch.error': 'No se pudo leer el próximo lote: {error}',
  'telemetry.batch.copy': 'Copiar el lote',
  'telemetry.page': 'Página pública sobre privacidad',
  'telemetry.pageFailed': 'No se pudo abrir el navegador. La dirección es {url}',
  'telemetry.manual': 'Abrir el capítulo del manual',
};
