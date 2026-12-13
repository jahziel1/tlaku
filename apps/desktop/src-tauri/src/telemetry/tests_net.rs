//! Pruebas del envío contra un servidor local de prueba (sin red real): respuestas 204, 400 y 500,
//! `User-Agent`, lectura de la configuración y espera de un trabajo en curso.

use super::send::{self, Outcome, Queue};
use super::tests::TempDir;
use super::{Busy, Telemetry, Timing, config};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    user_agent: String,
    content_type: String,
    body: String,
}

struct Server {
    port: u16,
    /// Respuestas a los `POST`, en orden; si se acaban, `default`.
    statuses: Arc<Mutex<VecDeque<u16>>>,
    default: u16,
    requests: Arc<Mutex<Vec<Req>>>,
}

impl Server {
    fn start(default: u16, statuses: &[u16]) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let statuses = Arc::new(Mutex::new(
            statuses.iter().copied().collect::<VecDeque<_>>(),
        ));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (st, rq) = (statuses.clone(), requests.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                handle(stream, port, default, &st, &rq);
            }
        });
        Self {
            port,
            statuses,
            default,
            requests,
        }
    }

    fn endpoint(&self) -> String {
        format!("http://127.0.0.1:{}/v1/batch", self.port)
    }

    fn config_url(&self) -> String {
        format!("http://127.0.0.1:{}/telemetria.json", self.port)
    }

    fn posts(&self) -> Vec<Req> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.method == "POST")
            .cloned()
            .collect()
    }

    fn all(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

fn handle(
    mut stream: TcpStream,
    port: u16,
    default: u16,
    statuses: &Mutex<VecDeque<u16>>,
    requests: &Mutex<Vec<Req>>,
) {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let (head_end, length) = loop {
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 {
            return;
        }
        data.extend_from_slice(&buf[..n]);
        if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..i]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|l| {
                    l.strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            break (i + 4, length);
        }
    };
    while data.len() < head_end + length {
        let n = stream.read(&mut buf).unwrap_or(0);
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
    }
    let head = String::from_utf8_lossy(&data[..head_end]).to_string();
    let header = |name: &str| {
        head.lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim()
                    .eq_ignore_ascii_case(name)
                    .then(|| v.trim().to_string())
            })
            .unwrap_or_default()
    };
    let mut first = head.lines().next().unwrap_or("").split(' ');
    let (method, path) = (
        first.next().unwrap_or("").to_string(),
        first.next().unwrap_or("").to_string(),
    );
    requests.lock().unwrap().push(Req {
        method: method.clone(),
        path: path.clone(),
        user_agent: header("user-agent"),
        content_type: header("content-type"),
        body: String::from_utf8_lossy(&data[head_end..]).to_string(),
    });
    let reply = if method == "GET" && path == "/telemetria.json" {
        let body = format!("{{\"v\":1,\"endpoint\":\"http://127.0.0.1:{port}/v1/batch\"}}");
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    } else {
        let status = statuses.lock().unwrap().pop_front().unwrap_or(default);
        format!("HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
    };
    let _ = stream.write_all(reply.as_bytes());
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

fn idle() -> Busy {
    Arc::new(|| false)
}

fn fast() -> Timing {
    Timing {
        first: Duration::from_millis(20),
        interval: Duration::from_millis(20),
        idle_poll: Duration::from_millis(10),
    }
}

fn client() -> reqwest::Client {
    config::client().unwrap()
}

#[test]
fn respuestas_204_400_y_500() {
    let cases = [
        (204, Outcome::Sent),
        (200, Outcome::Sent),
        (400, Outcome::Dropped),
        (413, Outcome::Dropped),
        (500, Outcome::Retry),
        (503, Outcome::Retry),
        (302, Outcome::Retry),
    ];
    for (status, expected) in cases {
        let server = Server::start(status, &[]);
        let got = block_on(send::post(&client(), &server.endpoint(), "{\"a\":1}"));
        assert_eq!(got, expected, "respuesta {status}");
    }
    // Sin servidor (puerto cerrado): fallo de red = reintentar.
    let closed = {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        format!(
            "http://127.0.0.1:{}/v1/batch",
            l.local_addr().unwrap().port()
        )
    };
    assert_eq!(
        block_on(send::post(&client(), &closed, "{}")),
        Outcome::Retry
    );
}

#[test]
fn llega_el_user_agent_de_tlaku_y_el_json() {
    let server = Server::start(204, &[]);
    block_on(send::post(&client(), &server.endpoint(), "{\"v\":1}"));
    let req = server.posts().pop().unwrap();
    assert_eq!(
        req.user_agent,
        format!("Tlaku/{}", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(req.content_type, "application/json");
    assert_eq!(req.path, "/v1/batch");
    assert_eq!(req.body, "{\"v\":1}");
}

#[test]
fn la_cola_se_vacia_con_204_se_descarta_con_400_y_se_queda_con_500() {
    let batches: Vec<String> = (0..3).map(|i| format!("{{\"n\":{i}}}")).collect();

    // 204: sale todo y el archivo desaparece.
    let (server, dir) = (Server::start(204, &[]), TempDir::new());
    let q = Queue::new(&dir.0);
    q.push(&batches);
    assert!(block_on(send::flush_queue(
        &client(),
        &server.endpoint(),
        &q
    )));
    assert_eq!(server.posts().len(), 3);
    assert!(dir.is_empty());

    // 400: se descartan (no se reintentan).
    let (server, dir) = (Server::start(400, &[]), TempDir::new());
    let q = Queue::new(&dir.0);
    q.push(&batches);
    assert!(block_on(send::flush_queue(
        &client(),
        &server.endpoint(),
        &q
    )));
    assert_eq!(server.posts().len(), 3);
    assert!(dir.is_empty());

    // 500: se detiene en el primer fallo y todo se queda en la cola.
    let (server, dir) = (Server::start(500, &[]), TempDir::new());
    let q = Queue::new(&dir.0);
    q.push(&batches);
    assert!(!block_on(send::flush_queue(
        &client(),
        &server.endpoint(),
        &q
    )));
    assert_eq!(server.posts().len(), 1, "sin reintentos en bucle");
    assert_eq!(q.load(), batches);

    // Mezcla: el primero sale, el segundo falla; el segundo y el tercero siguen en la cola.
    let (server, dir) = (Server::start(204, &[204, 500]), TempDir::new());
    let q = Queue::new(&dir.0);
    q.push(&batches);
    assert!(!block_on(send::flush_queue(
        &client(),
        &server.endpoint(),
        &q
    )));
    assert_eq!(q.load(), batches[1..].to_vec());
}

#[test]
fn un_lote_nuevo_que_falla_va_a_la_cola() {
    let (server, dir) = (Server::start(500, &[]), TempDir::new());
    let q = Queue::new(&dir.0);
    let batches: Vec<String> = vec!["{\"a\":1}".into(), "{\"b\":2}".into()];
    block_on(send::deliver(
        &client(),
        &server.endpoint(),
        Some(&q),
        batches.clone(),
    ));
    assert_eq!(
        server.posts().len(),
        1,
        "tras el primer fallo no se insiste"
    );
    assert_eq!(q.load(), batches);
}

fn enabled(dir: &TempDir) -> Telemetry {
    let t = Telemetry::new();
    assert!(t.enable(dir.0.clone()));
    t
}

#[test]
fn el_arranque_pide_la_configuracion_y_vacia_la_cola() {
    let (server, dir) = (Server::start(204, &[]), TempDir::new());
    let t = enabled(&dir);
    let previous = vec!["{\"old\":1}".to_string(), "{\"old\":2}".to_string()];
    t.queue().unwrap().push(&previous);
    let (_, endpoint) = block_on(super::startup(&t, &server.config_url(), &idle(), &fast()))
        .expect("configuración válida");
    assert_eq!(endpoint, server.endpoint());
    let paths: Vec<String> = server
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|r| format!("{} {}", r.method, r.path))
        .collect();
    assert_eq!(
        paths,
        ["GET /telemetria.json", "POST /v1/batch", "POST /v1/batch"]
    );
    assert!(t.queue().unwrap().load().is_empty());
    // El pedido de configuración también lleva el User-Agent y ningún cuerpo ni identificador.
    let get = server.requests.lock().unwrap()[0].clone();
    assert_eq!(
        get.user_agent,
        format!("Tlaku/{}", env!("CARGO_PKG_VERSION"))
    );
    assert!(get.body.is_empty());
}

#[test]
fn sin_configuracion_valida_no_se_manda_nada_y_la_cola_queda() {
    let dir = TempDir::new();
    let t = enabled(&dir);
    t.queue().unwrap().push(&["{\"old\":1}".to_string()]);
    // Dirección sin servidor: el arranque no manda y no reintenta.
    let closed = {
        let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        format!(
            "http://127.0.0.1:{}/telemetria.json",
            l.local_addr().unwrap().port()
        )
    };
    assert!(block_on(super::startup(&t, &closed, &idle(), &fast())).is_none());
    assert_eq!(t.queue().unwrap().load().len(), 1);
    // Una configuración con otra versión tampoco vale (el servidor de prueba devuelve 404 aquí).
    let server = Server::start(404, &[]);
    let wrong = format!("http://127.0.0.1:{}/otra.json", server.port);
    assert!(block_on(super::startup(&t, &wrong, &idle(), &fast())).is_none());
    assert!(server.posts().is_empty());
}

#[test]
fn la_primera_sesion_sale_a_los_first_sin_esperar_el_intervalo() {
    // Quien abre la app una sola vez también cuenta: lo de esta sesión sale a `first` de abrir,
    // no a las 4 h ni en un arranque siguiente.
    let (server, dir) = (Server::start(204, &[]), TempDir::new());
    let t: &'static Telemetry = Box::leak(Box::new(enabled(&dir)));
    t.record(super::Event::SessionStart);
    let timing = Timing {
        first: Duration::from_millis(50),
        interval: Duration::from_secs(3600),
        idle_poll: Duration::from_millis(10),
    };
    let run = super::run(t, server.config_url(), idle(), timing);
    // `run` no termina nunca (espera el siguiente intervalo): se corta a los 2 s.
    block_on(async {
        let _ = tokio::time::timeout(Duration::from_secs(2), run).await;
    });
    let posts = server.posts();
    assert_eq!(posts.len(), 1, "un solo envío antes del intervalo de 1 h");
    assert!(posts[0].body.contains("session_start"));
    assert!(t.queue().unwrap().load().is_empty());
}

#[test]
fn un_turno_manda_lo_acumulado_y_lo_que_falla_queda_en_la_cola() {
    let (server, dir) = (Server::start(204, &[]), TempDir::new());
    let t = enabled(&dir);
    t.record(super::Event::SessionStart);
    t.record(super::Event::Feature {
        id: "shapes.rect".into(),
        n: 3,
    });
    let c = client();
    block_on(super::tick(&t, &c, &server.endpoint(), &idle(), &fast()));
    let posts = server.posts();
    assert_eq!(posts.len(), 1);
    assert!(posts[0].body.contains("shapes.rect") && posts[0].body.contains("session_start"));
    assert!(t.queue().unwrap().load().is_empty());
    // Con el servidor caído (500), el siguiente turno guarda el lote en la cola.
    let failing = Server::start(500, &[]);
    t.record(super::Event::Feature {
        id: "shapes.line".into(),
        n: 1,
    });
    block_on(super::tick(&t, &c, &failing.endpoint(), &idle(), &fast()));
    let queued = t.queue().unwrap().load();
    assert_eq!(queued.len(), 1);
    assert!(queued[0].contains("shapes.line"));
    // Y si ya había algo pendiente que no sale, lo nuevo no se intenta: va directo a la cola.
    t.record(super::Event::Feature {
        id: "shapes.ellipse".into(),
        n: 1,
    });
    block_on(super::tick(&t, &c, &failing.endpoint(), &idle(), &fast()));
    assert_eq!(
        failing.posts().len(),
        2,
        "uno por turno: el viejo de la cola, no el nuevo"
    );
    assert_eq!(t.queue().unwrap().load().len(), 2);
}

#[test]
fn con_un_trabajo_en_curso_no_se_manda_hasta_que_termina() {
    let (server, dir) = (Server::start(204, &[]), TempDir::new());
    let t = enabled(&dir);
    t.record(super::Event::Feature {
        id: "shapes.rect".into(),
        n: 1,
    });
    let working = Arc::new(AtomicBool::new(true));
    let polls = Arc::new(AtomicUsize::new(0));
    let busy: Busy = {
        let (working, polls) = (working.clone(), polls.clone());
        Arc::new(move || {
            polls.fetch_add(1, Ordering::SeqCst);
            working.load(Ordering::SeqCst)
        })
    };
    let finish = {
        let working = working.clone();
        let (server_requests, polls) = (server.requests.clone(), polls.clone());
        thread::spawn(move || {
            while polls.load(Ordering::SeqCst) < 4 {
                thread::sleep(Duration::from_millis(5));
            }
            // Mientras había trabajo no llegó ningún pedido.
            let during = server_requests.lock().unwrap().len();
            working.store(false, Ordering::SeqCst);
            during
        })
    };
    block_on(super::tick(
        &t,
        &client(),
        &server.endpoint(),
        &busy,
        &fast(),
    ));
    assert_eq!(finish.join().unwrap(), 0, "nada salió durante el trabajo");
    assert_eq!(server.posts().len(), 1, "salió al terminar");
}

#[test]
fn sin_direccion_de_configuracion_no_hay_red_ni_archivos() {
    let (server, dir) = (Server::start(204, &[]), TempDir::new());
    let t = Telemetry::new();
    // `begin` sin dirección: solo anota `session_start` en memoria.
    assert!(super::begin(&t, None, Some(dir.0.clone())).is_none());
    assert!(!t.enabled());
    t.record(super::Event::Feature {
        id: "shapes.rect".into(),
        n: 1,
    });
    t.save_on_exit();
    block_on(super::tick(
        &t,
        &client(),
        &server.endpoint(),
        &idle(),
        &fast(),
    ));
    assert_eq!(server.all(), 0, "ni un pedido");
    assert!(dir.is_empty(), "ni un archivo");
    // La vista previa sí funciona, con `enabled: false`.
    let preview = t.preview();
    assert!(!preview.enabled && preview.batch.events.len() == 2);
    assert!(dir.is_empty());
    // Con la dirección, `begin` enciende y devuelve la dirección para la tarea de fondo.
    let on = Telemetry::new();
    let url = server.config_url();
    assert_eq!(
        super::begin(&on, Some(url.clone()), Some(dir.0.clone())),
        Some(url)
    );
    assert!(on.enabled());
    // Sin carpeta de datos tampoco se enciende.
    let no_dir = Telemetry::new();
    assert!(super::begin(&no_dir, Some(server.config_url()), None).is_none() && !no_dir.enabled());
    let _ = server.statuses.lock().unwrap().len() + server.default as usize;
}
