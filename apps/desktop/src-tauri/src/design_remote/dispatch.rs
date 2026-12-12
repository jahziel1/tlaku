//! Despachador con **lista blanca** de los comandos que puede llamar una tablet de diseño.
//!
//! Un cliente de diseño solo puede pedir **cálculo puro de edición**: entra geometría o texto, sale
//! geometría o texto. Nada de máquina, de archivos del disco, de preferencias, del actualizador ni
//! de la automatización. La lista es cerrada ([`ALLOWED`]) y se decide por nombre exacto: lo que no
//! está se rechaza con `forbidden` **aquí, en el servidor**; no basta con ocultar botones.
//!
//! Cada comando permitido llama a **la misma función** que el comando de Tauri del mismo nombre
//! (`edit::*`), así que la tablet y la ventana de la PC no pueden divergir. Los argumentos llegan
//! con las mismas claves que recibiría `invoke`.
//!
//! # Criterios para entrar en la lista
//!
//! 1. No recibe una ruta ni lee o escribe el disco (`trace_image` recibe una ruta: queda fuera; la
//!    tablet usa `trace_image_bytes`, que recibe los bytes, con tope de tamaño y sin tocar el disco).
//! 2. No toca estado global de la app: preferencias, biblioteca de materiales, idioma del motor.
//! 3. No habla con la máquina ni con la red.
//! 4. Devuelve lo que calcula; no deja nada guardado.
//!
//! Criterios de la vista previa del corte (`design_cut_preview`, T2c-B): `compute_job` **no** entra
//! (lee la posición del cabezal de la máquina y acepta imágenes por ruta). Entra su versión pura,
//! con punto de partida fijo, sin leer estado de la máquina, que **omite** las imágenes enlazadas y
//! borra toda ruta y todo dato de conexión del perfil, con tope de tamaño, un cálculo a la vez y
//! tiempo máximo (`edit/cut_preview.rs`). El perfil de la máquina llega por el mensaje del
//! transporte `get_device` (`docsync.rs`), que no es un comando y tampoco está en esta lista.
//!
//! Scripts (`script_inspect`, `script_run`; S3-B): entran porque son cálculo puro sobre texto y un
//! diseño, sin rutas ni disco, y corren en un proceso hijo con plazo (`script/remote.rs`: tope de
//! tamaño de la petición y el mismo semáforo de «un script a la vez» que la ventana de la PC). El
//! motor solo **propone**: la tablet muestra la propuesta y es ella quien aplica o descarta.
//!
//! Agregar un comando exige editar [`ALLOWED`], su brazo en [`dispatch`] y la lista fija de la
//! prueba `the_list_is_exactly_this`: tres sitios a propósito.

use crate::edit;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::future::Future;
use tlaku_core::Rgb;
use tlaku_doc::{BezPath, DesignObject, Document, TextObject};
use tlaku_i18n::tr;

/// Comandos de Tauri que puede llamar un cliente de diseño. Cerrada: ver la nota del módulo.
pub const ALLOWED: &[&str] = &[
    "freehand_fit",
    "recognize_shape",
    "geometry_op",
    "shape_op",
    "warp_objects",
    "hull_outline",
    "tangent_circles",
    "text_outline",
    "font_capabilities",
    "list_fonts",
    "generate_code",
    "list_generators",
    "generate_part",
    "review_design",
    "trace_image_bytes",
    "design_cut_preview",
    "script_inspect",
    "script_run",
];

/// ¿Puede un cliente de diseño llamar a este comando?
pub fn is_allowed(cmd: &str) -> bool {
    ALLOWED.contains(&cmd)
}

/// Error de un comando, tal como viaja por el WebSocket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CmdError {
    /// `forbidden` (fuera de la lista), `bad_args` (los argumentos no encajan) o `failed` (el
    /// comando falló; `message` es su texto, ya en el idioma de la app). Los mensajes de
    /// sincronización del documento (`docsync`) añaden `conflict`, `job_running`, `not_found`,
    /// `invalid`, `bad_request` e `internal`.
    pub code: &'static str,
    pub message: String,
    /// Datos del error (en `conflict`, `{ current_revision }`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl CmdError {
    pub fn new(code: &'static str, message: String, data: Option<Value>) -> Self {
        Self {
            code,
            message,
            data,
        }
    }

    pub fn forbidden(cmd: &str) -> Self {
        Self::new(
            "forbidden",
            tr!(
                "desktop.design_remote.forbidden",
                cmd = cmd.chars().take(64).collect::<String>()
            ),
            None,
        )
    }

    fn bad_args(cmd: &str, e: &serde_json::Error) -> Self {
        Self::new(
            "bad_args",
            tr!("desktop.design_remote.bad_args", cmd = cmd, err = e),
            None,
        )
    }

    fn failed(message: String) -> Self {
        Self::new("failed", message, None)
    }
}

