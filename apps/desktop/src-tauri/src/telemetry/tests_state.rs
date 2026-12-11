//! Pruebas de la agregación, los identificadores, la cola en disco, los datos del equipo y la
//! configuración. **Nada toca la carpeta real de la app**: todo va a carpetas temporales.

use super::agg::Accumulator;
use super::env::{self, InstallProbe};
use super::ids::{self, Ids};
use super::schema::*;
use super::send::{MAX_QUEUE_BATCHES, MAX_QUEUE_BYTES, Queue};
use super::tests::{TempDir, full_telemetry, schema_json, validate_batch};
use super::{Telemetry, config};
use serde_json::Value;
use std::fs;

// ---------------------------------------------------------------------------------------------
// ---------------------------------------------------------------------------------------------
// Agregación
// ---------------------------------------------------------------------------------------------

#[test]
fn feature_se_agrega_por_id() {
    let mut acc = Accumulator::default();
    for _ in 0..3 {
        acc.push(Event::Feature {
            id: "shapes.rect".into(),
            n: 2,
        });
    }
    acc.push(Event::Feature {
        id: "shapes.line".into(),
        n: 1,
    });
    let batch = acc.take_batch().unwrap();
    assert_eq!(batch.len(), 2);
    assert!(batch.contains(&Event::Feature {
        id: "shapes.rect".into(),
        n: 6
    }));
    assert!(batch.contains(&Event::Feature {
        id: "shapes.line".into(),
        n: 1
    }));
    assert!(acc.take_batch().is_none() && acc.is_empty());
}

#[test]
fn el_lote_tiene_tope_de_200_eventos_y_el_resto_va_en_otro() {
    let mut acc = Accumulator::default();
    for _ in 0..250 {
        acc.push(Event::Error {
            code: "uncoded".into(),
            place: "machine.start".into(),
        });
    }
    assert_eq!(acc.peek_batch().len(), 200, "la vista previa no saca nada");
    assert_eq!(acc.take_batch().unwrap().len(), 200);
    assert_eq!(acc.take_batch().unwrap().len(), 50);
    assert!(acc.take_batch().is_none());
}

#[test]
fn un_bucle_de_errores_no_llena_la_memoria() {
    let mut acc = Accumulator::default();
    for _ in 0..100_000 {
        acc.push(Event::Error {
            code: "uncoded".into(),
            place: "a".into(),
        });
    }
    let mut total = 0;
    while let Some(b) = acc.take_batch() {
        total += b.len();
    }
    assert_eq!(total, 2_000);
}

#[test]
fn un_lote_nunca_pasa_del_tamano_permitido() {
    let t = Telemetry::new();
    let at = format!("{}:{}", vec!["a".repeat(64); 7].join("::"), 999_999);
    assert!(is_crash_at(&at));
    for _ in 0..200 {
        t.record(Event::Crash {
            src: "rust".into(),
            at: at.clone(),
        });
    }
    let batches = t.take_batches();
    assert!(batches.len() > 1, "se parte en varios lotes");
    let schema = schema_json();
    let mut total = 0;
    for b in &batches {
        assert!(b.len() <= MAX_BATCH_BYTES + 1024);
        validate_batch(&schema, &serde_json::from_str(b).unwrap()).unwrap();
        total += serde_json::from_str::<Value>(b).unwrap()["events"]
            .as_array()
            .unwrap()
            .len();
    }
    assert_eq!(total, 200);
}

// ---------------------------------------------------------------------------------------------
// Identificadores
// ---------------------------------------------------------------------------------------------

#[test]
fn sid_y_did_son_hex_de_32_y_el_did_cambia_de_dia() {
    let dir = TempDir::new();
    let mut a = Ids::default();
    let b = Ids::default();
    assert!(is_hex32(a.sid()) && is_hex32(b.sid()));
    assert_ne!(a.sid(), b.sid(), "sid nuevo en cada arranque");

    let monday = a.did("2026-12-07", Some(&dir.0));
    assert!(is_hex32(&monday));
    assert_eq!(a.did("2026-12-07", Some(&dir.0)), monday);
    // Otro arranque el mismo día reutiliza el del disco.
    assert_eq!(Ids::default().did("2026-12-07", Some(&dir.0)), monday);
    // Al día siguiente, uno nuevo (y el archivo lo recuerda).
    let tuesday = a.did("2026-12-08", Some(&dir.0));
    assert!(is_hex32(&tuesday));
    assert_ne!(tuesday, monday);
    assert_eq!(Ids::default().did("2026-12-08", Some(&dir.0)), tuesday);
    let file: Value =
        serde_json::from_str(&fs::read_to_string(dir.0.join(ids::DAY_FILE)).unwrap()).unwrap();
    assert_eq!(file["day"], "2026-12-08");
    assert_eq!(file["did"], tuesday.as_str());
    // Archivo dañado: uno nuevo, sin fallar.
    fs::write(dir.0.join(ids::DAY_FILE), "no es json").unwrap();
    assert!(is_hex32(&Ids::default().did("2026-12-08", Some(&dir.0))));
}

