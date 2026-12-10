//! Emparejamiento de la tablet de diseño: código de un solo uso, sesiones y candado de editor.
//!
//! - La PC crea un **código** al azar (128 bits) que viaja en el QR dentro del fragmento de la URL
//!   (`#pair=<código>`: el navegador nunca lo manda al servidor). Caduca a los [`CODE_TTL`], sirve
//!   **una sola vez** y uno nuevo anula al anterior.
//! - La tablet lo canjea por una **sesión** (cookie `HttpOnly` con otro secreto al azar). El código
//!   ya no vale; la sesión caduca por inactividad ([`SESSION_IDLE`]) o cuando la PC la expulsa.
//! - Los canjes fallidos se cuentan por dirección: pasado [`MAX_FAILS`] esa dirección queda
//!   bloqueada [`LOCKOUT`], incluso si luego manda un código bueno.
//! - **Candado de editor:** solo una sesión a la vez puede tener la conexión de edición abierta. Si
//!   la conexión se cae, la misma sesión conserva el candado [`GRACE`] para reconectar (recargar la
//!   página, cambiar de red) sin que otra tablet se lo quite; después queda libre.
//!
//! Nada aquí toca la red ni el reloj: el tiempo entra como parámetro, para probarlo sin esperar.

use crate::remote::auth::{FAIL_WINDOW, LOCKOUT, MAX_FAILS, ct_eq, random_hex};
use serde::Serialize;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::watch;

/// Cuánto vale un código de emparejamiento.
pub const CODE_TTL: Duration = Duration::from_secs(120);
/// Sesiones simultáneas máximas; al llenarse sale la que lleva más tiempo sin actividad.
pub const MAX_SESSIONS: usize = 4;
/// Una sesión sin actividad caduca pasado este tiempo.
pub const SESSION_IDLE: Duration = Duration::from_secs(12 * 60 * 60);
/// Tras caerse la conexión, la sesión que tenía el candado lo conserva este tiempo.
pub const GRACE: Duration = Duration::from_secs(30);
/// Direcciones distintas que se recuerdan para el límite de intentos.
const MAX_TRACKED_IPS: usize = 128;

/// Por qué no se aceptó un canje.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairError {
    /// No hay código vigente, caducó, ya se usó o no coincide.
    BadCode,
    /// Demasiados fallos desde esa dirección; faltan estos segundos.
    Locked { retry_after_s: u64 },
}

/// Por qué no se dio el candado de editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorBusy {
    /// Otra tablet (con esta etiqueta) es el editor ahora.
    Held { holder: String },
}

/// La sesión recién creada, que el servidor entrega como cookie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// Valor de la cookie (secreto).
    pub secret: String,
    /// Identificador corto y público: sirve para expulsarla desde la PC.
    pub id: String,
}

/// Una sesión autenticada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: String,
    pub label: String,
}

/// Quién edita ahora y por qué conexión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorTicket {
    /// Número de conexión: solo la más reciente de la sesión vale.
    pub conn: u64,
}

/// Una tablet emparejada, tal como la ve la PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionView {
    pub id: String,
    /// Aparato y navegador aproximados (`iPad · Safari`).
    pub label: String,
    pub ip: String,
    /// Entró, en milisegundos desde 1970.
    pub since_ms: u64,
    /// Tiene el candado de editor.
    pub editor: bool,
    /// La conexión de edición está abierta ahora.
    pub connected: bool,
}

struct Code {
    value: String,
    expires: Instant,
}

struct Session {
    secret: String,
    id: String,
    ip: IpAddr,
    label: String,
    created_ms: u64,
    last_seen: Instant,
}

struct Lock {
    session_id: String,
    conn: u64,
    /// `Some` = la conexión se cayó en ese momento y el candado está en gracia.
    released_at: Option<Instant>,
}

#[derive(Default)]
struct Fails {
    count: u32,
    first: Option<Instant>,
    locked_until: Option<Instant>,
}

