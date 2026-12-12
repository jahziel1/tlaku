//! El hijo de scripts para las pruebas (`tests/worker.rs`): llama al mismo `serve` que atiende
//! `tlaku-desktop script-worker`. **No lo usa la app.**
//!
//! Con un primer argumento se activan fallos a propósito para probar al padre (así cada prueba elige el suyo
//! sin tocar el entorno compartido):
//! `hang` (se cuelga sin leer, como un cuelgue nativo), `abort`, `exit7` (sale sin responder),
//! `garbage` (escribe basura), `huge` (escribe más que el tope de respuesta), `hang_after_reply`
//! (responde bien y se queda vivo), `slow_ok` (tarda 300 ms y luego responde bien), `alloc`
//! (pide 2 GiB: en Linux el tope del sistema lo corta; en los demás pasa). Sin argumento, es el
//! `serve` normal.

use std::io::Write;

fn main() {
    let mode = std::env::args().nth(1);
    match mode.as_deref() {
        Some("hang") => loop {
            std::hint::black_box(0u64);
        },
        Some("abort") => std::process::abort(),
        Some("exit7") => std::process::exit(7),
        Some("garbage") => {
            let _ = std::io::stdout().write_all(b"this is not json {{{\n");
            return;
        }
        Some("huge") => {
            let mut out = std::io::stdout().lock();
            let chunk = vec![b'x'; 1024 * 1024];
            for _ in 0..(tlaku_script::worker::MAX_RESPONSE_BYTES / chunk.len() + 8) {
                if out.write_all(&chunk).is_err() {
                    return;
                }
            }
            return;
        }
        Some("hang_after_reply") => {
            let _ = tlaku_script::worker::serve(std::io::stdin().lock(), std::io::stdout().lock());
            loop {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        Some("slow_ok") => {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        Some("alloc") => {
            // Primero las defensas (como en `serve`) y después 2 GiB: con el tope de 1 GiB del sistema
            // esto aborta (Linux); sin él, pasa y sigue. Antes se reservaba **antes** del tope y en Linux
            // no abortaba nunca.
            tlaku_script::worker::harden();
            let big = vec![0u8; 2 * 1024 * 1024 * 1024];
            std::hint::black_box(&big);
        }
        _ => {}
    }
    let code = tlaku_script::worker::serve(std::io::stdin().lock(), std::io::stdout().lock());
    std::process::exit(code);
}
