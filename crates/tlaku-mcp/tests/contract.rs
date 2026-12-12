//! Pruebas de contrato: la lista de herramientas no cambia sin que alguien lo decida, cada
//! respuesta cumple su `outputSchema`, nada toca la máquina y las dos versiones del protocolo
//! funcionan.

mod common;

use common::fake_bridge::{FakeBridge, tab};
use common::{Client, TempDir};
use serde_json::{Value, json};
use std::collections::HashMap;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/tools.json");

/// Lo que se fija de cada herramienta: nombre, descripción, esquemas y anotaciones, en el orden
/// en que el servidor las publica.
fn capture(tools: &[Value]) -> Value {
    Value::Array(
        tools
            .iter()
            .map(|t| {
                json!({
                    "name": t["name"],
                    "description": t["description"],
                    "inputSchema": t["inputSchema"],
                    "outputSchema": t["outputSchema"],
                    "annotations": t["annotations"],
                })
            })
            .collect(),
    )
}

#[tokio::test]
async fn tools_list_matches_the_golden_capture() {
    let mut c = Client::start(&[]).await;
    let captured = capture(&c.list_tools().await);
    let text = serde_json::to_string_pretty(&captured).unwrap() + "\n";
    if std::env::var_os("TLAKU_BLESS").is_some() {
        std::fs::create_dir_all(std::path::Path::new(GOLDEN).parent().unwrap()).unwrap();
        std::fs::write(GOLDEN, &text).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(GOLDEN).unwrap_or_else(|_| {
        panic!("falta {GOLDEN}: genéralo con TLAKU_BLESS=1 cargo test -p tlaku-mcp --test contract")
    });
    assert!(
        expected == text,
        "La lista de herramientas (nombres, descripciones o esquemas) cambió. Si es a propósito, \
         regenera la captura con: TLAKU_BLESS=1 cargo test -p tlaku-mcp --test contract"
    );
}

#[tokio::test]
async fn every_tool_has_input_and_output_schemas_and_a_stable_order() {
    let mut c = Client::start(&[]).await;
    let tools = c.list_tools().await;
    assert!(tools.len() >= 13, "faltan herramientas: {}", tools.len());
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(
        names, sorted,
        "el orden de tools/list debe ser fijo (alfabético)"
    );
    for t in &tools {
        let name = t["name"].as_str().unwrap();
        assert!(name.starts_with("tlaku_"), "{name} sin prefijo tlaku_");
        assert_eq!(t["inputSchema"]["type"], "object", "{name}");
        assert_eq!(t["outputSchema"]["type"], "object", "{name}");
        assert!(
            t["description"].as_str().is_some_and(|d| d.len() > 40),
            "{name} sin descripción"
        );
        assert!(
            t["annotations"]["readOnlyHint"].is_boolean(),
            "{name} sin anotaciones"
        );
        // Sin referencias: algunos clientes no las resuelven.
        let flat = t.to_string();
        assert!(
            !flat.contains("$ref") && !flat.contains("$defs"),
            "{name} usa $ref"
        );
    }
}

/// Sin herramientas de máquina: ni por el nombre ni por lo que dice la descripción.
#[tokio::test]
async fn no_tool_controls_a_machine() {
    // Palabras que nombran una acción de máquina. En los nombres de herramienta están prohibidas
    // todas; en las descripciones, las que no significan nada en un editor de diseño ("move" y
    // "frame" sí pueden aparecer ahí: «move, scale, rotate» describe el editor).
    const NAME_WORDS: &[&str] = &[
        "move",
        "jog",
        "frame",
        "start",
        "home",
        "gcode",
        "console",
        "macro",
        "pause",
        "resume",
        "stop",
        "run",
        "send",
        "connect",
        "fire",
        "laser",
        "machine",
        "serial",
        "port",
        "job",
        "preferences",
        "settings",
        "script",
        "exec",
        "shell",
        "eval",
    ];
    const DESC_WORDS: &[&str] = &[
        "jog", "gcode", "g-code", "console", "macro", "serial", "firmware", "grbl", "ruida",
        "shell", "script", "execute",
    ];
    let mut c = Client::start(&[]).await;
    for t in c.list_tools().await {
        let name = t["name"].as_str().unwrap();
        for token in name.split('_') {
            assert!(
                !NAME_WORDS.contains(&token),
                "la herramienta {name} parece de máquina o de ejecución de código ('{token}')"
            );
        }
        let desc = t["description"].as_str().unwrap().to_lowercase();
        let words: Vec<&str> = desc
            .split(|c: char| !(c.is_alphanumeric() || c == '-'))
            .collect();
        for w in DESC_WORDS {
            assert!(
                !words.contains(w),
                "la descripción de {name} menciona '{w}'"
            );
        }
    }
}

/// Un escenario que usa todas las herramientas con éxito y valida cada respuesta contra su
/// `outputSchema`.
#[tokio::test]
async fn every_reply_matches_its_output_schema() {
    let dir = TempDir::new("schema");
    // Con un servidor falso del puente de la app, para recorrer también el modo en vivo.
    let bridge = FakeBridge::start("schema", vec![tab("t1", "Pestaña")]).await;
    let mut c = Client::start_live(&[dir.path()], &bridge.discovery, 5_000).await;
    let schemas: HashMap<String, Value> = c
        .list_tools()
        .await
        .into_iter()
        .map(|t| {
            (
                t["name"].as_str().unwrap().to_string(),
                t["outputSchema"].clone(),
            )
        })
        .collect();

    let mut covered = Vec::new();
    let mut check = |name: &str, reply: &common::ToolReply| {
        assert!(!reply.is_error(), "{name}: {}", reply.text());
        let schema = &schemas[name];
        let validator = jsonschema::validator_for(schema).expect("outputSchema válido");
        if let Err(e) = validator.validate(reply.structured()) {
            panic!(
                "{name} no cumple su outputSchema: {e}\n{}",
                reply.structured()
            );
        }
        assert!(!reply.text().is_empty(), "{name} sin resumen en texto");
        covered.push(name.to_string());
    };

    let r = c
        .call("tlaku_open_document", json!({"bed_mm": [300, 200]}))
        .await;
    check("tlaku_open_document", &r);
    let doc = r.structured()["doc_id"].as_str().unwrap().to_string();

    let r = c.call("tlaku_doc_info", json!({"doc_id": doc})).await;
    check("tlaku_doc_info", &r);

    let r = c
        .call(
            "tlaku_apply_ops",
            json!({"doc_id": doc, "label": "base", "ops": [
                {"op": "add_shape", "id": "base", "shape": "rounded_rect", "w_mm": 50, "h_mm": 30, "r_mm": 4},
                {"op": "add_text", "id": "nombre", "text": "Ana", "size_mm": 8, "at": [25, 6], "align": "center", "layer": "Grabado"}
            ]}),
        )
        .await;
    check("tlaku_apply_ops", &r);

    let r = c.call("tlaku_list_objects", json!({"doc_id": doc})).await;
    check("tlaku_list_objects", &r);
    let r = c
        .call(
            "tlaku_get_object",
            json!({"doc_id": doc, "id": "base", "detail": "full"}),
        )
        .await;
    check("tlaku_get_object", &r);

    let r = c
        .call(
            "tlaku_set_layer",
            json!({"doc_id": doc, "layer": "Corte", "speed_mm_min": 400, "power_pct": 80}),
        )
        .await;
    check("tlaku_set_layer", &r);

    let r = c.call("tlaku_list_part_generators", json!({})).await;
    check("tlaku_list_part_generators", &r);
    let r = c
        .call(
            "tlaku_list_part_generators",
            json!({"generator": "box", "detail": "full"}),
        )
        .await;
    check("tlaku_list_part_generators", &r);
    let r = c
        .call(
            "tlaku_generate_part",
            json!({"doc_id": doc, "generator": "box"}),
        )
        .await;
    check("tlaku_generate_part", &r);

    let r = c
        .call(
            "tlaku_list_fonts",
            json!({"query": "hershey roman", "limit": 5}),
        )
        .await;
    check("tlaku_list_fonts", &r);

    std::fs::write(dir.join("c.png"), common::circle_png(120, 45.0)).unwrap();
    let r = c
        .call(
            "tlaku_import_image",
            json!({"doc_id": doc, "path": "c.png", "width_mm": 20, "at": [200, 100]}),
        )
        .await;
    check("tlaku_import_image", &r);
    let r = c
        .call(
            "tlaku_inspect_image",
            json!({"path": "c.png", "thumbnail": true}),
        )
        .await;
    check("tlaku_inspect_image", &r);
    assert_eq!(r.content_types(), ["text", "image", "resource_link"]);
    let r = c
        .call(
            "tlaku_segment_image",
            json!({"path": "c.png", "clusters": 2, "write_masks": [{"name": "dark", "clusters": [1]}], "width_mm": 20}),
        )
        .await;
    check("tlaku_segment_image", &r);
    let r = c
        .call(
            "tlaku_trace_image",
            json!({"doc_id": doc, "path": "c.png", "width_mm": 20, "at": [230, 100], "layer": "Corte"}),
        )
        .await;
    check("tlaku_trace_image", &r);
    assert_eq!(r.content_types(), ["text", "image", "resource_link"]);
    std::fs::write(
        dir.join("d.svg"),
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="10mm" viewBox="0 0 20 10"><rect width="20" height="10" fill="none" stroke="#ff0000"/></svg>"##,
    )
    .unwrap();
    let r = c
        .call(
            "tlaku_import_design",
            json!({"doc_id": doc, "path": "d.svg", "at": [260, 100], "width_mm": 30}),
        )
        .await;
    check("tlaku_import_design", &r);
    assert!(!r.is_error(), "{}", r.text());
    let r = c
        .call(
            "tlaku_check_design",
            json!({"doc_id": doc, "material_thickness_mm": 3, "kerf_mm": 0.2}),
        )
        .await;
    check("tlaku_check_design", &r);
    let r = c
        .call(
            "tlaku_compare_with_reference",
            json!({"doc_id": doc, "path": "c.png", "diff_image": true}),
        )
        .await;
    check("tlaku_compare_with_reference", &r);
    assert_eq!(r.content_types(), ["text", "image", "resource_link"]);
    let r = c
        .call(
            "tlaku_measure",
            json!({"doc_id": doc, "ids": ["base"], "from": "base", "to": [10, 10]}),
        )
        .await;
    check("tlaku_measure", &r);

    let r = c.call("tlaku_render_view", json!({"doc_id": doc})).await;
    check("tlaku_render_view", &r);
    assert_eq!(r.content_types(), ["text", "image", "resource_link"]);

    let r = c
        .call("tlaku_export", json!({"doc_id": doc, "path": "salida.svg"}))
        .await;
    check("tlaku_export", &r);
    let r = c
        .call(
            "tlaku_save_as",
            json!({"doc_id": doc, "path": "proyecto.tlaku"}),
        )
        .await;
    check("tlaku_save_as", &r);

    let r = c.call("tlaku_undo", json!({"doc_id": doc})).await;
    check("tlaku_undo", &r);

    // Modo en vivo: estado de la app, un documento vinculado (con su `linked`) y abrir en la app.
    let r = c.call("tlaku_app_status", json!({})).await;
    check("tlaku_app_status", &r);
    assert_eq!(r.structured()["live"], true);
    let r = c.call("tlaku_open_document", json!({"app": true})).await;
    check("tlaku_open_document", &r);
    let live_doc = r.structured()["doc_id"].as_str().unwrap().to_string();
    let r = c.call("tlaku_doc_info", json!({"doc_id": live_doc})).await;
    check("tlaku_doc_info", &r);
    assert_eq!(r.structured()["linked"]["tab_id"], "t1");
    let r = c
        .call(
            "tlaku_apply_ops",
            json!({"doc_id": live_doc, "ops": [
                {"op": "add_shape", "id": "vivo", "shape": "circle", "d_mm": 10}
            ]}),
        )
        .await;
    check("tlaku_apply_ops", &r);
    let r = c
        .call("tlaku_open_in_app", json!({"doc_id": live_doc}))
        .await;
    check("tlaku_open_in_app", &r);
    let r = c
        .call("tlaku_open_in_app", json!({"path": "proyecto.tlaku"}))
        .await;
    check("tlaku_open_in_app", &r);
    // Modo propuesta: las ediciones quedan locales y `tlaku_propose_in_app` espera la decisión.
    let r = c
        .call("tlaku_open_document", json!({"app": true, "propose": true}))
        .await;
    check("tlaku_open_document", &r);
    let prop_doc = r.structured()["doc_id"].as_str().unwrap().to_string();
    let r = c
        .call(
            "tlaku_apply_ops",
            json!({"doc_id": prop_doc, "ops": [
                {"op": "add_shape", "id": "propuesto", "shape": "circle", "d_mm": 12}
            ]}),
        )
        .await;
    check("tlaku_apply_ops", &r);
    let r = c
        .call(
            "tlaku_propose_in_app",
            json!({"doc_id": prop_doc, "label": "un círculo", "wait_s": 30}),
        )
        .await;
    check("tlaku_propose_in_app", &r);
    assert_eq!(r.structured()["decision"], "applied");

    // Acomodo, en un documento propio para no alterar las revisiones del resto del escenario.
    let r = c
        .call("tlaku_open_document", json!({"bed_mm": [200, 100]}))
        .await;
    let arr_doc = r.structured()["doc_id"].as_str().unwrap().to_string();
    let r = c
        .call(
            "tlaku_apply_ops",
            json!({"doc_id": arr_doc, "ops": [
                {"op": "add_shape", "id": "pieza", "shape": "rect", "w_mm": 30, "h_mm": 20}
            ]}),
        )
        .await;
    assert!(!r.is_error(), "{}", r.text());
    let r = c
        .call(
            "tlaku_arrange",
            json!({"doc_id": arr_doc, "copies": 3, "time_limit_s": 1}),
        )
        .await;
    check("tlaku_arrange", &r);
    assert_eq!(r.structured()["placed"], 3);

    let mut missing: Vec<&String> = schemas.keys().filter(|n| !covered.contains(n)).collect();
    missing.sort();
    assert!(
        missing.is_empty(),
        "herramientas sin probar en el escenario: {missing:?}"
    );
}

/// Las instrucciones cuentan el flujo recomendado y solo nombran herramientas que existen.
#[tokio::test]
async fn server_instructions_describe_the_workflow_with_real_tools() {
    let mut c = Client::connect(&[]).await;
    let init = c
        .request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "pruebas", "version": "0"}
            }),
        )
        .await;
    let text = init["result"]["instructions"].as_str().unwrap().to_string();
    for needle in [
        "never controls a machine",
        "bottom-left",
        "millimeters",
        "tlaku_trace_image",
        "tlaku_check_design",
        "tlaku_inspect_image",
        "tlaku_compare_with_reference",
        "tlaku_render_view",
        "tlaku_app_status",
        "tlaku_open_in_app",
        "tlaku_propose_in_app",
        "propose: true",
        "app: true",
        "--allow-dir",
    ] {
        assert!(
            text.contains(needle),
            "las instrucciones no dicen '{needle}'"
        );
    }
    c.notify("notifications/initialized", json!({})).await;
    let names: Vec<String> = c
        .list_tools()
        .await
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    for word in text.split(|ch: char| !(ch.is_alphanumeric() || ch == '_')) {
        if word.starts_with("tlaku_") {
            assert!(
                names.iter().any(|n| n == word),
                "nombra '{word}', que no existe"
            );
        }
    }
}

