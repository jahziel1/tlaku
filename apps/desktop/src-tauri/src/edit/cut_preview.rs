//! Vista previa del trabajo para una tablet de diseño (fase T2c-B): `design_cut_preview`.
//!
//! Es el cálculo de `compute_job` (recorridos de corte y grabado, orden y tiempo estimado) **sin
//! nada que dependa de la máquina ni del disco**, para que pueda estar en la lista blanca de
//! `design_remote/dispatch.rs`:
//!
//! - **Punto de partida fijo.** `compute_job` lee la posición del cabezal (`state.head()`); aquí
//!   no hay estado: se calcula siempre con origen absoluto y sin cabezal (`start_from = absolute`,
//!   sin origen del usuario, sin transformación de Print & Cut ni tramos).
//! - **Sin rutas del disco.** Las imágenes enlazadas se **omiten** (se cuentan en `omitted_images`
//!   y la tablet avisa); las rutas de los datos variables y la tabla `.cor` del galvo se borran.
//! - **Sin datos de conexión.** El perfil se limpia con [`scrub_device`] (la misma función con la
//!   que el servidor responde `get_device`): puerto, host, URL, macros, posiciones guardadas,
//!   G-code de inicio y fin.
//! - **Límites.** Tamaño del diseño ([`MAX_OBJECTS`], [`MAX_WEIGHT`]), un solo cálculo a la vez
//!   ([`BUSY`]) y un tope de tiempo de espera ([`TIMEOUT`]).

use serde::Serialize;
use std::time::Duration;
use tlaku_doc::{
    Connection, DeviceProfile, Document, JobOptions, JobPreview, ObjectKind, RuidaSettings,
    StartFrom,
};
use tlaku_i18n::tr;
use tokio::sync::Semaphore;

/// Objetos máximos del diseño.
pub const MAX_OBJECTS: usize = 5_000;
/// Peso máximo: segmentos de curva de todos los objetos, multiplicados por sus copias virtuales.
pub const MAX_WEIGHT: usize = 1_000_000;
/// Cuánto se espera el cálculo antes de rendirse (el hilo termina solo; mientras, no entra otro).
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// Un solo cálculo de vista previa a la vez en toda la app: un cálculo lento no se acumula.
static BUSY: Semaphore = Semaphore::const_new(1);

/// Lo que recibe la tablet: el recorrido y cuánto se dejó fuera.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DesignCutPreview {
    pub preview: JobPreview,
    /// Imágenes enlazadas que no entraron al cálculo (la tablet no tiene sus archivos).
    pub omitted_images: u32,
}

/// Quita del perfil todo lo que identifica la conexión o la instalación y que el cálculo de la vista
/// previa no usa: cómo se conecta (puerto, host, URL), macros, posiciones guardadas, G-code de inicio
/// y fin, el G-code del alimentador, la tabla `.cor` del galvo y el byte de ofuscación de Ruida.
/// Lo demás (cama, velocidades, dialecto, galvo...) es lo que necesita el cálculo.
pub fn scrub_device(d: &mut DeviceProfile) {
    d.connection = Connection::Serial;
    d.macros.clear();
    d.positions.clear();
    d.start_gcode.clear();
    d.end_gcode.clear();
    d.feeder.feed_gcode.clear();
    d.galvo.correction.cor_file = None;
    d.ruida = RuidaSettings {
        magic: None,
        ..d.ruida.clone()
    };
}

/// Lo que entra al cálculo, ya limpio.
#[derive(Debug)]
pub struct Prepared {
    pub doc: Document,
    pub device: DeviceProfile,
    pub options: JobOptions,
    pub omitted_images: u32,
}

/// Peso de un diseño para el tope de tamaño: segmentos de curva por copias virtuales.
pub(crate) fn weight(doc: &Document) -> usize {
    doc.objects
        .iter()
        .map(|o| {
            let segs = match &o.kind {
                ObjectKind::Vector(v) => v.paths.iter().map(|p| p.0.len()).sum::<usize>(),
                ObjectKind::Text(t) => t.outline.iter().map(|p| p.0.len()).sum::<usize>(),
                ObjectKind::Image(_) => 0,
            };
            let copies = o.virtual_copies().map_or(1, |c| c.len().max(1));
            segs.max(1).saturating_mul(copies)
        })
        .fold(0usize, usize::saturating_add)
}

