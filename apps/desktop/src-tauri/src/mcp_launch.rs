//! Cómo lanzar el servidor MCP de esta instalación (Ayuda > Conectar un agente de IA).
//!
//! El ejecutable de la app atiende `<ejecutable> mcp ...` (ver `main.rs`), así que quien instala
//! Tlaku no necesita compilar nada. Lo que cambia según cómo se instaló es **qué comando** debe
//! escribir el cliente de IA: un AppImage se vuelve a montar en cada arranque (la ruta de
//! `current_exe` es temporal; la estable es la variable `APPIMAGE`) y en Flatpak el cliente tiene
//! que pasar por `flatpak run`.

use std::path::Path;

use serde::Serialize;

/// Cómo lanzar el servidor: el cliente ejecuta `command` + `args_prefix` + `["mcp", ...]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct McpLaunchInfo {
    /// Programa que el cliente de IA debe ejecutar.
    pub command: String,
    /// Argumentos que van antes de `mcp` (vacío salvo en Flatpak: `["run", "<id>"]`).
    pub args_prefix: Vec<String>,
    /// `"app"` (instalada), `"appimage"`, `"flatpak"` o `"dev"` (compilación de depuración: la
    /// ruta solo sirve en esta máquina).
    pub kind: &'static str,
    /// Aviso para la interfaz, como código estable que ella traduce: `"flatpak_folders"`,
    /// `"dev_build"` o `null`.
    pub note: Option<&'static str>,
}

/// Lógica pura: recibe la ruta del ejecutable, si es una compilación de depuración y la lectura
/// de variables de entorno (una cadena vacía cuenta como ausente).
pub fn launch_info(exe: &Path, debug: bool, env: impl Fn(&str) -> Option<String>) -> McpLaunchInfo {
    let get = |k: &str| env(k).filter(|v| !v.trim().is_empty());
    if let Some(appimage) = get("APPIMAGE") {
        return McpLaunchInfo {
            command: appimage,
            args_prefix: Vec::new(),
            kind: "appimage",
            note: None,
        };
    }
    if let Some(id) = get("FLATPAK_ID") {
        return McpLaunchInfo {
            command: "flatpak".into(),
            args_prefix: vec!["run".into(), id],
            kind: "flatpak",
            note: Some("flatpak_folders"),
        };
    }
    McpLaunchInfo {
        command: exe.to_string_lossy().into_owned(),
        args_prefix: Vec::new(),
        kind: if debug { "dev" } else { "app" },
        note: debug.then_some("dev_build"),
    }
}

/// Cómo lanzar el servidor MCP con esta instalación de Tlaku.
#[tauri::command]
pub fn mcp_launch_info() -> Result<McpLaunchInfo, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(launch_info(&exe, cfg!(debug_assertions), |k| {
        std::env::var(k).ok()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| (*v).to_string())
        }
    }

    #[test]
    fn instalada_usa_la_ruta_del_ejecutable() {
        let exe = PathBuf::from("/Applications/Tlaku.app/Contents/MacOS/tlaku-desktop");
        let i = launch_info(&exe, false, env(&[]));
        assert_eq!(i.command, exe.to_string_lossy());
        assert!(i.args_prefix.is_empty());
        assert_eq!(i.kind, "app");
        assert_eq!(i.note, None);
    }

    #[test]
    fn appimage_gana_a_la_ruta_temporal() {
        let exe = PathBuf::from("/tmp/.mount_TlakuAB/usr/bin/tlaku-desktop");
        let i = launch_info(
            &exe,
            false,
            env(&[("APPIMAGE", "/home/ana/Tlaku.AppImage")]),
        );
        assert_eq!(i.command, "/home/ana/Tlaku.AppImage");
        assert_eq!(i.kind, "appimage");
    }

    #[test]
    fn flatpak_lanza_con_flatpak_run() {
        let exe = PathBuf::from("/app/bin/tlaku");
        let i = launch_info(
            &exe,
            false,
            env(&[("FLATPAK_ID", "io.github.jahziel1.tlaku")]),
        );
        assert_eq!(i.command, "flatpak");
        assert_eq!(i.args_prefix, ["run", "io.github.jahziel1.tlaku"]);
        assert_eq!(i.kind, "flatpak");
        assert_eq!(i.note, Some("flatpak_folders"));
    }

    #[test]
    fn variables_vacias_no_cuentan() {
        let exe = PathBuf::from("/usr/bin/tlaku-desktop");
        let i = launch_info(&exe, false, env(&[("APPIMAGE", ""), ("FLATPAK_ID", "  ")]));
        assert_eq!(i.kind, "app");
    }

    #[test]
    fn depuracion_se_marca_como_dev() {
        let exe = PathBuf::from("/repo/target/debug/tlaku-desktop");
        let i = launch_info(&exe, true, env(&[]));
        assert_eq!(i.kind, "dev");
        assert_eq!(i.note, Some("dev_build"));
    }
}
