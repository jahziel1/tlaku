//! Argumentos de línea de comandos del servidor (`--allow-dir`, `--max-image-px`, `--http`, `--help`), sin
//! dependencias: lo usan la app de escritorio (`tlaku-desktop mcp ...`) y, si quiere, el CLI.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::config::Config;
use crate::http::{HttpOptions, parse_http_addr, token_from_env};

/// Menor y mayor valor admitidos de `--max-image-px`.
pub const MIN_IMAGE_PX: u32 = 64;
pub const MAX_IMAGE_PX: u32 = 4096;

/// Texto de uso (va a stderr con `--help`).
pub const USAGE: &str = "\
Servidor MCP de Tlaku por stdio: deja que un agente de IA diseñe sobre archivos.
No controla ninguna máquina. Solo lee y escribe en las carpetas que permitas.

Uso: <ejecutable> mcp [--allow-dir <carpeta>]... [--max-image-px <n>] [--http [<dirección>]]

  --allow-dir <carpeta>  Carpeta donde el agente puede leer y escribir (repetible).
                         Sin ella, solo trabaja con documentos nuevos en memoria.
  --max-image-px <n>     Lado mayor de las imágenes que devuelve, de 64 a 4096
                         (por omisión 1024).
  --http [<dirección>]   Atiende por HTTP local en vez de stdio (opcional; stdio es lo recomendado).
                         Solo acepta 127.0.0.1 o ::1; por omisión 127.0.0.1:47900. Cada petición
                         exige `Authorization: Bearer <token>`: el token se genera al arrancar
                         (se imprime por stderr) o se fija con la variable TLAKU_MCP_TOKEN
                         (al menos 32 caracteres).
  -h, --help             Muestra este texto.

stdout es solo del protocolo; los avisos van a stderr.
";

/// Resultado de analizar: arrancar con esta configuración, o solo mostrar la ayuda.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    /// Configuración y, si se pidió `--http`, cómo escuchar (sin ella, stdio).
    Run(Config, Option<HttpOptions>),
    Help,
}

fn parse_inner(args: &[OsString]) -> Result<Parsed, String> {
    let mut config = Config::default();
    let mut http: Option<HttpOptions> = None;
    let mut it = args.iter().peekable();
    while let Some(arg) = it.next() {
        let text = arg.to_string_lossy();
        // Admite `--opción valor` y `--opción=valor`.
        let (name, inline): (&str, Option<OsString>) = match text.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(OsString::from(v))),
            _ => (&text, None),
        };
        match name {
            "-h" | "--help" => return Ok(Parsed::Help),
            "--allow-dir" => {
                let value = inline
                    .or_else(|| it.next().cloned())
                    .ok_or("--allow-dir necesita una carpeta")?;
                if value.is_empty() {
                    return Err("--allow-dir necesita una carpeta".into());
                }
                config.allow_dirs.push(PathBuf::from(value));
            }
            "--max-image-px" => {
                let value = inline
                    .or_else(|| it.next().cloned())
                    .ok_or("--max-image-px necesita un número")?;
                let n: u32 = value.to_string_lossy().parse().map_err(|_| {
                    format!(
                        "--max-image-px: «{}» no es un número",
                        value.to_string_lossy()
                    )
                })?;
                if !(MIN_IMAGE_PX..=MAX_IMAGE_PX).contains(&n) {
                    return Err(format!(
                        "--max-image-px debe estar entre {MIN_IMAGE_PX} y {MAX_IMAGE_PX} (recibido {n})"
                    ));
                }
                config.max_render_px = n;
            }
            "--http" => {
                // El valor es opcional: `--http`, `--http=ADDR` o `--http ADDR` (si lo que sigue
                // no es otra opción).
                let value = match inline {
                    Some(v) => Some(v),
                    None => it
                        .next_if(|a| !a.to_string_lossy().starts_with('-'))
                        .cloned(),
                };
                let addr = match value {
                    Some(v) => parse_http_addr(&v.to_string_lossy())?,
                    None => HttpOptions::default().addr,
                };
                http = Some(HttpOptions { addr, token: None });
            }
            _ => return Err(format!("opción desconocida: {text}")),
        }
    }
    Ok(Parsed::Run(config, http))
}

/// Analiza los argumentos que siguen a `mcp`, con la opción de HTTP local si se pidió.
/// `--help` devuelve `Err` con el texto de uso.
pub fn parse_args_http(args: &[OsString]) -> Result<(Config, Option<HttpOptions>), String> {
    match parse_inner(args)? {
        Parsed::Run(c, h) => Ok((c, h)),
        Parsed::Help => Err(USAGE.to_string()),
    }
}

/// Como [`parse_args_http`] para quien solo habla por stdio: `--http` se rechaza.
pub fn parse_args(args: &[OsString]) -> Result<Config, String> {
    match parse_args_http(args)? {
        (c, None) => Ok(c),
        (_, Some(_)) => Err("--http no aplica aquí (solo stdio)".into()),
    }
}