#[tokio::test]
async fn classic_protocol_version_negotiates_and_works() {
    let mut c = Client::connect(&[]).await;
    let init = c
        .request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "viejo", "version": "0"}
            }),
        )
        .await;
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18", "{init}");
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("millimeters")
    );
    c.notify("notifications/initialized", json!({})).await;
    let doc = c.open_empty().await;
    assert!(doc.starts_with("doc_"));
}

#[tokio::test]
async fn stateless_2026_protocol_works_without_initialize() {
    let mut c = Client::connect(&[]).await;
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "nuevo", "version": "0"},
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let list = c.request("tools/list", json!({"_meta": meta})).await;
    assert!(
        list["result"]["tools"].as_array().unwrap().len() >= 13,
        "{list}"
    );
    let call = c
        .request(
            "tools/call",
            json!({"name": "tlaku_open_document", "arguments": {}, "_meta": meta}),
        )
        .await;
    assert_eq!(call["result"]["isError"], false, "{call}");
    assert!(call["result"]["structuredContent"]["doc_id"].is_string());
}

#[tokio::test]
async fn bad_arguments_and_runtime_failures_are_is_error() {
    let mut c = Client::start(&[]).await;
    // Argumento inventado: rmcp lo rechaza al deserializar y lo devuelve como isError (el agente
    // lo ve y puede corregirlo), nunca como error de protocolo.
    let text = c
        .err("tlaku_doc_info", json!({"doc_id": "x", "colour": 1}))
        .await;
    assert!(text.contains("colour"), "{text}");
    // Documento que no existe: fallo de ejecución con isError y cómo corregirlo.
    let text = c.err("tlaku_doc_info", json!({"doc_id": "doc_nada"})).await;
    assert!(text.contains("tlaku_open_document"), "{text}");
}
