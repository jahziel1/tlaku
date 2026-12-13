//! Sección 8 del diseño: un script no puede tocar la máquina, el disco ni la red, y no tiene
//! código dinámico. Son pruebas sin hardware.

mod common;

use common::*;
use std::collections::BTreeSet;
use std::process::Command;
use tlaku_doc::Document;
use tlaku_mcp::design_ops::op_names;
use tlaku_script::{ErrorKind, Limits, QuickJsEngine, ScriptEngine};

/// Crates que un script no puede tener como dependencia **directa**: máquinas, red, USB/serie y la
/// ventana. (Transitivamente, `tlaku-mcp` arrastra `tlaku-pipeline` y con él los crates de salida de
/// máquina, igual que el servidor MCP; ver `docs/diseno-scripts.md`, sección 8. Lo que importa es que
/// este crate no los llama, que `Op` no tiene ninguna variante de máquina y que el motor no tiene
/// nada que alcance el sistema; lo demás de este archivo lo prueba.)
const FORBIDDEN: &[&str] = &[
    "tlaku-grbl",
    "tlaku-ruida",
    "tlaku-lhymicro",
    "tlaku-galvo",
    "tlaku-emu",
    "tlaku-cli",
    "tlaku-desktop",
    "tauri",
    "serialport",
    "rusb",
    "nusb",
    "hidapi",
    "reqwest",
    "hyper",
    "axum",
    "tokio",
    "tungstenite",
    "rustls",
    "interprocess",
];

#[test]
fn deps_have_no_machine_crates() {
    let out = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo metadata");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let pkg = meta["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "tlaku-script")
        .expect("tlaku-script está en el espacio de trabajo");
    let deps: BTreeSet<String> = pkg["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap().to_string())
        .collect();
    for bad in FORBIDDEN {
        assert!(
            !deps.contains(*bad),
            "tlaku-script no debe depender de `{bad}` (dependencias: {deps:?})"
        );
    }
    // Lo que sí depende de otros crates de Tlaku: solo estos (agregar uno obliga a revisar este test).
    let tlaku: BTreeSet<&str> = deps
        .iter()
        .map(String::as_str)
        .filter(|d| d.starts_with("tlaku-"))
        .collect();
    assert_eq!(
        tlaku,
        BTreeSet::from(["tlaku-doc", "tlaku-mcp"]),
        "{deps:?}"
    );
}

#[test]
fn the_op_language_has_no_machine_operation() {
    let names = op_names();
    for n in &names {
        for word in [
            "machine", "job", "start", "home", "jog", "send", "connect", "frame", "run", "laser",
            "gcode",
        ] {
            assert!(!n.contains(word), "la operación `{n}` parece de máquina");
        }
    }
    assert_eq!(
        names,
        [
            "add_shape",
            "add_text",
            "boolean",
            "bridges",
            "close",
            "delete",
            "duplicate",
            "fill_holes",
            "flatten",
            "group",
            "import_svg",
            "morph",
            "offset",
            "polar_array",
            "remove_small",
            "rename",
            "set_layer",
            "simplify",
            "split",
            "transform",
            "ungroup"
        ]
    );
}

