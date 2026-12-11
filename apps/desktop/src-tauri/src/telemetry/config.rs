//! Dirección del archivo de configuración y lectura de la dirección del servidor.
//!
//! El interruptor es de **compilación**: `TLAKU_TELEMETRY_CONFIG_URL` (la dirección del JSON
//! `{"v":1,"endpoint":"https://..."}`; la pone `release.yml`). Sin ella el módulo no hace nada de
//! red ni de disco. Solo en compilaciones de depuración se acepta además la variable de entorno
//! con el mismo nombre, en tiempo de ejecución (para probar con `cf dev`).

use serde::Deserialize;
use std::time::Duration;

/// Nombre de la variable (de compilación y, en depuración, de entorno).
pub const CONFIG_ENV: &str = "TLAKU_TELEMETRY_CONFIG_URL";
/// Espera del pedido de configuración y del envío.
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// El archivo de configuración es diminuto; más que esto no es el nuestro.
const MAX_CONFIG_BYTES: usize = 4 * 1024;

/// Dirección del archivo de configuración de esta compilación, si la trae.
pub fn config_url() -> Option<String> {
    let compiled = option_env!("TLAKU_TELEMETRY_CONFIG_URL").map(str::to_string);
    let runtime = if cfg!(debug_assertions) {
        std::env::var(CONFIG_ENV).ok()
    } else {
        None
    };
    runtime
        .or(compiled)
        .map(|u| u.trim().to_string())
        .filter(|u| allowed_url(u))
}

/// Solo `https://`, o `http://` hacia `localhost` / `127.0.0.1` (pruebas).
pub fn allowed_url(url: &str) -> bool {
    if url.is_empty() || url.len() > 512 || url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    if let Some(rest) = url.strip_prefix("https://") {
        return !rest.is_empty() && !rest.starts_with('/');
    }
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Sin `usuario@` delante: `http://localhost@otro.com` no es localhost.
    !host.contains('@') && matches!(host.split(':').next(), Some("localhost" | "127.0.0.1"))
}

#[derive(Deserialize)]
struct Config {
    v: u32,
    endpoint: String,
}

/// Lee `{"v":1,"endpoint":"..."}`. `None` si no cumple `v: 1` y una dirección permitida.
pub fn parse_config(text: &str) -> Option<String> {
    if text.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let config: Config = serde_json::from_str(text).ok()?;
    (config.v == 1 && allowed_url(&config.endpoint)).then_some(config.endpoint)
}

/// Cliente HTTP de la telemetría: `User-Agent: Tlaku/<versión>`, 5 s, sin redirecciones, el proxy
/// del sistema (la crate `reqwest` ya lo respeta) y sin `Referer`.
pub fn client() -> Option<reqwest::Client> {
    crate::community_catalog::ensure_crypto_provider();
    reqwest::Client::builder()
        .user_agent(format!("Tlaku/{}", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .referer(false)
        .timeout(TIMEOUT)
        .build()
        .ok()
}

/// Pide el archivo de configuración una vez (5 s, sin reintentos) y devuelve la dirección del servidor.
pub async fn fetch_endpoint(client: &reqwest::Client, config_url: &str) -> Option<String> {
    let response = client
        .get(config_url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_CONFIG_BYTES as u64)
    {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    parse_config(std::str::from_utf8(&bytes).ok()?)
}
