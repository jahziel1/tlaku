// En Windows, no abre una consola detrás de la app en las compilaciones de lanzamiento.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `<ejecutable> mcp ...`: el servidor MCP de Tlaku por stdio, sin Tauri, sin ventana y sin
    // escribir nada propio en stdout (ese canal es solo del protocolo; los avisos van a stderr).
    // Así quien instala la app puede conectar un agente de IA sin compilar nada (Ayuda > Conectar
    // un agente de IA). En Windows la app es de subsistema "windows" en lanzamiento, así que no
    // tiene consola propia; los clientes MCP lanzan el proceso con tuberías heredadas para
    // stdin/stdout/stderr y esas funcionan igual (no verificado en Windows real).
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_ref().is_some_and(|a| a == "mcp") {
        let rest: Vec<std::ffi::OsString> = args.collect();
        std::process::exit(tlaku_mcp::main_from_args(&rest));
    }
    // `<ejecutable> script-worker`: el hijo que corre los scripts de diseño (S3). Lee una petición JSON
    // de stdin, escribe una respuesta JSON en stdout y sale; la app lo lanza con tuberías y lo mata si
    // se pasa del tiempo. Sin Tauri, sin ventana, sin archivos y sin escribir nada más en stdout.
    if first.as_ref().is_some_and(|a| a == "script-worker") {
        let code = tlaku_script::worker::serve(std::io::stdin().lock(), std::io::stdout().lock());
        std::process::exit(code);
    }
    tlaku_desktop_lib::run();
}
