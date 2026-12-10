//! Sincronizar el documento de una pestaña con la tablet (fase T2b-1).
//!
//! Son **mensajes del transporte**, no comandos de Tauri: `get_document`, `apply_document` y `get_device` viajan
//! por el mismo WebSocket que los comandos de la lista blanca, pero no pasan por ella (el despachador
//! los sigue rechazando) y los atiende este módulo. El servidor **no conoce el documento**: valida lo
//! que entra y sale y le pide el resto a la ventana de la computadora (evento `design://request`,
//! comando `design_remote_reply`), que es la única que toca el estado. Protocolo y razones:
//! `docs/diseno-tablet-t2.md` (sección 8) y `docs/app-api/diseno-tablet.md`.
//!
//! # Lo que la tablet nunca ve ni escribe
//!
//! - **Rutas del disco.** Al salir, el documento pierde `path` (el de la pestaña) y todas las rutas de
//!   datos: `source_path` de las imágenes, la plantilla de las imágenes variables, `csv_path` y las
//!   rutas de `sources` ([`strip_paths`]). Al entrar, un documento con **cualquier** ruta no vacía se
//!   rechaza ([`find_path`]): la tablet no tiene cómo conocerlas, así que traer una es un intento de
//!   apuntar a otro archivo. La ventana vuelve a poner las rutas que ya tenía el documento (por id de
//!   objeto) y rechaza las imágenes nuevas.
//! - **Otras pestañas.** `apply_document` solo vale para la pestaña que la conexión cargó con
//!   `get_document` (`bound`); la tablet no puede escribir en otra.
//! - **Trabajos en curso.** Si la pestaña es el origen de un trabajo, la ventana responde `job_running`.

use super::dispatch::CmdError;
use crate::mcp_bridge::protocol::{UiReply, normalize_document};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tlaku_i18n::{Locale, tr};
use tokio::sync::oneshot;

/// Evento hacia la ventana principal con una petición de la tablet.
pub const EVENT_REQUEST: &str = "design://request";
/// Cuánto espera el servidor la respuesta de la ventana.
pub const UI_TIMEOUT: Duration = Duration::from_secs(10);
/// Largo máximo de un identificador de pestaña.
const MAX_TAB_ID: usize = 128;
/// Largo máximo de la etiqueta del historial.
const MAX_LABEL_CHARS: usize = 120;

/// Los mensajes del transporte que se atienden aquí (no son comandos de Tauri).
pub const SYNC_CMDS: &[&str] = &["get_document", "apply_document", "get_device"];

/// ¿Es un mensaje de sincronización del documento?
pub fn is_sync_cmd(cmd: &str) -> bool {
    SYNC_CMDS.contains(&cmd)
}

// ---------------------------------------------------------------------------
// Enlace con la ventana
// ---------------------------------------------------------------------------

/// Error que devuelve la ventana (o el enlace con ella).
#[derive(Debug, Clone, PartialEq)]
pub struct DocError {
    pub code: String,
    pub message: String,
    pub data: Option<Value>,
}

impl DocError {
    fn internal(message: String) -> Self {
        Self {
            code: "internal".into(),
            message,
            data: None,
        }
    }
}

pub type BoxFut<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Quien le pide cosas a la ventana de la computadora (la app real, o un doble en las pruebas).
pub trait DocLink: Send + Sync + 'static {
    /// `method`: `get_document` o `tablet_apply_document`. `params` ya validados.
    fn request(&self, method: &'static str, params: Value) -> BoxFut<Result<Value, DocError>>;
}

/// Peticiones en vuelo hacia la ventana, a la espera de su respuesta.
#[derive(Default)]
pub struct DocPending {
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, oneshot::Sender<UiReply>>>,
}