/// Ejecuta `f` con los argumentos ya leídos y devuelve el resultado como JSON.
async fn call<A, R, F, Fut>(cmd: &str, args: Value, f: F) -> Result<Value, CmdError>
where
    A: DeserializeOwned,
    R: Serialize,
    F: FnOnce(A) -> Fut,
    Fut: Future<Output = Result<R, String>>,
{
    // Un comando sin argumentos puede llegar sin `args` (o con `null`): equivale a `{}`.
    let args = if args.is_null() {
        Value::Object(Default::default())
    } else {
        args
    };
    let parsed: A = serde_json::from_value(args).map_err(|e| CmdError::bad_args(cmd, &e))?;
    let out = f(parsed).await.map_err(CmdError::failed)?;
    serde_json::to_value(out).map_err(|e| CmdError::failed(e.to_string()))
}

// ---------------------------------------------------------------------------
// Argumentos (mismas claves que el `invoke` de cada comando)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct FreehandArgs {
    points: Vec<[f64; 2]>,
    #[serde(default)]
    neighbors: Vec<DesignObject>,
    options: edit::freehand::FreehandFitOptions,
}

#[derive(Deserialize)]
struct RecognizeArgs {
    points: Vec<[f64; 2]>,
    #[serde(default)]
    options: Option<edit::recognize::RecognizeShapeOptions>,
}

#[derive(Deserialize)]
struct GeometryArgs {
    op: edit::geometry::GeometryOp,
    objects: Vec<DesignObject>,
    distance: Option<f64>,
    join: Option<edit::geometry::JoinStyle>,
    tolerance: Option<f64>,
}

#[derive(Deserialize)]
struct ShapeArgs {
    op: edit::shape_ops::ShapeOp,
    objects: Vec<DesignObject>,
    params: Option<edit::shape_ops::ShapeParams>,
}

#[derive(Deserialize)]
struct WarpArgs {
    objects: Vec<DesignObject>,
    bounds: [[f64; 2]; 2],
    envelope: edit::design::EnvelopeArg,
    tolerance: Option<f64>,
}

#[derive(Deserialize)]
struct HullArgs {
    objects: Vec<DesignObject>,
    max_edge: Option<f64>,
    layer: Option<Rgb>,
}

#[derive(Deserialize)]
struct TangentArgs {
    objects: Vec<DesignObject>,
    radius: Option<f64>,
}

#[derive(Deserialize)]
struct TextOutlineArgs {
    text: TextObject,
    path: Option<BezPath>,
}

#[derive(Deserialize)]
struct CapabilitiesArgs {
    text: TextObject,
}

#[derive(Deserialize)]
struct CodeArgs {
    spec: tlaku_codes::CodeSpec,
}

#[derive(Deserialize)]
struct PartArgs {
    generator: String,
    params: Value,
    max_width_mm: Option<f64>,
    gap_mm: Option<f64>,
}

#[derive(Deserialize)]
struct ReviewArgs {
    doc: Document,
    bed: [f64; 2],
    options: Option<edit::review::ReviewOptions>,
}

#[derive(Deserialize)]
struct TraceBytesArgs {
    /// PNG o JPEG en base64 (con tope de tamaño; nunca una ruta).
    data: String,
    settings: tlaku_trace::TraceSettings,
    size_mm: [f64; 2],
}

#[derive(Deserialize)]
struct CutPreviewArgs {
    doc: Document,
    /// El perfil que la tablet pidió con `get_device` (ya sin datos de conexión; se vuelve a limpiar).
    device: tlaku_doc::DeviceProfile,
    options: tlaku_doc::JobOptions,
}

#[derive(Deserialize)]
struct ScriptInspectArgs {
    /// El código del script (texto; nunca una ruta).
    source: String,
}

