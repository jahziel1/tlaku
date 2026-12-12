//! Cómo se describen al agente los objetos y las capas: cajas en mm, nodos, si está cerrado.

use schemars::JsonSchema;
use serde::Serialize;
use tlaku_core::Bounds;
use tlaku_core::bezpath::{BezPath, PathSeg};
use tlaku_doc::{DesignObject, Document, LayerMode, LayerSettings, ObjectKind, TextDirection};

/// Caja `[x_min, y_min, x_max, y_max]` en mm (origen abajo a la izquierda, Y hacia arriba).
pub type BBox = [f64; 4];

/// Redondea a 0,001 mm: suficiente para un láser y mucho más corto en el texto.
pub fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub fn bbox_of(b: &Bounds) -> BBox {
    [r3(b.min.x), r3(b.min.y), r3(b.max.x), r3(b.max.y)]
}

pub fn size_of(b: &BBox) -> [f64; 2] {
    [r3(b[2] - b[0]), r3(b[3] - b[1])]
}

pub fn fmt_bbox(b: &BBox) -> String {
    let [w, h] = size_of(b);
    format!("[{}, {}, {}, {}] ({w} x {h} mm)", b[0], b[1], b[2], b[3])
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ObjectInfo {
    /// Object id (unique in the document).
    pub id: String,
    /// `vector`, `text` or `image`.
    pub kind: String,
    /// Layer name.
    pub layer: String,
    /// Layer color `#rrggbb`.
    pub layer_color: String,
    /// Bounding box `[x_min, y_min, x_max, y_max]` in mm; absent if the object draws nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bbox_mm: Option<BBox>,
    /// `true` if every contour is closed (cuttable as a shape); absent for images.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
    /// Number of contours (subpaths).
    pub contours: usize,
    /// Number of nodes (points) of the object.
    pub nodes: usize,
    /// Group the object belongs to, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub hidden: bool,
    pub locked: bool,
    /// Text content, for `text` objects.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Base direction of a `text` object when it is forced: `ltr` or `rtl`; absent means `auto`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    /// Manual kerning of a `text` object (thousandths of an em); absent when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kerning: Option<KerningInfo>,
    /// Area of material in mm2 (closed contours, holes subtracted). Only in tlaku_list_objects.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area_mm2: Option<f64>,
}

/// Kerning manual de un texto, tal como se pidió a `add_text`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct KerningInfo {
    /// Rules for every occurrence of a pair of characters.
    pub pairs: Vec<KernPairInfo>,
    /// Adjustments of specific gaps.
    pub gaps: Vec<KernGapInfo>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct KernPairInfo {
    /// The two characters, in logical order.
    pub pair: String,
    /// Thousandths of an em.
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct KernGapInfo {
    /// Position of the character after the gap, from 0, over the whole text.
    pub index: u32,
    /// Thousandths of an em.
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct LayerInfo {
    /// Position in the layer list (0 is the first); accepted as a layer reference.
    pub index: usize,
    pub name: String,
    /// Color `#rrggbb`; it identifies the layer.
    pub color: String,
    /// `line`, `fill` or `image`.
    pub mode: String,
    pub speed_mm_min: f64,
    /// Power 0-100 %.
    pub power_pct: f64,
    pub passes: u32,
    /// The layer is sent to the machine (the "output" switch).
    pub output: bool,
    pub visible: bool,
    /// Objects in this layer.
    pub objects: usize,
    /// Engraving settings; only for `image` layers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<crate::layers::ImageInfo>,
}

pub fn layer_infos(doc: &Document) -> Vec<LayerInfo> {
    doc.layers
        .iter()
        .enumerate()
        .map(|(i, l)| LayerInfo {
            index: i,
            name: l.name.clone(),
            color: l.color.to_string(),
            mode: l.mode.name().to_string(),
            speed_mm_min: r3(l.speed),
            power_pct: r3(l.power),
            passes: l.passes,
            output: l.output,
            visible: l.visible,
            objects: doc.objects.iter().filter(|o| o.layer == l.color).count(),
            image: (l.mode == LayerMode::Image).then(|| crate::layers::ImageInfo::of(l)),
        })
        .collect()
}

pub fn layer_name(doc: &Document, color: tlaku_core::Rgb) -> String {
    doc.layer(color)
        .map(|l: &LayerSettings| l.name.clone())
        .unwrap_or_else(|| color.to_string())
}

fn paths_of(obj: &DesignObject) -> Option<&[BezPath]> {
    match &obj.kind {
        ObjectKind::Vector(v) => Some(&v.paths),
        ObjectKind::Text(t) => Some(&t.outline),
        ObjectKind::Image(_) => None,
    }
}

/// Subtrayectos de un `BezPath` (cada uno empieza en `MoveTo`).
pub fn subpaths(path: &BezPath) -> Vec<Vec<PathSeg>> {
    let mut out: Vec<Vec<PathSeg>> = Vec::new();
    for seg in &path.0 {
        if matches!(seg, PathSeg::MoveTo { .. }) || out.is_empty() {
            out.push(Vec::new());
        }
        if let Some(last) = out.last_mut() {
            last.push(*seg);
        }
    }
    out
}

/// Nodos de un objeto: cada punto de destino de un segmento (el cierre no cuenta).
pub fn count_nodes(paths: &[BezPath]) -> usize {
    paths
        .iter()
        .flat_map(|p| p.0.iter())
        .filter(|s| !matches!(s, PathSeg::Close))
        .count()
}

pub fn count_contours(paths: &[BezPath]) -> usize {
    paths.iter().map(|p| subpaths(p).len()).sum()
}

/// Un subtrayecto está cerrado si termina en `Close`.
fn subpath_closed(sub: &[PathSeg]) -> bool {
    matches!(sub.last(), Some(PathSeg::Close))
}

pub fn all_closed(paths: &[BezPath]) -> Option<bool> {
    let subs: Vec<Vec<PathSeg>> = paths.iter().flat_map(subpaths).collect();
    if subs.is_empty() {
        return None;
    }
    Some(subs.iter().all(|s| subpath_closed(s)))
}

pub fn kind_name(obj: &DesignObject) -> &'static str {
    match obj.kind {
        ObjectKind::Vector(_) => "vector",
        ObjectKind::Text(_) => "text",
        ObjectKind::Image(_) => "image",
    }
}

pub fn object_info(doc: &Document, obj: &DesignObject) -> ObjectInfo {
    let paths = paths_of(obj);
    ObjectInfo {
        id: obj.id.clone(),
        kind: kind_name(obj).to_string(),
        layer: layer_name(doc, obj.layer),
        layer_color: obj.layer.to_string(),
        bbox_mm: obj.bounds().map(|b| bbox_of(&b)),
        closed: paths.and_then(all_closed),
        contours: paths.map_or(1, count_contours),
        nodes: paths.map_or(4, count_nodes),
        group: obj.group.clone(),
        hidden: obj.hidden,
        locked: obj.locked,
        text: match &obj.kind {
            ObjectKind::Text(t) => Some(t.text.clone()),
            _ => None,
        },
        direction: match &obj.kind {
            ObjectKind::Text(t) => match t.direction {
                Some(TextDirection::Ltr) => Some("ltr".to_string()),
                Some(TextDirection::Rtl) => Some("rtl".to_string()),
                _ => None,
            },
            _ => None,
        },
        kerning: match &obj.kind {
            ObjectKind::Text(t) => t
                .kerning
                .as_ref()
                .filter(|k| !k.pairs.is_empty() || !k.gaps.is_empty())
                .map(|k| KerningInfo {
                    pairs: k
                        .pairs
                        .iter()
                        .map(|p| KernPairInfo {
                            pair: p.pair.clone(),
                            value: p.value,
                        })
                        .collect(),
                    gaps: k
                        .gaps
                        .iter()
                        .map(|g| KernGapInfo {
                            index: g.index,
                            value: g.value,
                        })
                        .collect(),
                }),
            _ => None,
        },
        area_mm2: None,
    }
}

pub fn doc_bbox(doc: &Document) -> Option<BBox> {
    doc.bounds().map(|b| bbox_of(&b))
}