/// Punto de entrada para quien lanza el servidor desde su propio `main`: analiza, atiende por
/// stdio y devuelve el código de salida (0 bien, 2 argumentos, 1 fallo del servidor). Todo
/// mensaje va a stderr; stdout queda solo para el protocolo.
pub fn main_from_args(args: &[OsString]) -> i32 {
    let (config, http) = match parse_inner(args) {
        Ok(Parsed::Run(c, h)) => (c, h),
        Ok(Parsed::Help) => {
            eprint!("{USAGE}");
            return 0;
        }
        Err(e) => {
            eprintln!("tlaku mcp: {e}\n\n{USAGE}");
            return 2;
        }
    };
    if config.allow_dirs.is_empty() {
        eprintln!(
            "tlaku mcp: sin --allow-dir el servidor no lee ni escribe archivos (solo documentos nuevos en memoria)."
        );
    }
    let result = match http {
        None => crate::run_stdio(config),
        Some(mut opts) => match token_from_env() {
            Ok(token) => {
                opts.token = token;
                crate::run_http(config, opts)
            }
            Err(e) => {
                eprintln!("tlaku mcp: {e}");
                return 2;
            }
        },
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tlaku mcp: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_MAX_RENDER_PX;
    use crate::http::DEFAULT_HTTP_PORT;

    fn a(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    #[test]
    fn sin_argumentos_da_la_configuracion_por_omision() {
        let c = parse_args(&[]).unwrap();
        assert!(c.allow_dirs.is_empty());
        assert_eq!(c.max_render_px, DEFAULT_MAX_RENDER_PX);
    }

    #[test]
    fn allow_dir_se_repite_y_admite_igual() {
        let c = parse_args(&a(&["--allow-dir", "/a b", "--allow-dir=/c"])).unwrap();
        assert_eq!(
            c.allow_dirs,
            vec![PathBuf::from("/a b"), PathBuf::from("/c")]
        );
    }

    #[test]
    fn max_image_px_valida_el_rango() {
        assert_eq!(
            parse_args(&a(&["--max-image-px", "64"]))
                .unwrap()
                .max_render_px,
            64
        );
        assert_eq!(
            parse_args(&a(&["--max-image-px=4096"]))
                .unwrap()
                .max_render_px,
            4096
        );
        assert!(parse_args(&a(&["--max-image-px", "63"])).is_err());
        assert!(parse_args(&a(&["--max-image-px", "4097"])).is_err());
        assert!(parse_args(&a(&["--max-image-px", "mucho"])).is_err());
        assert!(parse_args(&a(&["--max-image-px"])).is_err());
    }

    #[test]
    fn faltan_valores_y_opciones_raras() {
        assert!(parse_args(&a(&["--allow-dir"])).is_err());
        assert!(parse_args(&a(&["--allow-dir="])).is_err());
        assert!(parse_args(&a(&["--nada"])).unwrap_err().contains("--nada"));
        assert!(parse_args(&a(&["suelto"])).is_err());
    }

    #[test]
    fn http_es_opcional_y_apagado_por_omision() {
        let (_, h) = parse_args_http(&a(&["--allow-dir", "/x"])).unwrap();
        assert_eq!(h, None);
        let default = HttpOptions::default();
        assert_eq!(default.addr.port(), DEFAULT_HTTP_PORT);
        // Sin dirección: 127.0.0.1:47900, también si sigue otra opción o no sigue nada.
        let (_, h) = parse_args_http(&a(&["--http"])).unwrap();
        assert_eq!(h.unwrap(), default);
        let (c, h) = parse_args_http(&a(&["--http", "--allow-dir", "/x"])).unwrap();
        assert_eq!(h.unwrap(), default);
        assert_eq!(c.allow_dirs, vec![PathBuf::from("/x")]);
        // Con dirección, separada o con `=`.
        let (_, h) = parse_args_http(&a(&["--http", "127.0.0.1:1234", "--allow-dir=/y"])).unwrap();
        assert_eq!(h.unwrap().addr, "127.0.0.1:1234".parse().unwrap());
        let (_, h) = parse_args_http(&a(&["--http=[::1]:9"])).unwrap();
        assert_eq!(h.unwrap().addr, "[::1]:9".parse().unwrap());
    }

    #[test]
    fn http_rechaza_lo_que_no_es_loopback() {
        for malo in ["0.0.0.0:1234", "192.168.1.5:1234", "[::]:1234"] {
            let e = parse_args_http(&a(&["--http", malo])).unwrap_err();
            assert!(e.contains("no se permite"), "{malo}: {e}");
            assert!(parse_args_http(&a(&[&format!("--http={malo}")])).is_err());
        }
        assert!(parse_args(&a(&["--http"])).is_err());
        assert_eq!(main_from_args(&a(&["--http", "0.0.0.0:1234"])), 2);
    }

    #[test]
    fn ayuda_devuelve_el_uso() {
        assert_eq!(parse_args(&a(&["--help"])).unwrap_err(), USAGE);
        assert_eq!(
            parse_args(&a(&["--allow-dir", "/x", "-h"])).unwrap_err(),
            USAGE
        );
    }

    #[test]
    fn main_from_args_codigos_de_salida() {
        assert_eq!(main_from_args(&a(&["--help"])), 0);
        assert_eq!(main_from_args(&a(&["--max-image-px", "1"])), 2);
    }
}
