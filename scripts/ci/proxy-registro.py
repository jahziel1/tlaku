#!/usr/bin/env python3
"""Proxy HTTPS mínimo para la CI: anota cada `CONNECT host:puerto` y solo abre el túnel a los
hosts permitidos; a los demás les responde 403 sin conectar.

Lo usa `telemetria-publicada.yml` para ver si la app publicada intenta mandar telemetría sin que
el lote llegue al servidor real (el host de la telemetría no se permite y el lote se queda en la
cola de la app).

Uso: proxy-registro.py <puerto> <archivo de registro> <host permitido>...
"""

import socket
import sys
import threading
from datetime import datetime, timezone


def pipe(src: socket.socket, dst: socket.socket) -> None:
    try:
        while data := src.recv(65536):
            dst.sendall(data)
    except OSError:
        pass
    finally:
        for s in (src, dst):
            try:
                s.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass


def handle(conn: socket.socket, log_path: str, allowed: set[str], lock: threading.Lock) -> None:
    try:
        head = b""
        while b"\r\n\r\n" not in head and len(head) < 16384:
            chunk = conn.recv(4096)
            if not chunk:
                return
            head += chunk
        line = head.split(b"\r\n", 1)[0].decode("latin-1")
        parts = line.split()
        method, target = (parts[0], parts[1]) if len(parts) >= 2 else ("?", "?")
        host = target.rsplit(":", 1)[0] if method == "CONNECT" else target
        ok = method == "CONNECT" and host in allowed
        with lock, open(log_path, "a", encoding="utf-8") as f:
            stamp = datetime.now(timezone.utc).strftime("%H:%M:%S")
            f.write(f"{stamp} {method} {target} {'túnel' if ok else 'rechazado'}\n")
        if not ok:
            conn.sendall(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            return
        port = int(target.rsplit(":", 1)[1])
        upstream = socket.create_connection((host, port), timeout=10)
        upstream.settimeout(None)
        conn.sendall(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        threading.Thread(target=pipe, args=(upstream, conn), daemon=True).start()
        pipe(conn, upstream)
    except OSError:
        pass
    finally:
        conn.close()


def main() -> None:
    port, log_path, *allowed = sys.argv[1:]
    lock = threading.Lock()
    server = socket.create_server(("127.0.0.1", int(port)))
    while True:
        conn, _ = server.accept()
        threading.Thread(target=handle, args=(conn, log_path, set(allowed), lock), daemon=True).start()


if __name__ == "__main__":
    main()
