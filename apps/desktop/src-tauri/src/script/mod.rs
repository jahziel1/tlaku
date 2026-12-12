//! Scripts en JavaScript dentro de un motor aislado (`tlaku-script`): solo **proponen** operaciones
//! de diseño. Diseño y decisiones: `docs/diseno-scripts.md`; contrato: `docs/app-api/scripts.md`.
//!
//! Estos comandos son finos sobre el crate:
//! - `script_inspect {source}` lee lo que el archivo declara (nombre, descripción y `params`) sin ejecutar `run`.
//! - `script_run {source, document, selection, values}` corre el script y devuelve el **documento ya
//!   aplicado** (una copia: el diseño abierto no se toca) para mostrarlo con el diálogo de propuesta.
//!
//! **Nada de esto toca la máquina ni el disco.** No reciben rutas, no leen preferencias ni el perfil
//! de la máquina, y no usan estado global salvo el semáforo de «un script a la vez». Un fallo del
//! script (bucle sin fin, memoria, error) vuelve como respuesta `error`, nunca como un cuelgue.

pub mod mine;
pub mod remote;
pub mod run;
mod text;

#[cfg(test)]
mod tests;
