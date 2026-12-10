//! MCP Apps (M4-C): decidir una propuesta dentro del chat. Un cliente sin la extensión no ve nada
//! nuevo; uno con ella ve la vista, la herramienta solo de la app y puede decidir mientras
//! `tlaku_propose_in_app` espera (la decisión llega a la app por otra conexión del puente).

mod common;

use common::fake_bridge::{FakeBridge, ProposeMode, tab};
use common::{Client, TempDir, ui_capabilities};
use serde_json::{Value, json};

const URI: &str = "ui://tlaku/proposal";
const MIME: &str = "text/html;profile=mcp-app";

fn rect(id: &str) -> Value {
    json!({"op": "add_shape", "id": id, "shape": "rect", "w_mm": 20, "h_mm": 10})
}

async fn live(tag: &str, ui: bool) -> (FakeBridge, Client, TempDir) {
    let dir = TempDir::new(&format!("a{tag}"));
    let bridge = FakeBridge::start(tag, vec![tab("t1", "A")]).await;
    let caps = if ui { ui_capabilities() } else { json!({}) };
    let c = Client::start_live_with(&[dir.path()], &bridge.discovery, 5_000, caps).await;
    (bridge, c, dir)
}

/// Abre la pestaña en modo propuesta y deja un cambio local por proponer.
async fn proposal_doc(c: &mut Client) -> String {
    let r = c
        .ok("tlaku_open_document", json!({"app": true, "propose": true}))
        .await;
    let doc = r["doc_id"].as_str().unwrap().to_string();
    c.ok(
        "tlaku_apply_ops",
        json!({"doc_id": doc, "ops": [rect("a")]}),
    )
    .await;
    doc
}

fn find<'a>(tools: &'a [Value], name: &str) -> Option<&'a Value> {
    tools.iter().find(|t| t["name"] == name)
}

#[tokio::test]
async fn a_client_without_the_extension_sees_nothing_new() {
    let (_b, mut c, _d) = live("n", false).await;
    let tools = c.list_tools().await;
    assert!(find(&tools, "tlaku_decide_proposal").is_none());
    for t in &tools {
        assert!(t.get("_meta").is_none(), "{}: {t}", t["name"]);
    }
    let propose = find(&tools, "tlaku_propose_in_app").unwrap();
    assert!(
        !propose["description"]
            .as_str()
            .unwrap()
            .contains("MCP Apps")
    );

    let list = c.request("resources/list", json!({})).await;
    assert_eq!(list["result"]["resources"], json!([]), "{list}");
    let read = c.request("resources/read", json!({"uri": URI})).await;
    assert!(read.get("error").is_some(), "{read}");

    // Si la llama igual, responde como una herramienta desconocida.
    let r = c
        .request(
            "tools/call",
            json!({"name": "tlaku_decide_proposal", "arguments": {"doc_id": "d1", "decision": "apply"}}),
        )
        .await;
    assert!(r.get("error").is_some(), "{r}");
    assert!(
        r["error"]["message"]
            .as_str()
            .unwrap()
            .contains("not found")
    );
}

#[tokio::test]
async fn an_extension_without_html_support_counts_as_no_extension() {
    let dir = TempDir::new("anohtml");
    let caps = json!({"extensions": {"io.modelcontextprotocol/ui": {"mimeTypes": ["text/plain"]}}});
    let mut c = Client::start_live_with(&[dir.path()], &dir.join("no.json"), 1_000, caps).await;
    let tools = c.list_tools().await;
    assert!(find(&tools, "tlaku_decide_proposal").is_none());
}