impl DocPending {
    fn register(&self) -> (u64, oneshot::Receiver<UiReply>) {
        let (tx, rx) = oneshot::channel();
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);
        (id, rx)
    }

    /// Entrega la respuesta de la ventana. `false` si nadie la espera ya.
    pub fn fulfil(&self, id: u64, reply: UiReply) -> bool {
        let tx = self
            .waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        tx.is_some_and(|tx| tx.send(reply).is_ok())
    }

    fn cancel(&self, id: u64) {
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }
}

/// Enlace real: emite `design://request` a la ventana `main` y espera su respuesta.
pub struct TauriDocLink {
    pub app: AppHandle,
    pub pending: std::sync::Arc<DocPending>,
}

impl DocLink for TauriDocLink {
    fn request(&self, method: &'static str, params: Value) -> BoxFut<Result<Value, DocError>> {
        let (req, rx) = self.pending.register();
        let payload = json!({ "req": req, "method": method, "params": params });
        let sent = self.app.emit_to("main", EVENT_REQUEST, payload);
        let pending = self.pending.clone();
        Box::pin(async move {
            if let Err(e) = sent {
                pending.cancel(req);
                return Err(DocError::internal(tr!(
                    "desktop.design_remote.sync.unreachable",
                    err = e
                )));
            }
            match tokio::time::timeout(UI_TIMEOUT, rx).await {
                Ok(Ok(reply)) => match reply.error {
                    Some(e) => Err(DocError {
                        code: e.code,
                        message: e.message,
                        data: e.data,
                    }),
                    None => Ok(reply.result.unwrap_or_else(|| json!({}))),
                },
                _ => {
                    pending.cancel(req);
                    Err(DocError::internal(tr!(
                        "desktop.design_remote.sync.not_answered"
                    )))
                }
            }
        })
    }
}

// ---------------------------------------------------------------------------
// Estado de una conexión
// ---------------------------------------------------------------------------

/// Lo que recuerda el servidor de una conexión: la pestaña que cargó y el idioma de la tablet.
pub struct Conn {
    pub doc: std::sync::Arc<dyn DocLink>,
    bound: Mutex<Option<String>>,
    locale: Mutex<Locale>,
}

impl Conn {
    /// El idioma inicial es el de la computadora, hasta que la tablet salude.
    pub fn new(doc: std::sync::Arc<dyn DocLink>) -> Self {
        Self {
            doc,
            bound: Mutex::new(None),
            locale: Mutex::new(tlaku_i18n::locale()),
        }
    }

    /// Pestaña que esta conexión cargó (la única que puede cambiar).
    pub fn bound(&self) -> Option<String> {
        self.bound.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn set_bound(&self, tab: &str) {
        *self.bound.lock().unwrap_or_else(|e| e.into_inner()) = Some(tab.to_string());
    }

    pub fn locale(&self) -> Locale {
        *self.locale.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Procesa el saludo de la tablet: `{"event":"hello","lang":"en"}`. Un idioma que no se conoce se ignora.
    pub fn greet(&self, msg: &Value) {
        if let Some(l) = msg
            .get("lang")
            .and_then(Value::as_str)
            .and_then(Locale::parse)
        {
            *self.locale.lock().unwrap_or_else(|e| e.into_inner()) = l;
        }
    }
}

/// Un futuro que se sondea con el idioma de la tablet (el idioma activo es del hilo, y entre un
/// `await` y otro el hilo atiende a otras conexiones).
pub struct InLocale<F> {
    locale: Locale,
    fut: Pin<Box<F>>,
}

pub fn in_locale<F: Future>(locale: Locale, fut: F) -> InLocale<F> {
    InLocale {
        locale,
        fut: Box::pin(fut),
    }
}

impl<F: Future> Future for InLocale<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        let locale = self.locale;
        let fut = self.fut.as_mut();
        tlaku_i18n::with_locale(locale, || fut.poll(cx))
    }
}

// ---------------------------------------------------------------------------
// Rutas del disco (puro)
// ---------------------------------------------------------------------------