/// Valida los límites y deja el trabajo sin rutas, sin datos de conexión y con el punto de partida
/// fijo. Pura: se prueba sin ventana ni hilos.
pub fn prepare(
    mut doc: Document,
    mut device: DeviceProfile,
    mut options: JobOptions,
) -> Result<Prepared, String> {
    if doc.objects.len() > MAX_OBJECTS {
        return Err(too_big());
    }
    // Las imágenes enlazadas se omiten (leerlas sería leer el disco de la computadora).
    let before = doc.objects.len();
    doc.objects
        .retain(|o| !matches!(o.kind, ObjectKind::Image(_)));
    let omitted_images = u32::try_from(before - doc.objects.len()).unwrap_or(u32::MAX);
    if weight(&doc) > MAX_WEIGHT {
        return Err(too_big());
    }
    // Rutas de datos variables: el cálculo no las usa y la tablet no debe poder señalar archivos.
    doc.variable_text.csv_path = None;
    for s in &mut doc.variable_text.sources {
        s.path.clear();
    }
    scrub_device(&mut device);
    // Punto de partida fijo: no hay máquina ni cabezal que consultar.
    options.start_from = StartFrom::Absolute;
    options.user_origin = None;
    options.transform = None;
    options.tile = None;
    Ok(Prepared {
        doc,
        device,
        options,
        omitted_images,
    })
}

fn too_big() -> String {
    tr!("desktop.design_remote.preview.too_big", max = MAX_OBJECTS)
}