#[tokio::test]
async fn a_client_with_the_extension_gets_the_view_and_the_app_only_tool() {
    let (_b, mut c, _d) = live("y", true).await;
    let tools = c.list_tools().await;

    let decide = find(&tools, "tlaku_decide_proposal").expect("la herramienta de la vista");
    assert_eq!(
        decide["_meta"]["ui"]["visibility"],
        json!(["app"]),
        "{decide}"
    );
    assert_eq!(decide["outputSchema"]["type"], "object");
    let d = decide["description"].as_str().unwrap();
    assert!(d.contains("NOT FOR THE MODEL"), "{d}");

    let propose = find(&tools, "tlaku_propose_in_app").unwrap();
    assert_eq!(propose["_meta"]["ui"]["resourceUri"], URI, "{propose}");
    assert!(
        propose["description"]
            .as_str()
            .unwrap()
            .contains("MCP Apps")
    );

    // Solo esas dos llevan `_meta`; las demás herramientas son las de siempre.
    for t in &tools {
        let name = t["name"].as_str().unwrap();
        if name != "tlaku_decide_proposal" && name != "tlaku_propose_in_app" {
            assert!(t.get("_meta").is_none(), "{name}");
        }
    }

    let list = c.request("resources/list", json!({})).await;
    let res = &list["result"]["resources"];
    assert_eq!(res.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(res[0]["uri"], URI);
    assert_eq!(res[0]["mimeType"], MIME);

    let read = c.request("resources/read", json!({"uri": URI})).await;
    let content = &read["result"]["contents"][0];
    assert_eq!(content["uri"], URI, "{read}");
    assert_eq!(content["mimeType"], MIME, "{read}");
    let html = content["text"].as_str().unwrap();
    // El protocolo de la especificación y nada externo (la CSP por omisión no deja salir nada).
    for needle in [
        "ui/initialize",
        "ui/notifications/initialized",
        "ui/notifications/tool-input",
        "ui/notifications/tool-result",
        "tools/call",
        "tlaku_render_view",
        "tlaku_decide_proposal",
        "hostContext",
        "locale",
        "Aplicar",
        "Apply",
    ] {
        assert!(html.contains(needle), "la vista no trae '{needle}'");
    }
    assert!(
        !html.contains("http://") && !html.contains("https://"),
        "recursos externos"
    );
    assert!(
        !html.contains("<script src") && !html.contains("<link "),
        "recursos externos"
    );

    let other = c
        .request("resources/read", json!({"uri": "ui://tlaku/otra"}))
        .await;
    assert!(other.get("error").is_some(), "{other}");
}

#[tokio::test]
async fn deciding_in_the_chat_resolves_the_waiting_proposal() {
    for (choice, expected) in [("apply", "applied"), ("discard", "discarded")] {
        let (bridge, mut c, _d) = live("d", true).await;
        bridge.state.lock().unwrap().propose_mode = ProposeMode::Wait;
        let doc = proposal_doc(&mut c).await;

        let pending = c
            .send_request(
                "tools/call",
                json!({"name": "tlaku_propose_in_app", "arguments": {"doc_id": doc, "wait_s": 60}}),
            )
            .await;
        bridge.wait_for_proposal().await;

        // La vista decide mientras la propuesta sigue esperando.
        let r = c
            .ok(
                "tlaku_decide_proposal",
                json!({"doc_id": doc, "decision": choice}),
            )
            .await;
        assert_eq!(r["decision"], expected, "{r}");
        assert_eq!(r["app_revision"].is_u64(), choice == "apply", "{r}");

        let resolved = c.response(pending).await;
        let out = &resolved["result"]["structuredContent"];
        assert_eq!(out["decision"], expected, "{resolved}");

        let s = bridge.state.lock().unwrap();
        assert_eq!(s.decide_requests, vec![choice.to_string()]);
        // Una conexión nueva, de un solo uso, con el propósito en el `hello`.
        assert!(s.connections >= 2, "{}", s.connections);
        assert!(
            s.hello_purposes.contains(&Some("decision".to_string())),
            "{:?}",
            s.hello_purposes
        );
        assert_eq!(
            s.hello_purposes.iter().filter(|p| p.is_none()).count(),
            1,
            "el hello normal no lleva purpose: {:?}",
            s.hello_purposes
        );
        let objects = s.tabs[0].doc["objects"].as_array().map_or(0, Vec::len);
        assert_eq!(objects, usize::from(choice == "apply"));
    }
}

#[tokio::test]
async fn decision_errors_are_explained() {
    let (bridge, mut c, _d) = live("e", true).await;
    let doc = proposal_doc(&mut c).await;

    // Sin propuesta abierta.
    let e = c
        .err(
            "tlaku_decide_proposal",
            json!({"doc_id": doc, "decision": "apply"}),
        )
        .await;
    assert!(e.contains("no open proposal"), "{e}");

    // Una decisión que no existe: la rechaza el esquema, sin llegar a la app.
    let before = bridge.state.lock().unwrap().connections;
    let r = c
        .request(
            "tools/call",
            json!({"name": "tlaku_decide_proposal", "arguments": {"doc_id": doc, "decision": "maybe"}}),
        )
        .await;
    let msg = r["error"]["message"].as_str().unwrap_or("").to_string()
        + r["result"]["content"][0]["text"].as_str().unwrap_or("");
    assert!(msg.contains("apply") && msg.contains("discard"), "{r}");
    assert_eq!(bridge.state.lock().unwrap().connections, before);

    // Un documento que no está vinculado en modo propuesta.
    let plain = c.open_empty().await;
    let e = c
        .err(
            "tlaku_decide_proposal",
            json!({"doc_id": plain, "decision": "discard"}),
        )
        .await;
    assert!(e.contains("not linked"), "{e}");
    let e = c
        .err(
            "tlaku_decide_proposal",
            json!({"doc_id": "no-existe", "decision": "discard"}),
        )
        .await;
    assert!(!e.is_empty());

    // Aplicar con un trabajo en curso: la app contesta `busy` y el agente lo entiende.
    bridge.state.lock().unwrap().propose_mode = ProposeMode::Wait;
    let pending = c
        .send_request(
            "tools/call",
            json!({"name": "tlaku_propose_in_app", "arguments": {"doc_id": doc, "wait_s": 60}}),
        )
        .await;
    bridge.wait_for_proposal().await;
    bridge.set_job_running("t1", true);
    let e = c
        .err(
            "tlaku_decide_proposal",
            json!({"doc_id": doc, "decision": "apply"}),
        )
        .await;
    assert!(e.contains("job is running"), "{e}");
    // Descartar sí se puede, y cierra la propuesta.
    c.ok(
        "tlaku_decide_proposal",
        json!({"doc_id": doc, "decision": "discard"}),
    )
    .await;
    let resolved = c.response(pending).await;
    assert_eq!(
        resolved["result"]["structuredContent"]["decision"],
        "discarded"
    );
}

#[tokio::test]
async fn an_old_app_without_the_method_is_explained() {
    let (bridge, mut c, _d) = live("o", true).await;
    bridge.state.lock().unwrap().no_decide = true;
    let doc = proposal_doc(&mut c).await;
    let e = c
        .err(
            "tlaku_decide_proposal",
            json!({"doc_id": doc, "decision": "apply"}),
        )
        .await;
    assert!(e.contains("cannot take a decision from the chat"), "{e}");
    assert!(e.contains("Tlaku window"), "{e}");
}

#[tokio::test]
async fn instructions_mention_the_chat_card_without_asking_the_agent_to_decide() {
    let dir = TempDir::new("ains");
    let mut c = Client::connect(&[dir.path()]).await;
    let init = c
        .request(
            "initialize",
            json!({"protocolVersion": "2025-11-25", "capabilities": ui_capabilities(),
                   "clientInfo": {"name": "pruebas", "version": "0"}}),
        )
        .await;
    let text = init["result"]["instructions"].as_str().unwrap();
    assert!(text.contains("MCP Apps"), "{text}");
    assert!(
        !text.contains("tlaku_decide_proposal"),
        "el agente no decide: {text}"
    );
}