/// Tras `strip_paths`, ninguna ruta queda; antes de `find_path` se mira cada campo que lo sea.
fn image_kinds(doc: &mut Value) -> impl Iterator<Item = &mut Value> {
    doc.get_mut("objects")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter_map(|o| o.get_mut("kind"))
        .filter(|k| k.get("type").and_then(Value::as_str) == Some("image"))
}

/// Quita del documento todas las rutas del disco: la imagen enlazada, la plantilla de ruta de las
/// imágenes variables y las fuentes de datos (CSV). Lo que ve la tablet.
pub fn strip_paths(doc: &mut Value) {
    for kind in image_kinds(doc) {
        if let Some(o) = kind.as_object_mut() {
            o.insert("source_path".into(), json!(""));
            if let Some(v) = o.get_mut("variable").and_then(Value::as_object_mut) {
                v.insert("source".into(), json!(""));
            }
        }
    }
    if let Some(vt) = doc.get_mut("variable_text").and_then(Value::as_object_mut) {
        if vt.contains_key("csv_path") {
            vt.insert("csv_path".into(), Value::Null);
        }
        if let Some(sources) = vt.get_mut("sources").and_then(Value::as_array_mut) {
            for s in sources.iter_mut().filter_map(Value::as_object_mut) {
                s.insert("path".into(), json!(""));
            }
        }
    }
}

fn non_empty(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_some_and(|s| !s.is_empty())
}

/// Primer campo de ruta no vacío del documento (`None` si no trae ninguna). Un documento que sale de
/// la tablet no debe traer ninguna: no las conoce.
pub fn find_path(doc: &Value) -> Option<&'static str> {
    for o in doc
        .get("objects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(kind) = o.get("kind") else { continue };
        if kind.get("type").and_then(Value::as_str) != Some("image") {
            continue;
        }
        if non_empty(kind.get("source_path")) {
            return Some("source_path");
        }
        if non_empty(kind.get("variable").and_then(|v| v.get("source"))) {
            return Some("variable.source");
        }
    }
    let vt = doc.get("variable_text")?;
    if non_empty(vt.get("csv_path")) {
        return Some("csv_path");
    }
    if vt
        .get("sources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|s| non_empty(s.get("path")))
    {
        return Some("sources.path");
    }
    None
}

// ---------------------------------------------------------------------------
// Mensajes
// ---------------------------------------------------------------------------

fn err(code: &'static str, message: String) -> CmdError {
    CmdError::new(code, message, None)
}

/// Traduce el error de la ventana (o del enlace) al del canal.
fn ui_error(e: DocError) -> CmdError {
    let code = match e.code.as_str() {
        "conflict" => "conflict",
        "job_running" => "job_running",
        "not_found" => "not_found",
        "invalid" => "invalid",
        "bad_request" => "bad_request",
        _ => "internal",
    };
    CmdError::new(code, e.message, e.data)
}

fn tab_id_arg(v: Option<&Value>) -> Result<Option<String>, CmdError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= MAX_TAB_ID => {
            Ok(Some(s.clone()))
        }
        _ => Err(err("bad_args", tr!("desktop.design_remote.sync.bad_tab"))),
    }
}

/// Lo que la tablet recibe de `get_document`: solo estos campos, y el documento sin rutas.
fn sanitize_get(out: &Value) -> Result<(String, Value), CmdError> {
    let bad = || {
        err(
            "internal",
            tr!(
                "desktop.design_remote.sync.unreachable",
                err = "invalid reply"
            ),
        )
    };
    let tab = out
        .get("tab_id")
        .and_then(Value::as_str)
        .ok_or_else(bad)?
        .to_string();
    let revision = out
        .get("revision")
        .and_then(Value::as_u64)
        .ok_or_else(bad)?;
    let mut document = out
        .get("document")
        .filter(|d| d.is_object())
        .cloned()
        .ok_or_else(bad)?;
    strip_paths(&mut document);
    let mut result = json!({
        "tab_id": tab,
        "name": out.get("name").and_then(Value::as_str).unwrap_or(""),
        "revision": revision,
        "document": document,
    });
    if let Some(d) = out.get("device").filter(|d| d.is_object()) {
        result["device"] = d.clone();
    }
    Ok((tab, result))
}

