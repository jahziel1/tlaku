//! Datos del equipo que van en cada lote: versión, sistema, arquitectura e instalador.
//!
//! Todo es de lista cerrada. `os_major` es el número mayor del sistema (macOS 15, Windows 10 u 11,
//! Linux el mayor del kernel); se lee al mejor esfuerzo y, si no se puede, es `0`. El instalador sale
//! de `TLAKU_INSTALL_KIND` (si se fijó al compilar) o se detecta al ejecutar.

use super::schema::{self, AppInfo};
use std::path::Path;

/// Lo que se necesita para decidir cómo se instaló la app. Separado para poder probarlo en cualquier
/// sistema con valores inventados.
#[derive(Debug, Default, Clone)]
pub struct InstallProbe<'a> {
    pub os: &'a str,
    pub appimage_env: bool,
    pub flatpak_env: bool,
    /// Ruta del ejecutable.
    pub exe: &'a str,
    /// Linux: existe `/var/lib/dpkg/info`.
    pub has_dpkg: bool,
    /// Windows: hay un `uninstall.exe` junto al ejecutable.
    pub has_uninstall_exe: bool,
}

/// Instalador al mejor esfuerzo (brew y winget instalan estos mismos paquetes y no se distinguen).
pub fn detect_install(p: &InstallProbe) -> &'static str {
    match p.os {
        "linux" => {
            if p.appimage_env {
                "appimage"
            } else if p.flatpak_env {
                "flatpak"
            } else if p.exe.starts_with("/usr/") {
                if p.has_dpkg { "deb" } else { "rpm" }
            } else {
                "other"
            }
        }
        "macos" => "dmg",
        "windows" => {
            if p.has_uninstall_exe {
                "nsis"
            } else {
                "msi"
            }
        }
        _ => "other",
    }
}

/// Mayor de `sw_vers`/`SystemVersion.plist` (`15.2` -> `15`; `10.16` se queda en `10`).
pub fn parse_macos_major(plist: &str) -> Option<String> {
    let at = plist.find("<key>ProductVersion</key>")?;
    let rest = &plist[at..];
    let start = rest.find("<string>")? + "<string>".len();
    let end = rest[start..].find("</string>")?;
    major_of(&rest[start..start + end])
}

/// Mayor del kernel (`6.8.0-31-generic` -> `6`).
pub fn parse_kernel_major(release: &str) -> Option<String> {
    major_of(release.trim())
}

/// Windows: de la salida de `ver` (`... [Version 10.0.22631.3007]`): 11 desde la compilación 22000.
pub fn parse_windows_major(ver: &str) -> Option<String> {
    let at = ver.find("Version ")? + "Version ".len();
    let mut parts = ver[at..].split(['.', ']']);
    let major: u32 = parts.next()?.trim().parse().ok()?;
    let _minor = parts.next()?;
    let build: u32 = parts.next()?.trim().parse().ok()?;
    Some(if major == 10 && build >= 22000 {
        "11".into()
    } else {
        major.to_string()
    })
}

fn major_of(version: &str) -> Option<String> {
    let major: String = version.chars().take_while(char::is_ascii_digit).collect();
    (!major.is_empty() && major.len() <= 3).then_some(major)
}

fn os_name() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some("macos")
    } else if cfg!(target_os = "windows") {
        Some("windows")
    } else if cfg!(target_os = "linux") {
        Some("linux")
    } else {
        None
    }
}

fn read_os_major() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let plist =
            std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok()?;
        parse_macos_major(&plist)
    }
    #[cfg(target_os = "linux")]
    {
        let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok()?;
        parse_kernel_major(&release)
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: sin parpadeo de consola.
        let out = std::process::Command::new("cmd")
            .args(["/C", "ver"])
            .creation_flags(0x0800_0000)
            .output()
            .ok()?;
        parse_windows_major(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

fn runtime_install(os: &str) -> &'static str {
    let exe = std::env::current_exe().ok();
    let exe_str = exe.as_deref().and_then(Path::to_str).unwrap_or("");
    detect_install(&InstallProbe {
        os,
        appimage_env: std::env::var_os("APPIMAGE").is_some(),
        flatpak_env: std::env::var_os("FLATPAK_ID").is_some(),
        exe: exe_str,
        has_dpkg: Path::new("/var/lib/dpkg/info").is_dir(),
        has_uninstall_exe: exe
            .as_deref()
            .and_then(Path::parent)
            .is_some_and(|d| d.join("uninstall.exe").is_file()),
    })
}

/// Parte fija de `app` (todo menos el idioma y el modo, que manda la interfaz). `None` si este
/// sistema o arquitectura no están en la lista cerrada: entonces la telemetría no manda nada.
pub fn detect(locale: &str, ui: &str) -> Option<AppInfo> {
    let os = os_name()?;
    let arch = std::env::consts::ARCH;
    if !schema::ARCH.contains(&arch) {
        return None;
    }
    let install = match option_env!("TLAKU_INSTALL_KIND") {
        Some(kind) if schema::INSTALL.contains(&kind) => kind,
        _ => runtime_install(os),
    };
    let info = AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: os.to_string(),
        os_major: read_os_major().unwrap_or_else(|| "0".to_string()),
        arch: arch.to_string(),
        locale: locale.to_string(),
        install: install.to_string(),
        ui: ui.to_string(),
    };
    info.validate().ok()?;
    Some(info)
}
