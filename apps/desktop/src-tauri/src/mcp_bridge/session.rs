//! Una conexión del puente, como máquina de estados pura: recibe líneas y dice qué hacer.
//!
//! - La primera línea debe ser `hello` con el token correcto; si no, se cierra la conexión sin
//!   responder nada.
//! - Solo un cliente autenticado a la vez: el segundo recibe `busy` (tras un `hello` válido, para
//!   que quien no conoce el token no pueda ni saber si hay alguien conectado).
//! - Excepción: un `hello` con `"purpose": "decision"` abre una conexión **de solo decidir**: no ocupa el
//!   lugar del cliente (así se puede usar mientras la conexión principal espera su `propose_document`) y solo
//!   admite `decide_proposal`; cualquier otro método da `bad_request`.
//! - Después de autenticar, cada petición pasa por la lista cerrada de métodos y por la validación
//!   de parámetros; solo entonces llega al [`Backend`].

use super::protocol::{
    BridgeError, Code, Method, err_line, hello_is_decision, hello_result, hello_token, ok_line,
    parse_request, validate_params,
};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Quien atiende las peticiones ya validadas (la interfaz, o un doble en las pruebas).
pub trait Backend: Send + Sync + 'static {
    /// `method` nunca es `Hello`; `params` ya viene validado y en forma canónica.
    fn call(&self, method: Method, params: Value) -> Result<Value, BridgeError>;
}

/// Qué hacer tras una línea.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Mandar esta línea y seguir.
    Reply(Vec<u8>),
    /// Cerrar sin decir nada.
    Close,
    /// Mandar esta línea y cerrar.
    ReplyAndClose(Vec<u8>),
}

/// El único cliente autenticado a la vez.
#[derive(Debug, Default)]
pub struct Slot(AtomicBool);

/// Lo que se tiene mientras se ocupa el [`Slot`]; al soltarse queda libre.
#[derive(Debug)]
pub struct SlotGuard(Arc<Slot>);

impl Slot {
    pub fn try_acquire(self: &Arc<Self>) -> Option<SlotGuard> {
        self.0
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| SlotGuard(Arc::clone(self)))
    }
}

impl Drop for SlotGuard {
    fn drop(&mut self) {
        self.0.0.store(false, Ordering::Release);
    }
}

/// Estado de una conexión.
pub struct Session {
    token: Arc<str>,
    app_version: Arc<str>,
    slot: Arc<Slot>,
    guard: Option<SlotGuard>,
    /// Autenticada como conexión de solo decidir propuestas (sin ocupar el [`Slot`]).
    decide_only: bool,
}

impl Session {
    pub fn new(token: Arc<str>, app_version: Arc<str>, slot: Arc<Slot>) -> Session {
        Session {
            token,
            app_version,
            slot,
            guard: None,
            decide_only: false,
        }
    }

    pub fn authenticated(&self) -> bool {
        self.guard.is_some() || self.decide_only
    }

    /// Mensaje que se manda cuando una línea supera el tamaño máximo (y se cierra).
    pub fn too_large(&self) -> Outcome {
        if self.authenticated() {
            Outcome::ReplyAndClose(err_line(
                None,
                &BridgeError::new(Code::BadRequest, "message too large (32 MiB maximum)"),
            ))
        } else {
            Outcome::Close
        }
    }

    /// Atiende una línea. `backend` solo se llama con un cliente autenticado y una petición válida.
    pub fn handle_line(&mut self, line: &[u8], backend: &dyn Backend) -> Outcome {
        let req = match parse_request(line) {
            Ok(r) => r,
            Err(f) => {
                return if self.authenticated() {
                    Outcome::Reply(err_line(
                        f.id,
                        &BridgeError::new(Code::BadRequest, f.message),
                    ))
                } else {
                    Outcome::Close
                };
            }
        };
        if !self.authenticated() {
            return self.hello(req.id, &req.method, &req.params);
        }
        let Some(method) = Method::parse(&req.method) else {
            return Outcome::Reply(err_line(
                Some(req.id),
                &BridgeError::new(
                    Code::BadRequest,
                    format!(
                        "unknown method: `{}`",
                        req.method.chars().take(64).collect::<String>()
                    ),
                ),
            ));
        };
        if self.decide_only && method != Method::DecideProposal {
            return Outcome::Reply(err_line(
                Some(req.id),
                &BridgeError::new(
                    Code::BadRequest,
                    "this connection can only call `decide_proposal`",
                ),
            ));
        }
        let params = match validate_params(method, req.params) {
            Ok(p) => p,
            Err(e) => return Outcome::Reply(err_line(Some(req.id), &e)),
        };
        Outcome::Reply(match backend.call(method, params) {
            Ok(v) => ok_line(req.id, &v),
            Err(e) => err_line(Some(req.id), &e),
        })
    }

    fn hello(&mut self, id: u64, method: &str, params: &Value) -> Outcome {
        if method != Method::Hello.name() {
            return Outcome::Close;
        }
        let ok = hello_token(params).is_some_and(|t| super::protocol::ct_eq(t, &self.token));
        if !ok {
            return Outcome::Close;
        }
        if hello_is_decision(params) {
            self.decide_only = true;
            return Outcome::Reply(ok_line(id, &hello_result(&self.app_version)));
        }
        match self.slot.try_acquire() {
            Some(g) => {
                self.guard = Some(g);
                Outcome::Reply(ok_line(id, &hello_result(&self.app_version)))
            }
            None => Outcome::ReplyAndClose(err_line(
                Some(id),
                &BridgeError::new(Code::Busy, "another client is already connected to Tlaku"),
            )),
        }
    }
}