/// `get_document {tab_id?}`: sin `tab_id`, la pestaña activa. La conexión queda ligada a la pestaña.
pub async fn get_document(conn: &Conn, args: Value) -> Result<Value, CmdError> {
    let tab = tab_id_arg(args.get("tab_id"))?;
    let params = tab.map_or_else(|| json!({}), |t| json!({ "tab_id": t }));
    let out = conn
        .doc
        .request("get_document", params)
        .await
        .map_err(ui_error)?;
    let (tab, result) = sanitize_get(&out)?;
    conn.set_bound(&tab);
    Ok(result)
}

/// Valida lo que manda la tablet y lo deja listo para la ventana. Pura: se prueba sin ventana.
pub fn prepare_apply(args: &Value, bound: Option<&str>) -> Result<Value, CmdError> {
    let tab = tab_id_arg(args.get("tab_id"))?
        .ok_or_else(|| err("bad_args", tr!("desktop.design_remote.sync.bad_tab")))?;
    // Solo la pestaña que la conexión cargó.
    if bound != Some(tab.as_str()) {
        return Err(err(
            "bad_request",
            tr!("desktop.design_remote.sync.not_loaded"),
        ));
    }
    let base = args
        .get("base_revision")
        .and_then(Value::as_u64)
        .ok_or_else(|| err("bad_args", tr!("desktop.design_remote.sync.bad_revision")))?;
    let label = args
        .get("label")
        .and_then(Value::as_str)
        .ok_or_else(|| err("bad_args", tr!("desktop.design_remote.sync.bad_label")))?;
    let label: String = label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_LABEL_CHARS)
        .collect();
    let document = args
        .get("document")
        .filter(|d| d.is_object())
        .ok_or_else(|| {
            err(
                "bad_args",
                tr!("desktop.design_remote.sync.missing_document"),
            )
        })?;
    let paths_rejected = |field: &str| {
        err(
            "invalid",
            tr!("desktop.design_remote.sync.paths_rejected", field = field),
        )
    };
    if let Some(field) = find_path(document) {
        return Err(paths_rejected(field));
    }
    // La misma lectura que al abrir un `.tlaku` (versión, migración, validación).
    let document = normalize_document(document).map_err(|e| {
        err(
            "invalid",
            tr!("desktop.design_remote.sync.invalid", err = e.message),
        )
    })?;
    // Normalizar no debe haber inventado una ruta (p. ej. `csv_path` desde `sources`).
    if let Some(field) = find_path(&document) {
        return Err(paths_rejected(field));
    }
    Ok(json!({
        "tab_id": tab,
        "base_revision": base,
        "label": label,
        "document": document,
    }))
}

/// `apply_document {tab_id, base_revision, document, label}` → `{revision}`.
pub async fn apply_document(conn: &Conn, args: Value) -> Result<Value, CmdError> {
    let params = prepare_apply(&args, conn.bound().as_deref())?;
    let out = conn
        .doc
        .request("tablet_apply_document", params)
        .await
        .map_err(ui_error)?;
    let revision = out.get("revision").and_then(Value::as_u64).ok_or_else(|| {
        err(
            "internal",
            tr!(
                "desktop.design_remote.sync.unreachable",
                err = "invalid reply"
            ),
        )
    })?;
    Ok(json!({ "revision": revision }))
}