#[derive(Default)]
struct Inner {
    code: Option<Code>,
    sessions: Vec<Session>,
    fails: HashMap<IpAddr, Fails>,
    lock: Option<Lock>,
    next_conn: u64,
}

/// Estado de emparejamiento y candado del servidor de diseño.
pub struct Pairing {
    inner: Mutex<Inner>,
    /// Avisa a las conexiones abiertas que algo cambió (expulsión, relevo, fin): cada una revisa si
    /// sigue siendo válida con [`Pairing::is_current`].
    changed: watch::Sender<u64>,
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Default for Pairing {
    fn default() -> Self {
        Self::new()
    }
}

impl Pairing {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
            changed: watch::channel(0).0,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn bump(&self) {
        self.changed.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// Para que cada conexión se entere de los cambios.
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    // --- código ---

    /// Código nuevo (anula el anterior). Devuelve el valor y cuántos segundos vale.
    pub fn new_code(&self, now: Instant) -> (String, u64) {
        let value = random_hex(16);
        self.lock().code = Some(Code {
            value: value.clone(),
            expires: now + CODE_TTL,
        });
        (value, CODE_TTL.as_secs())
    }

    /// Segundos que le quedan al código vigente.
    pub fn code_remaining(&self, now: Instant) -> Option<u64> {
        let g = self.lock();
        g.code
            .as_ref()
            .filter(|c| c.expires > now)
            .map(|c| c.expires - now)
            .map(|d| d.as_secs() + u64::from(d.subsec_nanos() > 0))
    }

    /// Canjea el código por una sesión. Un código bueno se gasta en el acto.
    pub fn redeem(
        &self,
        ip: IpAddr,
        label: &str,
        code: &str,
        now: Instant,
    ) -> Result<Grant, PairError> {
        let mut g = self.lock();
        if g.fails.len() > MAX_TRACKED_IPS {
            g.fails.retain(|_, f| {
                f.locked_until.is_some_and(|u| u > now)
                    || f.first.is_some_and(|t| now.duration_since(t) < FAIL_WINDOW)
            });
        }
        if let Some(until) = g.fails.get(&ip).and_then(|f| f.locked_until)
            && until > now
        {
            return Err(PairError::Locked {
                retry_after_s: (until - now).as_secs() + 1,
            });
        }
        let valid = match &g.code {
            Some(c) if c.expires > now => ct_eq(c.value.as_bytes(), code.trim().as_bytes()),
            _ => false,
        };
        // Un código vencido se tira aunque el intento falle, para que no quede a la vista.
        if g.code.as_ref().is_some_and(|c| c.expires <= now) {
            g.code = None;
        }
        if !valid {
            let f = g.fails.entry(ip).or_default();
            if f.first.is_none_or(|t| now.duration_since(t) > FAIL_WINDOW) {
                f.first = Some(now);
                f.count = 0;
            }
            f.count += 1;
            if f.count >= MAX_FAILS {
                f.locked_until = Some(now + LOCKOUT);
                f.count = 0;
                f.first = None;
            }
            return Err(PairError::BadCode);
        }
        g.fails.remove(&ip);
        g.code = None;
        let grant = Grant {
            secret: random_hex(32),
            id: random_hex(4),
        };
        // Se hace sitio: sale la sesión más inactiva (y, si tenía el candado, lo pierde).
        while g.sessions.len() >= MAX_SESSIONS {
            let Some(oldest) = g
                .sessions
                .iter()
                .enumerate()
                .min_by_key(|(_, s)| s.last_seen)
                .map(|(i, _)| i)
            else {
                break;
            };
            let gone = g.sessions.remove(oldest);
            if g.lock.as_ref().is_some_and(|l| l.session_id == gone.id) {
                g.lock = None;
            }
        }
        g.sessions.push(Session {
            secret: grant.secret.clone(),
            id: grant.id.clone(),
            ip,
            label: label.to_string(),
            created_ms: unix_ms(),
            last_seen: now,
        });
        drop(g);
        self.bump();
        Ok(grant)
    }

    // --- sesiones ---

    /// ¿Es una sesión vigente? Recorre todas (sin cortar al primer acierto) y renueva su actividad.
    pub fn authenticate(&self, secret: &str, now: Instant) -> Option<SessionInfo> {
        let mut g = self.lock();
        let before = g.sessions.len();
        let held = g.lock.as_ref().map(|l| l.session_id.clone());
        g.sessions
            .retain(|s| now.duration_since(s.last_seen) < SESSION_IDLE);
        let expired = g.sessions.len() != before;
        if expired
            && let Some(h) = held
            && !g.sessions.iter().any(|s| s.id == h)
        {
            g.lock = None;
        }
        let mut found = None;
        for s in &mut g.sessions {
            if ct_eq(s.secret.as_bytes(), secret.as_bytes()) {
                found = Some(s);
            }
        }
        let s = found?;
        s.last_seen = now;
        Some(SessionInfo {
            id: s.id.clone(),
            label: s.label.clone(),
        })
    }

    /// Expulsa una sesión (y su candado). `true` si existía.
    pub fn kick(&self, id: &str) -> bool {
        let mut g = self.lock();
        let before = g.sessions.len();
        g.sessions.retain(|s| s.id != id);
        let removed = g.sessions.len() != before;
        if g.lock.as_ref().is_some_and(|l| l.session_id == id) {
            g.lock = None;
        }
        drop(g);
        if removed {
            self.bump();
        }
        removed
    }

    /// Expulsa a todas, anula el código y libera el candado.
    pub fn revoke_all(&self) {
        let mut g = self.lock();
        g.sessions.clear();
        g.code = None;
        g.lock = None;
        drop(g);
        self.bump();
    }

    // --- candado de editor ---

    /// Pide el candado para la sesión `session_id`. Lo da si está libre, si venció la gracia de
    /// otra sesión o si ya era de esta (una conexión nueva releva a la vieja).
    pub fn acquire_editor(
        &self,
        session_id: &str,
        now: Instant,
    ) -> Result<EditorTicket, EditorBusy> {
        let mut g = self.lock();
        if let Some(l) = &g.lock
            && l.session_id != session_id
        {
            let reserved = l.released_at.is_none_or(|t| now.duration_since(t) < GRACE);
            if reserved {
                let holder = g
                    .sessions
                    .iter()
                    .find(|s| s.id == l.session_id)
                    .map_or_else(String::new, |s| s.label.clone());
                return Err(EditorBusy::Held { holder });
            }
        }
        g.next_conn += 1;
        let conn = g.next_conn;
        g.lock = Some(Lock {
            session_id: session_id.to_string(),
            conn,
            released_at: None,
        });
        drop(g);
        // Avisa a la conexión vieja de la misma sesión, si la había.
        self.bump();
        Ok(EditorTicket { conn })
    }

    /// ¿Sigue valiendo esta conexión? (no la relevó otra, ni se expulsó la sesión).
    pub fn is_current(&self, session_id: &str, conn: u64) -> bool {
        let g = self.lock();
        g.sessions.iter().any(|s| s.id == session_id)
            && g.lock
                .as_ref()
                .is_some_and(|l| l.session_id == session_id && l.conn == conn)
    }

    /// La conexión se cerró: el candado queda en gracia para la misma sesión.
    pub fn release_editor(&self, conn: u64, now: Instant) {
        let mut g = self.lock();
        if let Some(l) = g.lock.as_mut()
            && l.conn == conn
        {
            l.released_at = Some(now);
        }
        drop(g);
        self.bump();
    }

    /// Anota actividad de la conexión (los latidos mantienen viva la sesión).
    pub fn touch(&self, session_id: &str, now: Instant) {
        let mut g = self.lock();
        if let Some(s) = g.sessions.iter_mut().find(|s| s.id == session_id) {
            s.last_seen = now;
        }
    }

    // --- vista para la PC ---

    /// Lista para el diálogo de la PC.
    pub fn views(&self, now: Instant) -> Vec<SessionView> {
        let mut g = self.lock();
        g.sessions
            .retain(|s| now.duration_since(s.last_seen) < SESSION_IDLE);
        let lock = g
            .lock
            .as_ref()
            .map(|l| (l.session_id.clone(), l.released_at.is_none()));
        g.sessions
            .iter()
            .map(|s| {
                let (editor, connected) = match &lock {
                    Some((id, live)) if *id == s.id => (true, *live),
                    _ => (false, false),
                };
                SessionView {
                    id: s.id.clone(),
                    label: s.label.clone(),
                    ip: s.ip.to_string(),
                    since_ms: s.created_ms,
                    editor,
                    connected,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(n: u8) -> IpAddr {
        IpAddr::from([192, 168, 1, n])
    }

    fn paired(p: &Pairing, now: Instant) -> Grant {
        let (code, _) = p.new_code(now);
        p.redeem(ip(2), "iPad · Safari", &code, now).unwrap()
    }

    #[test]
    fn a_code_works_once() {
        let p = Pairing::new();
        let now = Instant::now();
        let (code, ttl) = p.new_code(now);
        assert_eq!(ttl, CODE_TTL.as_secs());
        assert_eq!(code.len(), 32);
        let grant = p.redeem(ip(2), "iPad", &code, now).unwrap();
        assert_eq!(p.redeem(ip(2), "iPad", &code, now), Err(PairError::BadCode));
        assert_eq!(p.authenticate(&grant.secret, now).unwrap().id, grant.id);
        assert!(
            p.authenticate("otro", now).is_none(),
            "un secreto desconocido no entra"
        );
        assert!(
            p.authenticate(&code, now).is_none(),
            "el código no es la sesión"
        );
    }

    #[test]
    fn an_expired_code_is_rejected() {
        let p = Pairing::new();
        let now = Instant::now();
        let (code, _) = p.new_code(now);
        assert_eq!(p.code_remaining(now), Some(120));
        let late = now + CODE_TTL;
        assert_eq!(p.code_remaining(late), None);
        assert_eq!(p.redeem(ip(2), "x", &code, late), Err(PairError::BadCode));
        // Y no revive: tampoco vale una vez pasado el tiempo, aunque se pregunte antes.
        assert_eq!(p.redeem(ip(2), "x", &code, now), Err(PairError::BadCode));
    }

    #[test]
    fn a_new_code_cancels_the_old_one() {
        let p = Pairing::new();
        let now = Instant::now();
        let (old, _) = p.new_code(now);
        let (new, _) = p.new_code(now);
        assert_ne!(old, new);
        assert_eq!(p.redeem(ip(2), "x", &old, now), Err(PairError::BadCode));
        assert!(p.redeem(ip(2), "x", &new, now).is_ok());
    }

    #[test]
    fn failed_attempts_lock_the_address() {
        let p = Pairing::new();
        let now = Instant::now();
        let (code, _) = p.new_code(now);
        for _ in 0..MAX_FAILS {
            assert_eq!(p.redeem(ip(9), "x", "mal", now), Err(PairError::BadCode));
        }
        match p.redeem(ip(9), "x", &code, now) {
            Err(PairError::Locked { retry_after_s }) => assert!(retry_after_s > 0),
            other => panic!("debía estar bloqueada: {other:?}"),
        }
        // Otra dirección no se ve afectada; la bloqueada se libera pasado el castigo.
        assert!(p.redeem(ip(3), "x", &code, now).is_ok());
        let later = now + LOCKOUT;
        let (code2, _) = p.new_code(later);
        assert!(p.redeem(ip(9), "x", &code2, later).is_ok());
    }

    #[test]
    fn only_one_editor_at_a_time() {
        let p = Pairing::new();
        let now = Instant::now();
        let a = paired(&p, now);
        let (code, _) = p.new_code(now);
        let b = p.redeem(ip(3), "Android · Chrome", &code, now).unwrap();
        let ta = p.acquire_editor(&a.id, now).unwrap();
        assert!(p.is_current(&a.id, ta.conn));
        match p.acquire_editor(&b.id, now) {
            Err(EditorBusy::Held { holder }) => assert_eq!(holder, "iPad · Safari"),
            other => panic!("debía estar ocupado: {other:?}"),
        }
        // La misma sesión puede relevar a su conexión anterior.
        let ta2 = p.acquire_editor(&a.id, now).unwrap();
        assert!(!p.is_current(&a.id, ta.conn));
        assert!(p.is_current(&a.id, ta2.conn));
    }

    #[test]
    fn a_dropped_connection_keeps_the_lock_during_the_grace_period() {
        let p = Pairing::new();
        let now = Instant::now();
        let a = paired(&p, now);
        let (code, _) = p.new_code(now);
        let b = p.redeem(ip(3), "otra", &code, now).unwrap();
        let t = p.acquire_editor(&a.id, now).unwrap();
        p.release_editor(t.conn, now);
        let views = p.views(now);
        let va = views.iter().find(|v| v.id == a.id).unwrap();
        assert!(va.editor && !va.connected);
        // Dentro de la gracia nadie más entra; la misma sesión sí.
        assert!(p.acquire_editor(&b.id, now + GRACE / 2).is_err());
        // Vencida la gracia, queda libre.
        assert!(p.acquire_editor(&b.id, now + GRACE).is_ok());
        assert!(!p.is_current(&a.id, t.conn));
    }

    #[test]
    fn kicking_a_session_frees_its_lock() {
        let p = Pairing::new();
        let now = Instant::now();
        let a = paired(&p, now);
        let t = p.acquire_editor(&a.id, now).unwrap();
        assert!(p.kick(&a.id));
        assert!(!p.is_current(&a.id, t.conn));
        assert!(p.authenticate(&a.secret, now).is_none());
        assert!(!p.kick(&a.id));
        assert!(p.views(now).is_empty());
    }

    #[test]
    fn idle_sessions_expire_and_revoke_all_clears_everything() {
        let p = Pairing::new();
        let now = Instant::now();
        let a = paired(&p, now);
        assert!(p.authenticate(&a.secret, now + SESSION_IDLE / 2).is_some());
        // La actividad renueva el plazo.
        assert!(p.authenticate(&a.secret, now + SESSION_IDLE).is_some());
        let far = now + SESSION_IDLE * 3;
        assert!(p.authenticate(&a.secret, far).is_none());
        let b = paired(&p, far);
        p.new_code(far);
        p.acquire_editor(&b.id, far).unwrap();
        p.revoke_all();
        assert!(p.authenticate(&b.secret, far).is_none());
        assert_eq!(p.code_remaining(far), None);
    }

    #[test]
    fn the_oldest_session_leaves_when_full() {
        let p = Pairing::new();
        let now = Instant::now();
        let first = paired(&p, now);
        for i in 1..MAX_SESSIONS {
            let t = now + Duration::from_secs(i as u64);
            let (code, _) = p.new_code(t);
            p.redeem(ip(10 + i as u8), "x", &code, t).unwrap();
        }
        assert_eq!(p.views(now).len(), MAX_SESSIONS);
        let t = now + Duration::from_secs(60);
        let (code, _) = p.new_code(t);
        p.redeem(ip(50), "x", &code, t).unwrap();
        assert_eq!(p.views(t).len(), MAX_SESSIONS);
        assert!(p.authenticate(&first.secret, t).is_none());
    }
}
