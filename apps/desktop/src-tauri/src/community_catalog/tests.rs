//! Catálogo de la comunidad: descarga, caché y límites contra un servidor local de prueba (sin red real).

use super::*;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use tlaku_doc::CatalogOperation;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("tlaku-community-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Aporte de ejemplo (inventado para las pruebas; no es un ajuste real).
const SAMPLE: &str = r#"{
    "id": "community.basswood.3.cut.diode_20.7",
    "material": "basswood", "thickness": 3, "role": "cut",
    "machine_class": "diode_20", "laser_watts": 22, "machine": "Máquina de prueba 22 W",
    "speed": 500, "power": 100, "passes": 2, "air": true,
    "notes": "Ejemplo de prueba; no es un ajuste real.",
    "source": "https://github.com/jahziel1/tlaku/issues/7",
    "confidence": "forum", "license": "CC0-1.0", "contributor": "alguien"
}"#;

fn index_text(files: &[(&str, &str)]) -> String {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(n, t)| (n.to_string(), t.to_string()))
        .collect();
    let index = tlaku_doc::build_index(&files, "2026-10-15").unwrap();
    serde_json::to_string(&index).unwrap()
}

fn one_entry() -> String {
    index_text(&[("7.json", SAMPLE)])
}

/// Respuesta HTTP/1.1 que cierra la conexión al terminar.
fn http(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
    for (k, v) in headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    if !headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("content-length"))
    {
        out.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

/// Servidor local que atiende todas las conexiones, una a una, y guarda las peticiones.
struct Server {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start(handler: impl Fn(&str, usize) -> Vec<u8> + Send + 'static) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        thread::spawn(move || {
            for (n, conn) in listener.incoming().enumerate() {
                let Ok(mut sock) = conn else { break };
                let mut got = Vec::new();
                let mut buf = [0u8; 2048];
                while !got.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(k) => got.extend_from_slice(&buf[..k]),
                    }
                }
                let request = String::from_utf8_lossy(&got).into_owned();
                let reply = handler(&request, n);
                seen.lock().unwrap().push(request);
                let _ = sock.write_all(&reply);
                let _ = sock.flush();
            }
        });
        Self {
            url: format!("http://127.0.0.1:{port}/catalog/v1/index.json"),
            requests,
        }
    }

    fn serving(body: String) -> Self {
        Self::start(move |_, _| {
            http(
                "200 OK",
                &[("Content-Type", "application/json"), ("ETag", "\"v1\"")],
                body.as_bytes(),
            )
        })
    }

    fn source(&self) -> Source {
        Source {
            url: self.url.clone(),
            https_only: false,
            public_key: String::new(),
        }
    }

    /// La misma dirección, pero verificando con una clave pública.
    fn source_with_key(&self, key: &str) -> Source {
        Source {
            public_key: key.to_string(),
            ..self.source()
        }
    }

    /// Sirve el catálogo en `/catalog/v1/index.json` y la firma (si hay) en `.../index.json.sig`.
    fn serving_signed(body: String, signature: Option<String>) -> Self {
        Self::start(move |req, _| {
            if req.starts_with("GET /catalog/v1/index.json.sig") {
                match &signature {
                    Some(s) => http("200 OK", &[], s.as_bytes()),
                    None => http("404 Not Found", &[], b"no hay firma"),
                }
            } else {
                http("200 OK", &[("ETag", "\"v1\"")], body.as_bytes())
            }
        })
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

/// Un puerto en el que nadie escucha: la conexión se rechaza (como sin red).
fn dead_source() -> Source {
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    Source {
        url: format!("http://127.0.0.1:{port}/catalog/v1/index.json"),
        https_only: false,
        public_key: String::new(),
    }
}

#[tokio::test]
async fn descarga_valida_y_guarda_la_cache() {
    let dir = TempDir::new();
    let server = Server::serving(one_entry());
    let state = refresh(&dir.0, &server.source()).await;
    assert_eq!(state.source, CatalogSource::Network);
    assert_eq!(state.error, None);
    let index = state.index.expect("índice");
    assert_eq!(index.entries.len(), 1);
    assert_eq!(index.entries[0].operation, CatalogOperation::Cut);
    let fetched = state.fetched_at.expect("fecha");
    assert!(fetched > 1.7e12, "ms desde 1970: {fetched}");

    // La caché se lee sin red y conserva la fecha de la descarga.
    let cached = cached_state(&dir.0, &server.source());
    assert_eq!(cached.source, CatalogSource::Cache);
    assert_eq!(cached.fetched_at, Some(fetched));
    assert_eq!(cached.index.unwrap().entries.len(), 1);
}

#[tokio::test]
async fn la_peticion_es_un_get_sin_cookies_ni_referer_ni_identificadores() {
    let dir = TempDir::new();
    let server = Server::serving(one_entry());
    refresh(&dir.0, &server.source()).await;
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let req = requests[0].to_lowercase();
    assert!(
        req.starts_with("get /catalog/v1/index.json http/1.1"),
        "{req}"
    );
    for header in ["cookie:", "referer:", "authorization:", "x-"] {
        assert!(!req.contains(header), "no debe mandar {header}: {req}");
    }
    assert!(
        req.contains(&format!("user-agent: tlaku/{}", env!("CARGO_PKG_VERSION"))),
        "{req}"
    );
    // Sin caché previa no hay validador condicional.
    assert!(!req.contains("if-none-match"), "{req}");
}

#[tokio::test]
async fn sin_conexion_se_usa_la_ultima_cache_con_su_fecha() {
    let dir = TempDir::new();
    let online = Server::serving(one_entry());
    let first = refresh(&dir.0, &online.source()).await;
    assert_eq!(first.source, CatalogSource::Network);

    let offline = refresh(&dir.0, &dead_source()).await;
    assert_eq!(offline.source, CatalogSource::Cache);
    assert_eq!(
        offline.fetched_at, first.fetched_at,
        "la fecha es la de la copia"
    );
    assert_eq!(offline.index, first.index);
    assert!(offline.error.is_some(), "debe decir que no pudo actualizar");
}

#[tokio::test]
async fn sin_conexion_y_sin_cache_no_hay_catalogo_pero_hay_motivo() {
    let dir = TempDir::new();
    let state = refresh(&dir.0, &dead_source()).await;
    assert_eq!(state.source, CatalogSource::None);
    assert!(state.index.is_none());
    assert!(state.error.is_some());
    assert!(!cache_path(&dir.0).exists());
    assert_eq!(
        cached_state(&dir.0, &dead_source()).source,
        CatalogSource::None
    );
}

#[tokio::test]
async fn un_indice_invalido_se_descarta_y_se_conserva_la_cache_buena() {
    let dir = TempDir::new();
    let good = Server::serving(one_entry());
    let first = refresh(&dir.0, &good.source()).await;

    let bad = SAMPLE.replace("\"power\": 100", "\"power\": 150");
    // Un índice «armado a mano» con potencia imposible (el compilador de CI no lo dejaría pasar).
    let mut doc: serde_json::Value = serde_json::from_str(&one_entry()).unwrap();
    doc["entries"][0]["power"] =
        serde_json::from_str::<serde_json::Value>(&bad).unwrap()["power"].clone();
    let evil = Server::serving(doc.to_string());
    let state = refresh(&dir.0, &evil.source()).await;
    assert_eq!(state.source, CatalogSource::Cache);
    assert_eq!(state.index, first.index);
    assert!(state.error.unwrap().contains("power"));
    // Y la caché en disco sigue siendo la buena.
    assert_eq!(
        read_cache(&dir.0, &good.source()).unwrap().index,
        first.index.unwrap()
    );
}

#[tokio::test]
async fn una_version_mayor_desconocida_se_rechaza_con_un_mensaje_claro() {
    let dir = TempDir::new();
    let body = r#"{"schema":"tlaku.community-materials","version":2,"generated_at":"2026-10-15","entries":[]}"#;
    let server = Server::serving(body.to_string());
    let state = refresh(&dir.0, &server.source()).await;
    assert!(state.index.is_none());
    assert!(state.error.unwrap().contains('2'));
}

#[tokio::test]
async fn una_respuesta_que_no_es_el_catalogo_se_descarta() {
    for body in ["<html>404</html>", "", "[]", "null"] {
        let dir = TempDir::new();
        let server = Server::serving(body.to_string());
        let state = refresh(&dir.0, &server.source()).await;
        assert!(state.index.is_none(), "{body}");
        assert!(state.error.is_some(), "{body}");
        assert!(
            !cache_path(&dir.0).exists(),
            "no se guarda lo inválido: {body}"
        );
    }
}

#[tokio::test]
async fn el_tamano_maximo_se_aplica_con_y_sin_content_length() {
    let big = vec![b' '; MAX_INDEX_BYTES + 1];
    // Con Content-Length: se rechaza sin bajar el cuerpo.
    let with_len = Server::start({
        let big = big.clone();
        move |_, _| http("200 OK", &[], &big)
    });
    // Sin Content-Length (cuerpo hasta cerrar): se corta al pasar el tope.
    let without_len = Server::start(move |_, _| {
        let mut out = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_vec();
        out.extend_from_slice(&big);
        out
    });
    for server in [&with_len, &without_len] {
        let dir = TempDir::new();
        let state = refresh(&dir.0, &server.source()).await;
        assert!(state.index.is_none());
        assert!(
            state.error.unwrap().contains(&MAX_INDEX_BYTES.to_string()),
            "debe mencionar el máximo"
        );
    }
}

#[tokio::test]
async fn un_error_del_sitio_deja_la_cache_y_dice_el_codigo() {
    let dir = TempDir::new();
    let ok = Server::serving(one_entry());
    refresh(&dir.0, &ok.source()).await;
    let down = Server::start(|_, _| http("503 Service Unavailable", &[], b"nope"));
    let state = refresh(&dir.0, &down.source()).await;
    assert_eq!(state.source, CatalogSource::Cache);
    assert!(state.error.unwrap().contains("503"));

    let missing = Server::start(|_, _| http("404 Not Found", &[], b"nope"));
    let fresh = TempDir::new();
    let state = refresh(&fresh.0, &missing.source()).await;
    assert!(state.index.is_none());
    assert!(state.error.unwrap().contains("404"));
}

#[tokio::test]
async fn con_etag_la_segunda_vez_pregunta_y_un_304_renueva_la_fecha() {
    let dir = TempDir::new();
    let body = one_entry();
    let server = Server::start(move |req, _| {
        if req.to_lowercase().contains("if-none-match: \"v1\"") {
            http("304 Not Modified", &[("ETag", "\"v1\"")], b"")
        } else {
            http("200 OK", &[("ETag", "\"v1\"")], body.as_bytes())
        }
    });
    let first = refresh(&dir.0, &server.source()).await;
    assert_eq!(first.source, CatalogSource::Network);
    thread::sleep(Duration::from_millis(5));
    let second = refresh(&dir.0, &server.source()).await;
    assert_eq!(second.source, CatalogSource::Network);
    assert_eq!(second.index, first.index);
    assert!(second.fetched_at > first.fetched_at, "la fecha se renueva");
    assert_eq!(second.error, None);
    assert_eq!(server.requests().len(), 2);
    // La caché guardó la fecha nueva y conserva el etag.
    let cached = read_cache(&dir.0, &server.source()).unwrap();
    assert_eq!(Some(cached.fetched_at), second.fetched_at);
    assert_eq!(cached.etag.as_deref(), Some("\"v1\""));
}

#[tokio::test]
async fn una_redireccion_a_otro_sitio_no_se_sigue() {
    let target = Server::serving(one_entry());
    let host_other = target.url.replace("127.0.0.1", "localhost");
    let redirect = Server::start(move |_, _| http("302 Found", &[("Location", &host_other)], b""));
    let dir = TempDir::new();
    let state = refresh(&dir.0, &redirect.source()).await;
    assert!(state.index.is_none());
    assert!(state.error.unwrap().contains("302"));
    assert!(
        target.requests().is_empty(),
        "no debe haber ido al otro sitio"
    );
}

#[tokio::test]
async fn una_redireccion_dentro_del_mismo_sitio_si_se_sigue() {
    let body = one_entry();
    let server = Server::start(move |req, _| {
        if req.starts_with("GET /catalog/v1/index.json") {
            http("301 Moved Permanently", &[("Location", "/moved.json")], b"")
        } else {
            http("200 OK", &[], body.as_bytes())
        }
    });
    let dir = TempDir::new();
    let state = refresh(&dir.0, &server.source()).await;
    assert_eq!(state.source, CatalogSource::Network, "{:?}", state.error);
}

#[tokio::test]
async fn solo_https_en_produccion() {
    let server = Server::serving(one_entry());
    let dir = TempDir::new();
    let strict = Source {
        https_only: true,
        ..server.source()
    };
    let state = refresh(&dir.0, &strict).await;
    assert!(state.index.is_none());
    assert!(state.error.is_some());
    assert!(
        server.requests().is_empty(),
        "http plano no debe ni conectarse"
    );
}

#[test]
fn el_destino_de_produccion_es_fijo_y_es_el_sitio_del_proyecto() {
    let site = Source::site();
    assert!(site.https_only);
    assert_eq!(site.url, format!("{SITE_URL}/{CATALOG_PATH}"));
    let url = reqwest::Url::parse(&site.url).unwrap();
    assert_eq!(url.scheme(), "https");
    assert_eq!(url.host_str(), Some("jahziel1.github.io"));
    assert!(url.query().is_none() && url.fragment().is_none());
}

#[test]
fn una_cache_danada_o_alterada_se_ignora() {
    let dir = TempDir::new();
    let source = dead_source();
    let body = one_entry();
    let write = |body: &str, fetched_at: f64| {
        let value = serde_json::json!({"fetched_at": fetched_at, "body": body});
        fs::write(cache_path(&dir.0), value.to_string()).unwrap();
    };
    write(&body, 1.7e12);
    assert!(read_cache(&dir.0, &source).is_some());

    let mut tampered: serde_json::Value = serde_json::from_str(&body).unwrap();
    tampered["entries"][0]["power"] = 500.into();
    write(&tampered.to_string(), 1.7e12);
    assert!(read_cache(&dir.0, &source).is_none(), "valores imposibles");

    write(&body, -1.0);
    assert!(read_cache(&dir.0, &source).is_none(), "fecha imposible");

    fs::write(cache_path(&dir.0), "{ no es json").unwrap();
    assert!(read_cache(&dir.0, &source).is_none());
    assert_eq!(cached_state(&dir.0, &source).source, CatalogSource::None);

    // El formato anterior (con el índice ya parseado y sin texto firmado) ya no se usa.
    let old = serde_json::json!({"fetched_at": 1.7e12, "index": serde_json::from_str::<serde_json::Value>(&body).unwrap()});
    fs::write(cache_path(&dir.0), old.to_string()).unwrap();
    assert!(read_cache(&dir.0, &source).is_none());

    let huge = vec![b' '; CACHE_MAX_BYTES + 1];
    fs::write(cache_path(&dir.0), huge).unwrap();
    assert!(read_cache(&dir.0, &source).is_none());
}

/// Comprobación manual contra el sitio real (`cargo test -p tlaku-desktop --lib -- --ignored sitio_real`):
/// el apretón TLS con las raíces del sistema funciona. Sin catálogo publicado el sitio contesta 404, y
/// eso también prueba que se llegó por HTTPS.
#[tokio::test]
#[ignore = "usa la red real"]
async fn sitio_real_responde_por_tls() {
    let dir = TempDir::new();
    let state = refresh(&dir.0, &Source::site()).await;
    match (&state.index, &state.error) {
        (Some(_), None) => assert_eq!(state.source, CatalogSource::Network),
        (None, Some(error)) => assert!(error.contains("404"), "{error}"),
        other => panic!("estado inesperado: {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Firma del catálogo
// ---------------------------------------------------------------------------

/// Catálogo y firma de prueba, hechos con una llave desechable (`fixtures/test.pub`). Para
/// regenerarlos: compilar el catálogo con `cargo run -p tlaku-doc --example community_catalog`
/// (`--date 2026-10-15`) y firmarlo con `npx tauri signer sign` (la firma queda en base64).
const SIGNED_BODY: &str = include_str!("fixtures/index.json");
const SIGNATURE: &str = include_str!("fixtures/index.json.sig");
/// Clave pública que SÍ corresponde a la firma, y otra que no.
const GOOD_KEY: &str = include_str!("fixtures/test.pub");
const OTHER_KEY: &str = include_str!("fixtures/other.pub");

fn signed_server() -> Server {
    Server::serving_signed(SIGNED_BODY.to_string(), Some(SIGNATURE.to_string()))
}

#[tokio::test]
async fn con_firma_buena_se_usa_y_se_guarda_con_su_firma() {
    let dir = TempDir::new();
    let server = signed_server();
    let source = server.source_with_key(GOOD_KEY);
    let state = refresh(&dir.0, &source).await;
    assert_eq!(state.source, CatalogSource::Network, "{:?}", state.error);
    assert_eq!(state.error, None);
    assert_eq!(state.index.unwrap().entries.len(), 1);
    // Pidió el catálogo y su firma, y nada más.
    let reqs = server.requests();
    assert_eq!(reqs.len(), 2);
    assert!(reqs[0].starts_with("GET /catalog/v1/index.json HTTP/1.1"));
    assert!(reqs[1].starts_with("GET /catalog/v1/index.json.sig HTTP/1.1"));
    // La caché guarda el texto y la firma, y se vuelve a verificar al leerla.
    assert_eq!(cached_state(&dir.0, &source).source, CatalogSource::Cache);
    let raw: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(cache_path(&dir.0)).unwrap()).unwrap();
    assert_eq!(raw["body"], SIGNED_BODY);
    assert_eq!(raw["signature"], SIGNATURE);
    // Con otra clave configurada, esa misma caché ya no vale.
    let other = server.source_with_key(OTHER_KEY);
    assert_eq!(cached_state(&dir.0, &other).source, CatalogSource::None);
}

#[tokio::test]
async fn la_clave_y_la_firma_valen_en_texto_o_en_base64() {
    use base64::Engine as _;
    let raw = |b64: &str| {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64.trim())
            .unwrap();
        String::from_utf8(bytes).unwrap()
    };
    let dir = TempDir::new();
    let server = Server::serving_signed(SIGNED_BODY.to_string(), Some(raw(SIGNATURE)));
    // Clave en el formato de dos líneas de minisign, con comentarios `#` del archivo incluidos.
    let key = format!("# comentario\n{}", raw(GOOD_KEY));
    let state = refresh(&dir.0, &server.source_with_key(&key)).await;
    assert_eq!(state.source, CatalogSource::Network, "{:?}", state.error);
    // Y la línea de la clave sola.
    let only_line = raw(GOOD_KEY).lines().nth(1).unwrap().to_string();
    let dir2 = TempDir::new();
    let state = refresh(&dir2.0, &server.source_with_key(&only_line)).await;
    assert_eq!(state.source, CatalogSource::Network, "{:?}", state.error);
}

#[tokio::test]
async fn con_firma_de_otra_clave_no_se_usa() {
    let dir = TempDir::new();
    let server = signed_server();
    let state = refresh(&dir.0, &server.source_with_key(OTHER_KEY)).await;
    assert!(state.index.is_none());
    assert_eq!(state.source, CatalogSource::None);
    let error = state.error.unwrap();
    assert!(
        error.contains("firma") || error.contains("signature"),
        "{error}"
    );
    assert!(
        !cache_path(&dir.0).exists(),
        "no se guarda lo no verificado"
    );
}

/// Firma en base64 -> texto minisign.
fn decode_signature(b64: &str) -> String {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .unwrap();
    String::from_utf8(bytes).unwrap()
}

/// Cambia un carácter de la firma propiamente dicha (línea 2 del archivo minisign).
fn flip_signature_byte(b64: &str) -> String {
    let text = decode_signature(b64);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut chars: Vec<char> = lines[1].chars().collect();
    chars[30] = if chars[30] == 'A' { 'B' } else { 'A' };
    lines[1] = chars.into_iter().collect();
    lines.join("\n") + "\n"
}

/// Cambia el comentario de confianza (lo cubre la firma global).
fn flip_trusted_comment(b64: &str) -> String {
    decode_signature(b64).replace("file:index.json", "file:otro.json")
}

#[tokio::test]
async fn una_firma_danada_o_que_no_es_firma_no_se_usa() {
    for bad in [
        "no es una firma".to_string(),
        flip_signature_byte(SIGNATURE),
        flip_trusted_comment(SIGNATURE),
        SIGNATURE[..SIGNATURE.len() / 2].to_string(),
        String::new(),
    ] {
        let dir = TempDir::new();
        let server = Server::serving_signed(SIGNED_BODY.to_string(), Some(bad.clone()));
        let state = refresh(&dir.0, &server.source_with_key(GOOD_KEY)).await;
        assert!(state.index.is_none(), "{bad}");
        assert!(state.error.is_some(), "{bad}");
        assert!(!cache_path(&dir.0).exists(), "{bad}");
    }
}

#[tokio::test]
async fn sin_firma_con_clave_configurada_no_se_usa() {
    let dir = TempDir::new();
    let server = Server::serving_signed(SIGNED_BODY.to_string(), None);
    let state = refresh(&dir.0, &server.source_with_key(GOOD_KEY)).await;
    assert!(state.index.is_none());
    let error = state.error.unwrap();
    assert!(error.contains("firma"), "aviso claro: {error}");
    assert!(!cache_path(&dir.0).exists());
}

#[tokio::test]
async fn un_catalogo_alterado_con_la_firma_original_no_se_usa_y_queda_la_cache_buena() {
    let dir = TempDir::new();
    let good = signed_server();
    let source = good.source_with_key(GOOD_KEY);
    let first = refresh(&dir.0, &source).await;
    assert_eq!(first.source, CatalogSource::Network, "{:?}", first.error);

    // Cambio mínimo y válido para el esquema (otra potencia declarada): solo la firma lo delata.
    assert!(SIGNED_BODY.contains("22 W"));
    let tampered = SIGNED_BODY.replace("22 W", "23 W");
    assert_ne!(tampered, SIGNED_BODY);
    assert!(tlaku_doc::validate_index(&tampered).is_ok());
    let evil = Server::serving_signed(tampered, Some(SIGNATURE.to_string()));
    let state = refresh(&dir.0, &evil.source_with_key(GOOD_KEY)).await;
    assert_eq!(state.source, CatalogSource::Cache);
    assert_eq!(state.index, first.index);
    assert!(state.error.unwrap().contains("firma"));
    // La caché en disco sigue siendo la buena.
    assert_eq!(
        read_cache(&dir.0, &source).unwrap().index,
        first.index.unwrap()
    );
}

#[tokio::test]
async fn sin_firma_tampoco_pisa_una_cache_firmada() {
    let dir = TempDir::new();
    let good = signed_server();
    let first = refresh(&dir.0, &good.source_with_key(GOOD_KEY)).await;
    assert_eq!(first.source, CatalogSource::Network);
    // El sitio (o quien lo suplante) ahora sirve otro catálogo válido pero sin firma.
    let unsigned = Server::serving_signed(one_entry(), None);
    let state = refresh(&dir.0, &unsigned.source_with_key(GOOD_KEY)).await;
    assert_eq!(state.source, CatalogSource::Cache);
    assert_eq!(state.index, first.index);
    assert!(state.error.is_some());
}

#[tokio::test]
async fn una_cache_alterada_en_disco_se_ignora_con_clave_configurada() {
    let dir = TempDir::new();
    let server = signed_server();
    let source = server.source_with_key(GOOD_KEY);
    refresh(&dir.0, &source).await;
    assert!(read_cache(&dir.0, &source).is_some());
    // Alguien edita la caché a mano: el texto cambia pero la firma guardada ya no corresponde.
    let mut raw: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(cache_path(&dir.0)).unwrap()).unwrap();
    raw["body"] = SIGNED_BODY.replace("22 W", "23 W").into();
    fs::write(cache_path(&dir.0), raw.to_string()).unwrap();
    assert!(read_cache(&dir.0, &source).is_none());
    // Y quitar la firma de la caché tampoco la deja pasar.
    let mut raw: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(cache_path(&dir.0)).unwrap()).unwrap();
    raw["body"] = SIGNED_BODY.into();
    raw.as_object_mut().unwrap().remove("signature");
    fs::write(cache_path(&dir.0), raw.to_string()).unwrap();
    assert!(read_cache(&dir.0, &source).is_none());
}