#[derive(Deserialize)]
struct ScriptRunArgs {
    source: String,
    document: Document,
    #[serde(default)]
    selection: Vec<String>,
    values: Option<serde_json::Map<String, Value>>,
    /// Cama de la máquina activa que la tablet ya conoce (`tlaku.doc.bed_mm`); solo dos números.
    #[serde(default)]
    bed_mm: Option<[f64; 2]>,
}

#[derive(Deserialize)]
struct NoArgs {}

// ---------------------------------------------------------------------------
// Despacho
// ---------------------------------------------------------------------------

/// Ejecuta `cmd` si está en la lista blanca; si no, `forbidden` sin tocar los argumentos.
pub async fn dispatch(cmd: &str, args: Value) -> Result<Value, CmdError> {
    if !is_allowed(cmd) {
        return Err(CmdError::forbidden(cmd));
    }
    match cmd {
        "freehand_fit" => {
            call(cmd, args, |a: FreehandArgs| {
                edit::freehand::freehand_fit(a.points, a.neighbors, a.options)
            })
            .await
        }
        "recognize_shape" => {
            call(cmd, args, |a: RecognizeArgs| {
                edit::recognize::recognize_shape(a.points, a.options)
            })
            .await
        }
        "geometry_op" => {
            call(cmd, args, |a: GeometryArgs| {
                edit::geometry::geometry_op(a.op, a.objects, a.distance, a.join, a.tolerance)
            })
            .await
        }
        "shape_op" => {
            call(cmd, args, |a: ShapeArgs| {
                edit::shape_ops::shape_op(a.op, a.objects, a.params)
            })
            .await
        }
        "warp_objects" => {
            call(cmd, args, |a: WarpArgs| {
                edit::design::warp_objects(a.objects, a.bounds, a.envelope, a.tolerance)
            })
            .await
        }
        "hull_outline" => {
            call(cmd, args, |a: HullArgs| {
                edit::design::hull_outline(a.objects, a.max_edge, a.layer)
            })
            .await
        }
        "tangent_circles" => {
            call(cmd, args, |a: TangentArgs| {
                edit::design::tangent_circles(a.objects, a.radius)
            })
            .await
        }
        "text_outline" => {
            call(cmd, args, |a: TextOutlineArgs| {
                edit::text::text_outline(a.text, a.path)
            })
            .await
        }
        "font_capabilities" => {
            call(cmd, args, |a: CapabilitiesArgs| {
                edit::text::font_capabilities(a.text)
            })
            .await
        }
        "list_fonts" => call(cmd, args, |_: NoArgs| edit::text::list_fonts()).await,
        "generate_code" => call(cmd, args, |a: CodeArgs| edit::codes::generate_code(a.spec)).await,
        "list_generators" => {
            call(cmd, args, |_: NoArgs| async {
                Ok::<_, String>(edit::parts::list_generators())
            })
            .await
        }
        "generate_part" => {
            call(cmd, args, |a: PartArgs| async move {
                edit::parts::generate_part(a.generator, a.params, a.max_width_mm, a.gap_mm)
            })
            .await
        }
        "review_design" => {
            call(cmd, args, |a: ReviewArgs| {
                edit::review::review_design(a.doc, a.bed, a.options)
            })
            .await
        }
        "trace_image_bytes" => {
            call(cmd, args, |a: TraceBytesArgs| {
                edit::trace::trace_image_bytes(a.data, a.settings, a.size_mm)
            })
            .await
        }
        "design_cut_preview" => {
            call(cmd, args, |a: CutPreviewArgs| {
                edit::cut_preview::design_cut_preview(a.doc, a.device, a.options)
            })
            .await
        }
        "script_inspect" => {
            call(cmd, args, |a: ScriptInspectArgs| {
                crate::script::remote::inspect(a.source)
            })
            .await
        }
        "script_run" => {
            call(cmd, args, |a: ScriptRunArgs| {
                crate::script::remote::run(a.source, a.document, a.selection, a.values, a.bed_mm)
            })
            .await
        }
        // Inalcanzable mientras `ALLOWED` y este `match` estén de acuerdo; la prueba
        // `every_allowed_command_has_an_arm` lo vigila.
        _ => Err(CmdError::forbidden(cmd)),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// Nombres de los comandos registrados en `generate_handler!` (el último segmento de cada
    /// ruta). Se leen del código fuente, así un comando nuevo entra solo a la prueba.
    pub(crate) fn registered_commands() -> Vec<String> {
        let lib = include_str!("../lib.rs");
        let start = lib
            .find("generate_handler![")
            .expect("lib.rs debe registrar los comandos");
        let body = &lib[start + "generate_handler![".len()..];
        let end = body.find("])").expect("generate_handler! cierra con ])");
        body[..end]
            .lines()
            .map(|l| l.split("//").next().unwrap_or("").trim())
            .filter(|l| !l.is_empty())
            .flat_map(|l| l.split(','))
            .map(str::trim)
            .filter(|n| !n.is_empty() && !n.starts_with("#["))
            .map(|n| n.rsplit("::").next().unwrap_or(n).to_string())
            .collect()
    }

    fn block_on<T>(f: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn the_registry_is_read_correctly() {
        let all = registered_commands();
        assert!(
            all.len() > 150,
            "se esperaban muchos comandos: {}",
            all.len()
        );
        for known in ["connect", "start_job", "freehand_fit", "save_preferences"] {
            assert!(all.iter().any(|n| n == known), "falta {known}");
        }
    }

    #[test]
    fn the_list_is_exactly_this() {
        // Lista fija a propósito: ampliarla exige cambiar esto y que lo vea la revisión.
        assert_eq!(
            ALLOWED,
            [
                "freehand_fit",
                "recognize_shape",
                "geometry_op",
                "shape_op",
                "warp_objects",
                "hull_outline",
                "tangent_circles",
                "text_outline",
                "font_capabilities",
                "list_fonts",
                "generate_code",
                "list_generators",
                "generate_part",
                "review_design",
                "trace_image_bytes",
                "design_cut_preview",
                "script_inspect",
                "script_run",
            ]
        );
    }

    #[test]
    fn only_registered_commands_are_allowed() {
        let all = registered_commands();
        for name in ALLOWED {
            assert!(
                all.iter().any(|n| n == name),
                "{name} está en la lista blanca pero no es un comando registrado"
            );
        }
    }

    #[test]
    fn every_registered_command_outside_the_list_is_rejected() {
        let all = registered_commands();
        let mut rejected = 0;
        for name in &all {
            if ALLOWED.contains(&name.as_str()) {
                assert!(is_allowed(name));
                continue;
            }
            assert!(!is_allowed(name), "{name} no debía pasar");
            let err = block_on(dispatch(name, json!({}))).expect_err(name);
            assert_eq!(err.code, "forbidden", "{name}");
            assert!(err.message.contains(name.as_str()), "{}", err.message);
            rejected += 1;
        }
        assert_eq!(rejected, all.len() - ALLOWED.len());
    }

    #[test]
    fn machine_files_and_global_commands_are_never_allowed() {
        // Una lista de lo más delicado, por si alguien afloja `ALLOWED` sin darse cuenta.
        let never = [
            // máquina
            "connect",
            "disconnect",
            "machine_command",
            "machine_realtime",
            "jog",
            "jog_to",
            "jog_axis",
            "jog_axis_to",
            "start_job",
            "pause_job",
            "resume_job",
            "cancel_job",
            "frame_job",
            "frame_hull",
            "fire_test",
            "set_override",
            "probe_touch",
            "probe_port",
            "list_ports",
            "simulate_fault",
            "continue_job",
            "continue_frame",
            "galvo_red_run",
            "galvo_red_light",
            "galvo_frame",
            "ruida_file_run",
            "ruida_settings_apply",
            "lhy_home",
            "rotary_test",
            "material_test",
            // calcular y exportar trabajos / escribir archivos
            "compute_job",
            "job_link_warning",
            "tonal_preview",
            "list_devices",
            "save_device",
            "export_gcode",
            "export_design_file",
            "print_design",
            "save_project",
            "load_project",
            "import_file",
            "import_file_with",
            "trace_image",
            "save_processed_image",
            "vectors_to_bitmap",
            "import_shx_fonts",
            "read_csv",
            "probe_images",
            "read_lbdev",
            "art_import_svg",
            "paths_exist",
            // preferencias, respaldos, versiones, historial y plantillas
            "load_preferences",
            "save_preferences",
            "import_preferences",
            "export_preferences",
            "import_user_bundle",
            "export_user_bundle",
            "backup_run",
            "backup_config_set",
            "autosave_write",
            "autosave_read",
            "versions_read",
            "versions_delete",
            "versions_clear",
            "job_history_load",
            "job_history_clear",
            "save_template",
            "load_template",
            "save_material_library",
            "set_engine_locale",
            // control remoto, automatización y ventanas
            "remote_configure",
            "remote_regenerate",
            "remote_kick",
            "remote_start_result",
            "automation_configure",
            "new_window",
            "live_window_open",
            "mcp_launch_info",
            "design_remote_configure",
            "design_remote_status",
            "design_remote_new_code",
            "design_remote_kick",
            "design_remote_reply",
            "design_remote_document_changed",
            "mcp_bridge_configure",
            "mcp_bridge_reply",
            // actualizador y cámara (red y dispositivos)
            "fetch_camera_frame",
            "save_camera_setup",
            "community_catalog_refresh",
        ];
        for name in never {
            assert!(
                !is_allowed(name),
                "{name} jamás debe estar en la lista blanca"
            );
        }
        // Y ninguna entrada de la lista menciona máquina, archivos ni ajustes globales.
        for name in ALLOWED {
            for bad in [
                "machine",
                "job",
                "jog",
                "connect",
                "port",
                "save",
                "load",
                "import",
                "export",
                "read_",
                "write",
                "pref",
                "autosave",
                "backup",
                "version",
                "remote",
                "update",
                "automation",
                "camera",
                "ruida",
                "galvo",
                "lhy",
                "file",
                "path",
                "locale",
            ] {
                assert!(!name.contains(bad), "{name} huele a «{bad}»");
            }
        }
    }

    #[test]
    fn near_misses_and_case_tricks_are_rejected() {
        for name in [
            "",
            " ",
            "Freehand_Fit",
            "freehand_fit ",
            " freehand_fit",
            "freehand_fit\0",
            "geometry_op/../connect",
            "invoke",
            "plugin:dialog|open",
            "get_document",
            "apply_document",
            "tablet_apply_document",
            "get_device",
            "status",
            "open_path",
            "ping",
        ] {
            let err = block_on(dispatch(name, json!({}))).unwrap_err();
            assert_eq!(err.code, "forbidden", "{name:?}");
        }
    }

    #[test]
    fn every_allowed_command_has_an_arm() {
        // Con `{}` ningún comando puede ser «forbidden»: o corre o se queja de sus argumentos.
        for name in ALLOWED {
            match block_on(dispatch(name, json!({}))) {
                Ok(_) => {}
                Err(e) => assert_eq!(e.code, "bad_args", "{name}: {e:?}"),
            }
        }
    }

    #[test]
    fn allowed_commands_run_the_real_function() {
        let out = block_on(dispatch("list_generators", Value::Null)).unwrap();
        assert!(out.as_array().is_some_and(|a| !a.is_empty()));
        let out = block_on(dispatch(
            "freehand_fit",
            json!({
                "points": [[0.0, 0.0], [5.0, 0.0], [10.0, 0.0]],
                "options": { "tolerance": 0.1 }
            }),
        ))
        .unwrap();
        assert!(out.get("path").is_some(), "{out}");
        let circle: Vec<[f64; 2]> = (0..80)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 80.0;
                [30.0 + 12.0 * a.cos(), 20.0 + 12.0 * a.sin()]
            })
            .collect();
        let out = block_on(dispatch("recognize_shape", json!({ "points": circle }))).unwrap();
        assert_eq!(out["kind"], "circle", "{out}");
        let out = block_on(dispatch(
            "recognize_shape",
            json!({ "points": circle, "options": { "max_rel_error": 0.000001 } }),
        ))
        .unwrap();
        assert!(out.is_null(), "{out}");
        let out = block_on(dispatch("recognize_shape", json!({ "points": [[0, 0]] }))).unwrap();
        assert!(out.is_null());
        let out = block_on(dispatch("recognize_shape", json!({ "puntos": [] }))).unwrap_err();
        assert_eq!(out.code, "bad_args");
        let out = block_on(dispatch(
            "generate_part",
            json!({ "generator": "no_existe", "params": {} }),
        ))
        .unwrap_err();
        assert_eq!(out.code, "failed");
        let out = block_on(dispatch("generate_code", json!({ "spec": 7 }))).unwrap_err();
        assert_eq!(out.code, "bad_args");
    }
}