/// Lo que la tablet recibe de `get_device`: el perfil activo de la computadora **sin datos de
/// conexión** (puerto, host, URL, macros, posiciones, G-code de inicio y fin; ver
/// [`crate::edit::cut_preview::scrub_device`]). Lo necesita para calcular la vista previa del corte.
/// Pura: se prueba sin ventana. Un perfil que no se lee como tal es un error interno.
pub fn sanitize_device(out: &Value) -> Result<Value, CmdError> {
    let bad = || {
        err(
            "internal",
            tr!(
                "desktop.design_remote.sync.unreachable",
                err = "invalid reply"
            ),
        )
    };
    let raw = out
        .get("device")
        .filter(|d| d.is_object())
        .ok_or_else(bad)?;
    let mut device: tlaku_doc::DeviceProfile =
        serde_json::from_value(raw.clone()).map_err(|_| bad())?;
    crate::edit::cut_preview::scrub_device(&mut device);
    Ok(json!({ "device": device }))
}

/// `get_device {}` → `{device}`: el perfil activo de la computadora, sin datos de conexión.
pub async fn get_device(conn: &Conn) -> Result<Value, CmdError> {
    let out = conn
        .doc
        .request("get_device", json!({}))
        .await
        .map_err(ui_error)?;
    sanitize_device(&out)
}

/// Atiende `get_document`, `apply_document` o `get_device`.
pub async fn handle(conn: &Conn, cmd: &str, args: Value) -> Result<Value, CmdError> {
    match cmd {
        "get_document" => get_document(conn, args).await,
        "apply_document" => apply_document(conn, args).await,
        "get_device" => get_device(conn).await,
        _ => Err(CmdError::forbidden(cmd)),
    }
}