#[tokio::test]
async fn con_etag_y_clave_un_304_conserva_la_firma_de_la_cache() {
    let dir = TempDir::new();
    let server = Server::start(|req, _| {
        if req.starts_with("GET /catalog/v1/index.json.sig") {
            http("200 OK", &[], SIGNATURE.as_bytes())
        } else if req.to_lowercase().contains("if-none-match: \"v1\"") {
            http("304 Not Modified", &[("ETag", "\"v1\"")], b"")
        } else {
            http("200 OK", &[("ETag", "\"v1\"")], SIGNED_BODY.as_bytes())
        }
    });
    let source = server.source_with_key(GOOD_KEY);
    let first = refresh(&dir.0, &source).await;
    assert_eq!(first.source, CatalogSource::Network, "{:?}", first.error);
    let second = refresh(&dir.0, &source).await;
    assert_eq!(second.source, CatalogSource::Network);
    assert_eq!(second.error, None);
    assert_eq!(second.index, first.index);
    // La caché sigue verificándose tras el 304.
    assert!(read_cache(&dir.0, &source).is_some());
}

#[tokio::test]
async fn un_error_del_sitio_al_bajar_la_firma_deja_la_cache() {
    let dir = TempDir::new();
    let good = signed_server();
    let first = refresh(&dir.0, &good.source_with_key(GOOD_KEY)).await;
    let flaky = Server::start(|req, _| {
        if req.starts_with("GET /catalog/v1/index.json.sig") {
            http("503 Service Unavailable", &[], b"nope")
        } else {
            http("200 OK", &[], SIGNED_BODY.as_bytes())
        }
    });
    let state = refresh(&dir.0, &flaky.source_with_key(GOOD_KEY)).await;
    assert_eq!(state.source, CatalogSource::Cache);
    assert_eq!(state.index, first.index);
    assert!(state.error.unwrap().contains("503"));
}