fn snake(camel: &str) -> String {
    let mut out = String::new();
    for c in camel.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[test]
fn ops_match_op_enum() {
    // Los nombres de las funciones de `tlaku.ops` salen del propio motor: el script los devuelve.
    let src =
        "tlaku.script({ name: 'ops', description: Object.keys(tlaku.ops).join(','), run() {} });";
    let meta = QuickJsEngine.inspect(src, &Limits::default()).unwrap();
    let mut from_js: Vec<String> = meta.description.split(',').map(snake).collect();
    from_js.sort();
    // Desde S3 (etapa C) también `import_svg`: el script solo da el SVG como texto (`svg`), sin archivo
    // temporal, y `path` es un error (ver `tests/s3c.rs`).
    let mut from_enum: Vec<String> = op_names();
    from_enum.sort();
    assert_eq!(
        from_js, from_enum,
        "agregar una variante a `Op` falla esta prueba hasta decidir si se expone a los scripts"
    );
    assert!(from_js.contains(&"import_svg".to_string()));
}

/// Lanza `body` en `run` y devuelve el mensaje con el que termina (los scripts de estas pruebas lo
/// usan para sacar datos del motor).
fn probe(body: &str) -> String {
    match run_on(&script(body), &Document::default(), &[], &Limits::default()) {
        Ok(_) => String::new(),
        Err(e) => e.message,
    }
}

#[test]
fn globals_are_exactly_this() {
    let got = probe("throw new Error(Object.getOwnPropertyNames(globalThis).sort().join(','));");
    let expected = [
        "AggregateError",
        "Array",
        "ArrayBuffer",
        "Boolean",
        "DataView",
        "DisposableStack",
        "Error",
        "EvalError",
        "Float16Array",
        "Float32Array",
        "Float64Array",
        "Infinity",
        "Int16Array",
        "Int32Array",
        "Int8Array",
        "InternalError",
        "Iterator",
        "JSON",
        "Map",
        "Math",
        "NaN",
        "Number",
        "Object",
        "RangeError",
        "ReferenceError",
        "Reflect",
        "RegExp",
        "Set",
        "String",
        "SuppressedError",
        "Symbol",
        "SyntaxError",
        "TypeError",
        "URIError",
        "Uint16Array",
        "Uint32Array",
        "Uint8Array",
        "Uint8ClampedArray",
        "WeakMap",
        "WeakSet",
        "decodeURI",
        "decodeURIComponent",
        "encodeURI",
        "encodeURIComponent",
        "escape",
        "globalThis",
        "isFinite",
        "isNaN",
        "parseFloat",
        "parseInt",
        "tlaku",
        "undefined",
        "unescape",
    ]
    .join(",");
    assert_eq!(
        got, expected,
        "la lista de nombres globales cambió: revisa que ninguno dé acceso al sistema"
    );
}

#[test]
fn the_s2_helpers_expose_exactly_these_functions() {
    // Las ayudas puras no traen nada más que lo documentado (ni acceso a `native`).
    let got = probe(
        "throw new Error([Object.keys(tlaku.geo).sort().join(','), Object.keys(tlaku.measure).join(','), Object.keys(tlaku.rng(1)).sort().join(',')].join('|'));",
    );
    assert_eq!(
        got,
        "bboxCenter,bboxUnion,grid,lerp,polar,range,rotate,round|text|int,pick,range,shuffle"
    );
}

#[test]
fn tlaku_is_exactly_this() {
    let got = probe(
        "throw new Error(Object.getOwnPropertyNames(tlaku).sort().join(',') + '|' + Object.getOwnPropertyNames(tlaku.ops).sort().join(','));",
    );
    assert_eq!(
        got,
        "doc,geo,measure,ops,rng,script|addShape,addText,boolean,bridges,close,delete,duplicate,fillHoles,flatten,group,importSvg,morph,offset,polarArray,removeSmall,rename,setLayer,simplify,split,transform,ungroup"
    );
}

#[test]
fn tlaku_doc_is_exactly_this() {
    // `outline` y `bed_mm` (S3-C) son de solo lectura; nada más (ni la máquina, ni rutas).
    let got = probe(
        "throw new Error(Object.getOwnPropertyNames(tlaku.doc).sort().join(',') + '|' + Object.isFrozen(tlaku.doc) + '|' + Object.isFrozen(tlaku.doc.outline));",
    );
    assert_eq!(
        got,
        "bed_mm,bounds_mm,byLayer,find,layers,objects,outline,selection,selectionBounds|true|true"
    );
}

#[test]
fn tlaku_cannot_be_replaced_or_extended() {
    assert!(probe("tlaku.machine = {};").contains("not extensible"));
    let e = probe("tlaku.ops.addShape = () => 1;");
    assert!(
        e.contains("read-only") || e.contains("not writable") || e.contains("Cannot assign"),
        "{e}"
    );
    let e = probe("globalThis.tlaku = {};");
    assert!(
        e.contains("read-only") || e.contains("not writable") || e.contains("Cannot assign"),
        "{e}"
    );
}

#[test]
fn no_dynamic_code() {
    for code in [
        "eval('1')",
        "(0, eval)('1')",
        "globalThis.eval('1')",
        "new Function('return 1')",
        "Function('return 1')()",
        "(() => {}).constructor('return 1')()",
        "(function () {}).constructor('return 1')()",
        "[].constructor.constructor('return 1')()",
        "({}).constructor.constructor('return 1')()",
        "Object.constructor('return 1')()",
        "Math.max.constructor('return 1')()",
        "(async () => {}).constructor('return 1')",
        "(async function () {}).constructor('return 1')",
        "(function* () {}).constructor('return 1')",
        "(async function* () {}).constructor('return 1')",
        "Reflect.construct(Object.getPrototypeOf(function () {}).constructor, ['return 1'])",
        "Object.getPrototypeOf(async () => {}).constructor('return 1')",
        "Function.prototype.constructor('return 1')",
    ] {
        let msg = probe(&format!(
            "const r = {code};\nthrow new Error('SE EJECUTÓ ' + r);"
        ));
        assert!(
            !msg.contains("SE EJECUTÓ") && !msg.is_empty(),
            "`{code}` no debía poder ejecutar código: {msg:?}"
        );
    }
}

#[test]
fn no_io_names() {
    for name in [
        "fetch",
        "XMLHttpRequest",
        "WebSocket",
        "setTimeout",
        "setInterval",
        "setImmediate",
        "queueMicrotask",
        "require",
        "module",
        "exports",
        "process",
        "Buffer",
        "window",
        "document",
        "localStorage",
        "navigator",
        "console",
        "print",
        "__TAURI__",
        "__TAURI_INTERNALS__",
        "invoke",
        "Date",
        "Proxy",
        "Promise",
        "WeakRef",
        "BigInt",
        "SharedArrayBuffer",
        "Atomics",
        "Intl",
        "WebAssembly",
        "native",
        "os",
        "std",
    ] {
        let msg = probe(&format!(
            "if (typeof {name} !== 'undefined' || '{name}' in globalThis) throw new Error('EXISTE {name}');"
        ));
        assert!(!msg.contains("EXISTE"), "`{name}` no debe existir: {msg}");
    }
    assert_eq!(
        probe("throw new Error(String(typeof Math.random));"),
        "undefined"
    );
    assert_eq!(
        probe("throw new Error(String(typeof globalThis.process));"),
        "undefined"
    );
}

#[test]
fn dynamic_import_loads_nothing() {
    // Sin cargador de módulos, `import()` no puede traer nada ni registrar operaciones.
    let r =
        run("import('/etc/hosts'); import('data:text/javascript,tlaku.ops.delete({ids:\"x\"})');")
            .unwrap();
    assert_eq!(r.summary.ops, 0);
}

#[test]
fn static_import_is_a_syntax_error() {
    let e = run_on(
        "import x from 'y';\ntlaku.script({ name: 'a', run() {} });",
        &Document::default(),
        &[],
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(e.kind, ErrorKind::Syntax, "{e:?}");
}

#[test]
fn a_script_cannot_reach_the_native_bridge() {
    // `native` solo vive en el cierre del preludio: no está en el alcance del script, ni como global
    // ni por las funciones de `tlaku`.
    let msg = probe(
        "const f = tlaku.ops.addShape;\n\
         const own = Object.getOwnPropertyNames(f).join(',');\n\
         let reach = [];\n\
         try { reach.push(typeof native); } catch (e) {}\n\
         try { reach.push(String(f.caller)); } catch (e) { reach.push('sin caller'); }\n\
         throw new Error(own + '|' + reach.join(','));",
    );
    assert!(!msg.contains("op,doc"), "{msg}");
    assert!(msg.contains("undefined"), "{msg}");
}

#[test]
fn the_script_gets_no_clock_and_no_randomness() {
    // Una vista previa se puede repetir idéntica: dos corridas dan el mismo documento.
    let src = script(
        "for (let i = 0; i < 20; i++) tlaku.ops.addShape({ shape: 'circle', at: [i * 5, 0], d_mm: 2 });",
    );
    let a = run_on(&src, &Document::default(), &[], &Limits::default()).unwrap();
    let b = run_on(&src, &Document::default(), &[], &Limits::default()).unwrap();
    assert_eq!(json_of(&a.document), json_of(&b.document));
}

#[test]
fn the_script_cannot_ask_for_a_file_through_import_svg() {
    // `importSvg` existe desde S3-C pero solo acepta el SVG como texto: `path` es un error, y aunque se
    // cuele un `op` a mano el objeto de operaciones no llega a `native.op` con otro nombre: el nombre lo
    // fija cada función.
    let e = run_on(
        &script("tlaku.ops.addShape({ op: 'import_svg', shape: 'rect', at: [0, 0], w_mm: 1, h_mm: 1 });"),
        &Document::default(),
        &[],
        &Limits::default(),
    )
    .unwrap();
    // El campo `op` del usuario se ignora (se pisa con el de la función) y se creó un rectángulo.
    assert_eq!(e.document.objects.len(), 1);
    let none = run_on(
        &script("tlaku.ops.importSvg({ path: '/etc/passwd' });"),
        &Document::default(),
        &[],
        &Limits::default(),
    )
    .unwrap_err();
    assert_eq!(none.kind, ErrorKind::BadOp);
    assert!(none.message.contains("path"), "{none:?}");
}