/// El evento que recibe la tablet cuando el documento de su pestaña cambia en la computadora.
pub fn document_event(tab_id: &str, revision: u64) -> Value {
    json!({ "event": "document", "tab_id": tab_id, "revision": revision })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn doc_with_paths() -> Value {
        json!({
            "version": 2,
            "objects": [
                { "id": "a", "kind": { "type": "vector", "paths": [] } },
                { "id": "b", "kind": {
                    "type": "image", "source_path": "/Users/yo/foto.png",
                    "width_px": 2, "height_px": 2, "size_mm": [10.0, 10.0],
                    "variable": { "source": "/Users/yo/{csv:Logo}", "fit": "contain" } } },
            ],
            "layers": [],
            "variable_text": {
                "csv_path": "/Users/yo/datos.csv",
                "sources": [ { "name": "main", "path": "/Users/yo/datos.csv" } ]
            }
        })
    }

    #[test]
    fn stripping_removes_every_path_and_nothing_else() {
        let mut doc = doc_with_paths();
        assert_eq!(find_path(&doc), Some("source_path"));
        strip_paths(&mut doc);
        assert_eq!(find_path(&doc), None);
        assert!(!doc.to_string().contains("/Users/yo"));
        // Lo demás sigue ahí.
        assert_eq!(doc["objects"][1]["kind"]["width_px"], 2);
        assert_eq!(doc["objects"][1]["kind"]["variable"]["fit"], "contain");
        assert_eq!(doc["variable_text"]["sources"][0]["name"], "main");
        assert_eq!(doc["objects"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn each_path_field_is_found() {
        let base = || {
            let mut d = doc_with_paths();
            strip_paths(&mut d);
            d
        };
        let mut d = base();
        d["objects"][1]["kind"]["source_path"] = json!("/etc/passwd");
        assert_eq!(find_path(&d), Some("source_path"));
        let mut d = base();
        d["objects"][1]["kind"]["variable"]["source"] = json!("{csv:Logo}");
        assert_eq!(find_path(&d), Some("variable.source"));
        let mut d = base();
        d["variable_text"]["csv_path"] = json!("datos.csv");
        assert_eq!(find_path(&d), Some("csv_path"));
        let mut d = base();
        d["variable_text"]["sources"][0]["path"] = json!("../x.csv");
        assert_eq!(find_path(&d), Some("sources.path"));
        assert_eq!(find_path(&base()), None);
    }

    #[test]
    fn a_real_document_round_trips_through_strip_and_the_engine() {
        // Con los tipos reales: las claves que busca `strip_paths` existen de verdad.
        let text = json!({
            "version": 2,
            "objects": [{
                "id": "img", "layer": "#000000", "transform": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                "kind": { "type": "image", "source_path": "/Users/yo/foto.png",
                          "width_px": 4, "height_px": 4, "size_mm": [10.0, 10.0],
                          "variable": { "source": "{csv:Logo}", "fit": "contain" } },
                "locked": false, "hidden": false, "group": null
            }],
            "layers": [],
            "variable_text": {
                "csv_path": "/Users/yo/datos.csv",
                "sources": [{ "name": "main", "path": "/Users/yo/datos.csv" }]
            }
        })
        .to_string();
        let doc = tlaku_doc::Document::from_json(&text).unwrap();
        let mut v = serde_json::to_value(&doc).unwrap();
        assert!(find_path(&v).is_some(), "{v}");
        strip_paths(&mut v);
        assert_eq!(find_path(&v), None, "{v}");
        assert!(!v.to_string().contains("/Users/yo"), "{v}");
        // Lo que sale de la tablet sin rutas se acepta tal cual.
        let args = json!({
            "tab_id": "t1", "base_revision": 3, "label": "  dibujo   libre ", "document": v,
        });
        let ok = prepare_apply(&args, Some("t1")).unwrap();
        assert_eq!(ok["label"], "dibujo libre");
        assert_eq!(ok["base_revision"], 3);
        assert_eq!(find_path(&ok["document"]), None);
    }

    #[test]
    fn a_document_from_the_tablet_with_a_path_is_rejected() {
        let mut v = doc_with_paths();
        let args =
            |d: &Value| json!({ "tab_id": "t1", "base_revision": 0, "label": "x", "document": d });
        let e = prepare_apply(&args(&v), Some("t1")).unwrap_err();
        assert_eq!(e.code, "invalid");
        assert!(e.message.contains("source_path"), "{}", e.message);
        strip_paths(&mut v);
        // Y una ruta nueva en una fuente de datos, también.
        v["variable_text"]["sources"][0]["path"] = json!("/etc/hosts");
        assert_eq!(
            prepare_apply(&args(&v), Some("t1")).unwrap_err().code,
            "invalid"
        );
    }

    #[test]
    fn apply_only_works_on_the_loaded_tab() {
        let doc = json!({ "version": 2, "objects": [], "layers": [] });
        let args =
            |tab: &str| json!({ "tab_id": tab, "base_revision": 1, "label": "x", "document": doc });
        assert!(prepare_apply(&args("t1"), Some("t1")).is_ok());
        assert_eq!(
            prepare_apply(&args("t2"), Some("t1")).unwrap_err().code,
            "bad_request"
        );
        assert_eq!(
            prepare_apply(&args("t1"), None).unwrap_err().code,
            "bad_request"
        );
    }

    #[test]
    fn malformed_arguments_are_bad_args() {
        let doc = json!({ "version": 2, "objects": [], "layers": [] });
        for args in [
            json!({}),
            json!({ "tab_id": 7, "base_revision": 0, "label": "x", "document": doc }),
            json!({ "tab_id": "", "base_revision": 0, "label": "x", "document": doc }),
            json!({ "tab_id": "t1", "base_revision": -1, "label": "x", "document": doc }),
            json!({ "tab_id": "t1", "base_revision": "0", "label": "x", "document": doc }),
            json!({ "tab_id": "t1", "base_revision": 0, "label": 5, "document": doc }),
            json!({ "tab_id": "t1", "base_revision": 0, "label": "x", "document": [] }),
            json!({ "tab_id": "t1", "base_revision": 0, "label": "x" }),
        ] {
            let e = prepare_apply(&args, Some("t1")).unwrap_err();
            assert!(
                matches!(e.code, "bad_args" | "bad_request"),
                "{args}: {e:?}"
            );
        }
        // Un documento que el motor no lee.
        let e = prepare_apply(
            &json!({ "tab_id": "t1", "base_revision": 0, "label": "x", "document": { "version": 99 } }),
            Some("t1"),
        )
        .unwrap_err();
        assert_eq!(e.code, "invalid");
    }

    #[test]
    fn the_label_is_cleaned_and_cut() {
        let doc = json!({ "version": 2, "objects": [], "layers": [] });
        let long = "ab ".repeat(200);
        let ok = prepare_apply(
            &json!({ "tab_id": "t1", "base_revision": 0, "label": long, "document": doc }),
            Some("t1"),
        )
        .unwrap();
        assert_eq!(
            ok["label"].as_str().unwrap().chars().count(),
            MAX_LABEL_CHARS
        );
    }

    #[test]
    fn get_reply_is_whitelisted_and_pathless() {
        let out = json!({
            "tab_id": "t1", "name": "plano.tlaku", "path": "/Users/yo/plano.tlaku",
            "revision": 4, "document": doc_with_paths(), "extra": "no",
            "device": { "id": "d", "name": "Láser", "bed": [400.0, 400.0], "origin": "bottom_left" },
        });
        let (tab, r) = sanitize_get(&out).unwrap();
        assert_eq!(tab, "t1");
        assert!(r.get("path").is_none() && r.get("extra").is_none());
        assert_eq!(r["revision"], 4);
        assert_eq!(r["device"]["bed"][0], 400.0);
        assert!(!r.to_string().contains("/Users/yo"), "{r}");
        for bad in [
            json!({}),
            json!({ "tab_id": "t", "revision": 1 }),
            json!({ "tab_id": "t", "revision": -1, "document": {} }),
        ] {
            assert_eq!(sanitize_get(&bad).unwrap_err().code, "internal");
        }
    }

    /// Un perfil con todo lo que no debe salir: conexión por red, macros, posiciones, G-code, `.cor`.
    pub(crate) fn dirty_device_json() -> Value {
        let mut d = tlaku_doc::DeviceProfile {
            id: "d1".into(),
            name: "Mi láser".into(),
            bed: [400.0, 300.0],
            connection: tlaku_doc::Connection::Tcp {
                host: "192.168.1.77".into(),
                port: 23,
            },
            ..tlaku_doc::DeviceProfile::default()
        };
        d.macros.push(tlaku_doc::Macro {
            name: "secreto".into(),
            gcode: "M3 S1000".into(),
            confirm: false,
        });
        d.positions.push(tlaku_doc::SavedPosition {
            name: "casa".into(),
            x: 1.0,
            y: 2.0,
        });
        d.start_gcode = "G21 ; mi-inicio".into();
        d.end_gcode = "M5 ; mi-fin".into();
        d.galvo.correction.cor_file = Some("/Users/yo/Secreto/lente.cor".into());
        serde_json::to_value(d).unwrap()
    }

    #[test]
    fn get_device_never_lets_connection_data_out() {
        let r = sanitize_device(&json!({ "device": dirty_device_json(), "otro": "no" })).unwrap();
        let text = r.to_string();
        for leaked in [
            "192.168.1.77",
            "secreto",
            "M3 S1000",
            "casa",
            "mi-inicio",
            "mi-fin",
            "/Users/yo",
            "lente.cor",
        ] {
            assert!(!text.contains(leaked), "{leaked} salió: {text}");
        }
        assert!(r.get("otro").is_none());
        // Pero sigue siendo el perfil de la máquina: la cama y el resto sirven al cálculo.
        assert_eq!(r["device"]["bed"][1], 300.0);
        assert_eq!(r["device"]["connection"]["type"], "serial");
        let back: tlaku_doc::DeviceProfile = serde_json::from_value(r["device"].clone()).unwrap();
        assert_eq!(back.id, "d1");
        // Lo que no es un perfil es un error interno, no un perfil a medias.
        for bad in [json!({}), json!({ "device": 5 }), json!({ "device": {} })] {
            assert_eq!(sanitize_device(&bad).unwrap_err().code, "internal");
        }
    }

    #[test]
    fn every_device_field_has_been_reviewed_for_leaks() {
        // Si alguien agrega un campo al perfil, esta prueba obliga a decidir si puede salir hacia la
        // tablet (y, si no, a limpiarlo en `scrub_device`).
        let v = serde_json::to_value(tlaku_doc::DeviceProfile::default()).unwrap();
        let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        keys.sort_unstable();
        let mut known = vec![
            "id",
            "name",
            "kind",
            "dialect",
            "bed",
            "origin",
            "s_max",
            "power_mode",
            "accel",
            "max_rate",
            "rapid_rate",
            "baud",
            "rx_buffer",
            "start_gcode",
            "end_gcode",
            "return_to_origin",
            "z_axis",
            "z_invert",
            "rotary",
            "scan_offsets",
            "scan_initial_offset",
            "connection",
            "macros",
            "positions",
            "laser2",
            "u_axis",
            "ruida",
            "lhymicro",
            "galvo",
            "feeder",
            "is_default",
            "icon",
            "pointer_offset",
            "speed_unit",
            "swap_xy",
            "home_on_connect",
            "no_dtr_reset",
            "sync_streaming",
            "u_offset",
            "laser_watts",
        ];
        known.sort_unstable();
        assert_eq!(
            keys, known,
            "campo nuevo en DeviceProfile: revisa `scrub_device`"
        );
    }

    #[test]
    fn window_errors_keep_their_code_and_data() {
        let e = ui_error(DocError {
            code: "conflict".into(),
            message: "m".into(),
            data: Some(json!({ "current_revision": 9 })),
        });
        assert_eq!(e.code, "conflict");
        assert_eq!(e.data.unwrap()["current_revision"], 9);
        for (c, expected) in [
            ("job_running", "job_running"),
            ("not_found", "not_found"),
            ("invalid", "invalid"),
            ("live_disabled", "internal"),
            ("¿?", "internal"),
        ] {
            let e = ui_error(DocError {
                code: c.into(),
                message: String::new(),
                data: None,
            });
            assert_eq!(e.code, expected);
        }
    }

    #[test]
    fn a_future_keeps_the_tablets_language_across_awaits_and_other_tasks() {
        // En un hilo que atiende varias conexiones, el idioma del hilo cambia entre un `await` y otro.
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async {
            let en = tokio::spawn(in_locale(Locale::En, async {
                let before = tlaku_i18n::locale();
                tokio::task::yield_now().await;
                (before, tlaku_i18n::locale())
            }));
            let es = tokio::spawn(in_locale(Locale::Es, async {
                tokio::task::yield_now().await;
                tlaku_i18n::locale()
            }));
            assert_eq!(en.await.unwrap(), (Locale::En, Locale::En));
            assert_eq!(es.await.unwrap(), Locale::Es);
        });
    }

    #[test]
    fn the_greeting_sets_a_known_language_only() {
        struct Never;
        impl DocLink for Never {
            fn request(&self, _: &'static str, _: Value) -> BoxFut<Result<Value, DocError>> {
                Box::pin(async { Err(DocError::internal(String::new())) })
            }
        }
        let c = Conn::new(std::sync::Arc::new(Never));
        c.greet(&json!({ "event": "hello", "lang": "en" }));
        assert_eq!(c.locale(), Locale::En);
        c.greet(&json!({ "event": "hello", "lang": "fr" }));
        assert_eq!(c.locale(), Locale::En);
        c.greet(&json!({ "event": "hello", "lang": "es-MX" }));
        assert_eq!(c.locale(), Locale::Es);
    }
}