#[tokio::test]
async fn una_firma_enorme_se_corta() {
    let dir = TempDir::new();
    let server = Server::serving_signed(SIGNED_BODY.to_string(), Some("x".repeat(100_000)));
    let state = refresh(&dir.0, &server.source_with_key(GOOD_KEY)).await;
    assert!(state.index.is_none());
    assert!(
        state
            .error
            .unwrap()
            .contains(&MAX_SIGNATURE_BYTES.to_string())
    );
}

#[tokio::test]
async fn una_clave_invalida_no_deja_usar_ningun_catalogo() {
    let dir = TempDir::new();
    let server = signed_server();
    let state = refresh(&dir.0, &server.source_with_key("esto no es una clave")).await;
    assert!(state.index.is_none());
    assert!(state.error.unwrap().contains("clave"));
    assert!(!cache_path(&dir.0).exists());
}

#[tokio::test]
async fn transicion_sin_clave_acepta_el_catalogo_sin_firma_y_no_pide_la_firma() {
    // Clave vacía o solo con comentarios (como el `catalog.pub` actual): no hay con qué verificar.
    for key in ["", "  \n", "# solo comentarios\n# otra línea\n"] {
        let dir = TempDir::new();
        let server = Server::serving_signed(SIGNED_BODY.to_string(), None);
        let state = refresh(&dir.0, &server.source_with_key(key)).await;
        assert_eq!(state.source, CatalogSource::Network, "{:?}", state.error);
        assert_eq!(state.error, None);
        assert_eq!(server.requests().len(), 1, "no pide la firma sin clave");
        assert_eq!(
            cached_state(&dir.0, &server.source_with_key(key)).source,
            CatalogSource::Cache
        );
    }
}

#[test]
fn la_clave_incluida_en_la_app_es_vacia_o_valida() {
    // Vacía (transición) o una clave minisign de verdad: nunca algo a medias que deje la app sin catálogo.
    assert!(signature::parse_public_key(CATALOG_PUBLIC_KEY).is_ok());
    // Y las fuentes de producción la usan tal cual.
    assert_eq!(Source::site().public_key, CATALOG_PUBLIC_KEY);
}
