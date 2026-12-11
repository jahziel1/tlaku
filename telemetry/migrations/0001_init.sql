-- Errores y cierres agrupados por día (diseño, sección 6). Un error repetido mil veces es una fila.
-- Sin IPs, sin identificadores de instalación ni de sesión, sin mensajes: solo códigos estables.
-- Diferencia con el diseño: la columna `where` del diseño se llama `place` (WHERE es palabra reservada de SQL).

CREATE TABLE IF NOT EXISTS errors (
  day     TEXT    NOT NULL,           -- AAAA-MM-DD en UTC, lo pone el servidor
  code    TEXT    NOT NULL,
  place   TEXT    NOT NULL,           -- id de comando o módulo (`error.where`)
  version TEXT    NOT NULL,
  os      TEXT    NOT NULL,
  count   INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (day, code, place, version, os)
) WITHOUT ROWID;

CREATE TABLE IF NOT EXISTS crashes (
  day     TEXT    NOT NULL,
  src     TEXT    NOT NULL,           -- rust | ui
  at      TEXT    NOT NULL,           -- módulo y línea del código de Tlaku
  version TEXT    NOT NULL,
  os      TEXT    NOT NULL,
  count   INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (day, src, at, version, os)
) WITHOUT ROWID;

-- El cron diario borra por día: este índice evita recorrer toda la tabla.
CREATE INDEX IF NOT EXISTS errors_day ON errors (day);
CREATE INDEX IF NOT EXISTS crashes_day ON crashes (day);