#[test]
fn sin_carpeta_el_did_vive_solo_en_memoria() {
    let dir = TempDir::new();
    let mut ids = Ids::default();
    let did = ids.did("2026-12-07", None);
    assert!(is_hex32(&did));
    assert_eq!(ids.did("2026-12-07", None), did);
    assert!(dir.is_empty());
    assert!(is_hex32(&ids::random_hex()));
    assert_eq!(ids::local_day().len(), 10);
}

// ---------------------------------------------------------------------------------------------
// Cola en disco
// ---------------------------------------------------------------------------------------------

#[test]
fn la_cola_tiene_tope_de_20_lotes() {
    let dir = TempDir::new();
    let q = Queue::new(&dir.0);
    let all: Vec<String> = (0..25).map(|i| format!("{{\"n\":{i}}}")).collect();
    q.push(&all[..10]);
    q.push(&all[10..]);
    let kept = q.load();
    assert_eq!(kept.len(), MAX_QUEUE_BATCHES);
    assert_eq!(
        kept.first().unwrap(),
        "{\"n\":5}",
        "se tiran los más viejos"
    );
    assert_eq!(kept.last().unwrap(), "{\"n\":24}");
}

#[test]
fn la_cola_tiene_tope_de_512_kib() {
    let dir = TempDir::new();
    let q = Queue::new(&dir.0);
    let big = |c: char| format!("{{\"x\":\"{}\"}}", c.to_string().repeat(100 * 1024));
    q.push(&"abcdefg".chars().map(big).collect::<Vec<_>>());
    let kept = q.load();
    let bytes: usize = kept.iter().map(|l| l.len() + 1).sum();
    assert!(bytes <= MAX_QUEUE_BYTES);
    assert_eq!(kept.len(), 5, "caben 5 de ~100 KiB");
    assert!(kept.last().unwrap().contains('g') && !kept.iter().any(|l| l.contains('a')));
}

#[test]
fn quitar_de_la_cola_borra_el_archivo_al_quedar_vacia() {
    let dir = TempDir::new();
    let q = Queue::new(&dir.0);
    q.push(&["{\"a\":1}".into(), "{\"b\":2}".into()]);
    q.remove(&["{\"a\":1}".into()]);
    assert_eq!(q.load(), vec!["{\"b\":2}".to_string()]);
    q.remove(&["{\"b\":2}".into()]);
    assert!(dir.is_empty());
}

#[test]
fn al_cerrar_se_guarda_en_la_cola_sin_red() {
    let dir = TempDir::new();
    let t = full_telemetry();
    assert!(t.enable(dir.0.clone()));
    t.save_on_exit();
    let lines = Queue::new(&dir.0).load();
    assert_eq!(lines.len(), 1);
    validate_batch(&schema_json(), &serde_json::from_str(&lines[0]).unwrap()).unwrap();
    assert!(
        dir.0.join(ids::DAY_FILE).is_file(),
        "el did del día quedó guardado"
    );
    // Ya se sacó todo: un segundo cierre no duplica.
    t.save_on_exit();
    assert_eq!(Queue::new(&dir.0).load().len(), 1);
}

#[test]
fn sin_encender_no_hay_cola_ni_archivos() {
    let dir = TempDir::new();
    let t = full_telemetry();
    assert!(!t.enabled() && t.queue().is_none());
    t.save_on_exit();
    let preview = t.preview();
    assert!(!preview.enabled);
    assert!(
        !preview.batch.events.is_empty(),
        "acumula en memoria para la vista previa"
    );
    assert!(dir.is_empty());
}

// ---------------------------------------------------------------------------------------------
// Datos del equipo y configuración
// ---------------------------------------------------------------------------------------------