/// Calcula la vista previa del trabajo del diseño `doc` en el perfil `device`, solo para mirarla.
/// Nunca toca la máquina ni el disco; ver la nota del módulo.
#[tauri::command]
pub async fn design_cut_preview(
    doc: Document,
    device: DeviceProfile,
    options: JobOptions,
) -> Result<DesignCutPreview, String> {
    let p = prepare(doc, device, options)?;
    let permit = BUSY
        .try_acquire()
        .map_err(|_| tr!("desktop.design_remote.preview.busy"))?;
    let work = tauri::async_runtime::spawn_blocking(move || {
        // El permiso vive mientras corre el hilo, aunque quien lo pidió ya se haya rendido.
        let _permit = permit;
        crate::engine::compute_job(&p.doc, &p.device, &p.options, None).map(|preview| {
            DesignCutPreview {
                preview,
                omitted_images: p.omitted_images,
            }
        })
    });
    match tokio::time::timeout(TIMEOUT, work).await {
        Ok(joined) => joined.map_err(crate::edit::task_interrupted)?,
        Err(_) => Err(tr!("desktop.design_remote.preview.timeout")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tlaku_core::bezpath::{BezPath, PathSeg};
    use tlaku_doc::affine::IDENTITY;
    use tlaku_doc::{DesignObject, ImageObject, LayerSettings, VectorObject};

    fn square(id: &str, layer: tlaku_core::Rgb) -> DesignObject {
        let p = |x: f64, y: f64| tlaku_core::Point::new(x, y);
        DesignObject {
            id: id.into(),
            layer,
            transform: IDENTITY,
            kind: ObjectKind::Vector(VectorObject::new(vec![BezPath(vec![
                PathSeg::MoveTo { to: p(0.0, 0.0) },
                PathSeg::LineTo { to: p(10.0, 0.0) },
                PathSeg::LineTo { to: p(10.0, 10.0) },
                PathSeg::LineTo { to: p(0.0, 10.0) },
                PathSeg::Close,
            ])])),
            locked: false,
            hidden: false,
            group: None,
            priority: None,
            power_scale: None,
            shape: None,
            start: None,
            manual_tabs: Vec::new(),
            array: None,
        }
    }

    fn image(id: &str, path: &str) -> DesignObject {
        let mut o = square(id, tlaku_core::Rgb(0, 0, 0));
        o.kind = ObjectKind::Image(ImageObject {
            source_path: path.into(),
            width_px: 4,
            height_px: 4,
            size_mm: [10.0, 10.0],
            mask: Vec::new(),
            variable: None,
        });
        o
    }

    fn doc_with(objects: Vec<DesignObject>) -> Document {
        let mut doc = Document::default();
        doc.layers
            .push(LayerSettings::for_color(tlaku_core::Rgb(255, 0, 0)));
        doc.objects = objects;
        doc
    }

    fn dirty_device() -> DeviceProfile {
        let mut d = DeviceProfile {
            connection: Connection::Tcp {
                host: "192.168.1.77".into(),
                port: 23,
            },
            ..DeviceProfile::default()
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
        d.feeder.feed_gcode = "G0 Y{mm} ; mi-alimentador".into();
        d.galvo.correction.cor_file = Some("/Users/yo/lente.cor".into());
        d.ruida.magic = Some(0x88);
        d
    }

    #[test]
    fn the_device_loses_connection_data_and_keeps_what_the_job_needs() {
        let before = dirty_device();
        let mut d = before.clone();
        scrub_device(&mut d);
        let text = serde_json::to_string(&d).unwrap();
        for leaked in [
            "192.168.1.77",
            "secreto",
            "M3 S1000",
            "casa",
            "mi-inicio",
            "mi-fin",
            "mi-alimentador",
            "/Users/yo",
            "lente.cor",
        ] {
            assert!(!text.contains(leaked), "{leaked} salió: {text}");
        }
        assert_eq!(d.connection, Connection::Serial);
        assert_eq!(d.ruida.magic, None);
        // Lo que el cálculo usa no cambia.
        assert_eq!(d.bed, before.bed);
        assert_eq!(d.max_rate, before.max_rate);
        assert_eq!(d.accel, before.accel);
        assert_eq!(d.rapid_rate, before.rapid_rate);
        assert_eq!(d.origin, before.origin);
        assert_eq!(d.kind, before.kind);
    }

    #[test]
    fn prepare_drops_images_and_paths_and_pins_the_start() {
        let mut doc = doc_with(vec![
            square("a", tlaku_core::Rgb(255, 0, 0)),
            image("foto", "/etc/passwd"),
            image("otra", "/Users/yo/Secreto/x.png"),
        ]);
        doc.variable_text.csv_path = Some("/Users/yo/datos.csv".into());
        doc.variable_text.sources.push(tlaku_doc::DataSource {
            name: "main".into(),
            path: "/Users/yo/datos.csv".into(),
            on_short: Default::default(),
        });
        let options = JobOptions {
            start_from: StartFrom::CurrentPosition,
            user_origin: Some([5.0, 5.0]),
            ..JobOptions::default()
        };
        let p = prepare(doc, dirty_device(), options).unwrap();
        assert_eq!(p.omitted_images, 2);
        assert_eq!(p.doc.objects.len(), 1);
        assert_eq!(p.options.start_from, StartFrom::Absolute);
        assert_eq!(p.options.user_origin, None);
        let all = serde_json::to_string(&(&p.doc, &p.device)).unwrap();
        for leaked in ["/etc/passwd", "/Users/yo", "192.168.1.77"] {
            assert!(!all.contains(leaked), "{leaked} sigue: {all}");
        }
    }

    #[test]
    fn a_design_with_linked_images_does_not_fail_and_never_reads_them() {
        let doc = doc_with(vec![
            square("a", tlaku_core::Rgb(255, 0, 0)),
            image("foto", "/ruta/que/no/existe.png"),
        ]);
        let p = prepare(doc, DeviceProfile::default(), JobOptions::default()).unwrap();
        let out = crate::engine::compute_job(&p.doc, &p.device, &p.options, None).unwrap();
        assert!(!out.moves.is_empty());
        assert!(out.total_s > 0.0);
    }

    #[test]
    fn the_result_does_not_depend_on_the_machine_head() {
        // Con «posición actual» pedido desde la tablet, el resultado es el de origen absoluto.
        let doc = doc_with(vec![square("a", tlaku_core::Rgb(255, 0, 0))]);
        let absolute =
            prepare(doc.clone(), DeviceProfile::default(), JobOptions::default()).unwrap();
        let sneaky = prepare(
            doc,
            DeviceProfile::default(),
            JobOptions {
                start_from: StartFrom::CurrentPosition,
                ..JobOptions::default()
            },
        )
        .unwrap();
        let a =
            crate::engine::compute_job(&absolute.doc, &absolute.device, &absolute.options, None)
                .unwrap();
        let b =
            crate::engine::compute_job(&sneaky.doc, &sneaky.device, &sneaky.options, None).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn oversized_designs_are_refused_before_any_work() {
        let many: Vec<_> = (0..=MAX_OBJECTS)
            .map(|i| square(&format!("o{i}"), tlaku_core::Rgb(255, 0, 0)))
            .collect();
        let e = prepare(
            doc_with(many),
            DeviceProfile::default(),
            JobOptions::default(),
        )
        .unwrap_err();
        assert!(e.contains(&MAX_OBJECTS.to_string()), "{e}");
        // Pocos objetos pero con una cantidad desmedida de segmentos.
        let mut big = square("grande", tlaku_core::Rgb(255, 0, 0));
        if let ObjectKind::Vector(v) = &mut big.kind {
            let seg = PathSeg::LineTo {
                to: tlaku_core::Point::new(1.0, 1.0),
            };
            v.paths = vec![BezPath(vec![seg; MAX_WEIGHT + 1])];
        }
        assert!(
            prepare(
                doc_with(vec![big]),
                DeviceProfile::default(),
                JobOptions::default()
            )
            .is_err()
        );
    }

    #[test]
    fn the_command_computes_a_cut_and_counts_what_it_left_out() {
        let doc = doc_with(vec![
            square("a", tlaku_core::Rgb(255, 0, 0)),
            image("foto", "/ruta/que/no/existe.png"),
        ]);
        let out = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(design_cut_preview(
                doc,
                dirty_device(),
                JobOptions::default(),
            ))
            .unwrap();
        assert_eq!(out.omitted_images, 1);
        assert!(!out.preview.moves.is_empty());
    }
}