#[test]
fn deteccion_del_instalador() {
    let linux = |p: InstallProbe| env::detect_install(&InstallProbe { os: "linux", ..p });
    assert_eq!(
        linux(InstallProbe {
            appimage_env: true,
            exe: "/tmp/.mount_x/usr/bin/tlaku",
            ..Default::default()
        }),
        "appimage"
    );
    assert_eq!(
        linux(InstallProbe {
            flatpak_env: true,
            exe: "/app/bin/tlaku",
            ..Default::default()
        }),
        "flatpak"
    );
    assert_eq!(
        linux(InstallProbe {
            exe: "/usr/bin/tlaku",
            has_dpkg: true,
            ..Default::default()
        }),
        "deb"
    );
    assert_eq!(
        linux(InstallProbe {
            exe: "/usr/bin/tlaku",
            ..Default::default()
        }),
        "rpm"
    );
    assert_eq!(
        linux(InstallProbe {
            exe: "/home/yo/tlaku",
            ..Default::default()
        }),
        "other"
    );
    let mac = InstallProbe {
        os: "macos",
        exe: "/Applications/Tlaku.app/Contents/MacOS/tlaku",
        ..Default::default()
    };
    assert_eq!(env::detect_install(&mac), "dmg");
    let win = InstallProbe {
        os: "windows",
        has_uninstall_exe: true,
        ..Default::default()
    };
    assert_eq!(env::detect_install(&win), "nsis");
    assert_eq!(
        env::detect_install(&InstallProbe {
            os: "windows",
            ..Default::default()
        }),
        "msi"
    );
    assert_eq!(
        env::detect_install(&InstallProbe {
            os: "freebsd",
            ..Default::default()
        }),
        "other"
    );
    // El instalador detectado siempre es de la lista.
    assert!(INSTALL.contains(&env::detect_install(&win)));
}

#[test]
fn version_mayor_del_sistema() {
    let plist = "<dict><key>ProductName</key><string>macOS</string><key>ProductVersion</key>\n<string>15.2</string></dict>";
    assert_eq!(env::parse_macos_major(plist).as_deref(), Some("15"));
    assert_eq!(env::parse_macos_major("nada"), None);
    assert_eq!(
        env::parse_kernel_major("6.8.0-31-generic\n").as_deref(),
        Some("6")
    );
    assert_eq!(env::parse_kernel_major("generic"), None);
    let w11 = "\nMicrosoft Windows [Version 10.0.22631.3007]\n";
    let w10 = "Microsoft Windows [Version 10.0.19045.4170]";
    assert_eq!(env::parse_windows_major(w11).as_deref(), Some("11"));
    assert_eq!(env::parse_windows_major(w10).as_deref(), Some("10"));
    assert_eq!(env::parse_windows_major("otra cosa"), None);
}

#[test]
fn los_datos_del_equipo_cumplen_el_esquema() {
    // En los sistemas de la lista (macOS, Windows, Linux; x86_64 o aarch64) hay datos válidos.
    let info = env::detect("es", "full").expect("sistema soportado");
    info.validate().unwrap();
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
}

#[test]
fn ayudas_para_los_llamadores() {
    assert_eq!(
        normalize_firmware("  Grbl 1.1h [VER:1.1h.20190825:My Laser/dev]\n"),
        "grbl 1.1h ver1.1h.20190825my las"
    );
    assert!(is_firmware(&normalize_firmware("ÁÉÍ \u{1F600} Ruida\tV7")));
    assert_eq!(bed_label(410.0, 395.0), "400x400");
    assert_eq!(bed_label(0.0, 100.0), "");
    assert_eq!(bed_label(f64::NAN, 100.0), "");
    assert_eq!(minutes_bucket(0.5), "<1");
    assert_eq!(minutes_bucket(5.0), "5-15");
    assert_eq!(minutes_bucket(90.0), ">60");
    assert_eq!(layers_bucket(0), "1");
    assert_eq!(layers_bucket(3), "2-3");
    assert_eq!(layers_bucket(12), ">8");
    for m in [0.2, 3.0, 10.0, 30.0, 61.0] {
        assert!(JOB_MINUTES.contains(&minutes_bucket(m)));
    }
}

#[test]
fn direcciones_permitidas_y_configuracion() {
    use config::{allowed_url, parse_config};
    assert!(allowed_url(
        "https://jahziel1.github.io/tlaku/telemetria.json"
    ));
    assert!(allowed_url("http://localhost:8787/v1/batch"));
    assert!(allowed_url("http://127.0.0.1:8787/v1/batch"));
    assert!(!allowed_url("http://ejemplo.com/v1/batch"));
    assert!(!allowed_url("http://localhost.ejemplo.com/v1/batch"));
    assert!(!allowed_url("http://localhost@ejemplo.com/v1/batch"));
    assert!(!allowed_url("ftp://ejemplo.com"));
    assert!(!allowed_url("https://"));
    assert!(!allowed_url(""));
    assert!(!allowed_url("https://a b.com"));
    assert_eq!(
        parse_config(r#"{"v":1,"endpoint":"https://t.example.com/v1/batch"}"#).as_deref(),
        Some("https://t.example.com/v1/batch")
    );
    assert_eq!(
        parse_config(r#"{"v":2,"endpoint":"https://t.example.com/v1/batch"}"#),
        None
    );
    assert_eq!(
        parse_config(r#"{"v":1,"endpoint":"http://t.example.com/v1/batch"}"#),
        None
    );
    assert_eq!(parse_config(r#"{"v":1}"#), None);
    assert_eq!(parse_config("no es json"), None);
}
