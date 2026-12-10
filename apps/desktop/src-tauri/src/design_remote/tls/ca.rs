//! La raíz propia, sus restricciones, las hojas por IP y la huella (secciones 4.1 y 4.2 del diseño).
//!
//! Todo es puro: no toca el disco ni el reloj (la hora entra como parámetro). Guardar y cargar la
//! raíz es de [`super::store`].
//!
//! # Por qué las `nameConstraints` se escriben a mano
//!
//! `rcgen` 0.14 sabe poner IP y `dNSName` en la extensión, pero **no** URI, y el diseño exige las
//! tres para que ningún nombre público pase. Por eso la extensión se arma como DER (son unas pocas
//! decenas de bytes) y se agrega como extensión propia marcada crítica.
//!
//! # Por qué la raíz no se «lee» del disco con un analizador X.509
//!
//! Para firmar una hoja `rcgen` solo necesita del emisor el nombre, el método del identificador de
//! clave y la clave. Los tres se **reconstruyen** de forma determinista desde la clave y el nombre de
//! la PC ([`RootCa::from_stored`]); el certificado guardado solo se usa como bytes (para repartirlo y
//! sacar su huella). Así no hace falta la función `x509-parser` de `rcgen`.

use super::TlsError;
use rcgen::{
    BasicConstraints, CertificateParams, CustomExtension, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair, KeyUsagePurpose, PublicKeyData, SanType,
    SerialNumber,
};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, Ipv4Addr};
use time::{Duration, OffsetDateTime};

/// Vigencia de la raíz, en días (5 años; renovar obliga a reinstalar en la tablet).
pub const ROOT_VALID_DAYS: i64 = 5 * 365;
/// Nombre común de la hoja: con espacios para que ningún verificador lo tome por un nombre de host.
pub(crate) const LEAF_CN: &str = "Tlaku design server";
/// Vigencia de una hoja, en días, sin contar el margen hacia atrás.
pub const LEAF_VALID_DAYS: i64 = 30;
/// Cuánto se adelanta el `notBefore` de las hojas (tablets con el reloj atrasado).
pub const LEAF_BACKDATE_DAYS: i64 = 1;
/// Se renueva la hoja cuando le quedan menos de estos días.
pub const LEAF_RENEW_BEFORE_DAYS: i64 = 10;
/// Único nombre que la raíz permite en `dNSName` y URI: acaba en `.invalid` (RFC 6761), así que no
/// puede existir y **ningún** nombre público pasa.
pub const IMPOSSIBLE_NAME: &str = "tlaku.invalid";

/// Rangos de IP que la raíz permite: **los mismos** que acepta [`crate::remote::net::is_lan_v4`]
/// (privadas RFC 1918 y enlace local). Una prueba de `tls/tests.rs` compara ambas fuentes.
pub const LAN_V4_RANGES: [([u8; 4], u8); 4] = [
    ([10, 0, 0, 0], 8),
    ([172, 16, 0, 0], 12),
    ([192, 168, 0, 0], 16),
    ([169, 254, 0, 0], 16),
];

/// OID de `nameConstraints` (2.5.29.30).
const OID_NAME_CONSTRAINTS: [u64; 4] = [2, 5, 29, 30];

/// La raíz de la instalación: su clave y su certificado (en DER, tal como se guardó o se firmó).
pub struct RootCa {
    key: KeyPair,
    /// Parámetros reconstruidos (nombre, método de identificador, usos): lo que `rcgen` pide del
    /// emisor al firmar una hoja.
    params: CertificateParams,
    cert_der: Vec<u8>,
}

/// Hoja por IP. Vive solo en memoria.
#[derive(Clone)]
pub struct Leaf {
    /// Certificado en DER.
    pub cert_der: Vec<u8>,
    /// Clave privada en PKCS#8 DER.
    pub key_der: Vec<u8>,
    /// IP que cubre el SAN.
    pub ips: Vec<Ipv4Addr>,
    /// Fin de la validez.
    pub not_after: OffsetDateTime,
}

impl RootCa {
    /// Raíz nueva: clave nueva y certificado firmado ahora.
    pub fn generate(pc_name: &str, now: OffsetDateTime) -> Result<Self, TlsError> {
        let key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
        Self::from_key(pc_name, key, now)
    }

    /// Raíz con una clave que ya existe: reconstruye sus parámetros y **firma un certificado
    /// nuevo** con la misma clave, el mismo nombre y la misma serie. Sirve para la raíz recién
    /// creada y para recuperarse cuando falta el certificado guardado. La firma ECDSA es
    /// aleatoria: el certificado nuevo dice lo mismo pero tiene **otra huella**.
    pub fn from_key(pc_name: &str, key: KeyPair, now: OffsetDateTime) -> Result<Self, TlsError> {
        let params = root_params(pc_name, &key, now);
        let cert = params.self_signed(&key)?;
        Ok(Self {
            cert_der: cert.der().to_vec(),
            params,
            key,
        })
    }

    /// Raíz con una clave y un certificado ya guardados. Devuelve `None` si el certificado **no
    /// corresponde a la clave** (no lleva su clave pública).
    pub fn from_stored(pc_name: &str, key: KeyPair, cert_der: Vec<u8>) -> Option<Self> {
        if !cert_has_public_key(&cert_der, &key) {
            return None;
        }
        // Las fechas de `params` no se usan al firmar hojas; solo importan nombre y clave.
        let params = root_params(pc_name, &key, OffsetDateTime::now_utc());
        Some(Self {
            key,
            params,
            cert_der,
        })
    }

    /// Certificado en DER (lo que se reparte a la tablet).
    pub fn cert_der(&self) -> &[u8] {
        &self.cert_der
    }

    /// Certificado en PEM.
    pub fn cert_pem(&self) -> String {
        pem_encode("CERTIFICATE", &self.cert_der)
    }

    /// Clave privada en PEM (PKCS#8).
    pub fn key_pem(&self) -> String {
        self.key.serialize_pem()
    }

    /// Fin de la validez del certificado, leído de su DER (el que se guardó, no el de los parámetros).
    pub fn not_after(&self) -> Option<OffsetDateTime> {
        cert_not_after(&self.cert_der)
    }

    /// Huella SHA-256 del certificado.
    pub fn fingerprint(&self) -> [u8; 32] {
        Sha256::digest(&self.cert_der).into()
    }

    /// Huella en el formato que muestran los sistemas: pares hexadecimales en mayúsculas con `:`.
    pub fn fingerprint_hex(&self) -> String {
        fingerprint_hex(&self.fingerprint())
    }

    /// Firma una hoja para esas IP. `ips` no puede estar vacía.
    pub fn issue_leaf(&self, ips: &[Ipv4Addr], now: OffsetDateTime) -> Result<Leaf, TlsError> {
        self.issue(
            ips.iter().map(|ip| SanType::IpAddress(IpAddr::V4(*ip))),
            ips,
            now,
        )
    }

    /// Firma una hoja con los SAN que se le den. Solo `issue_leaf` la usa; las pruebas la usan para
    /// firmar hojas **ilegítimas** (IP pública, `dNSName`) con la misma raíz.
    fn issue(
        &self,
        sans: impl IntoIterator<Item = SanType>,
        ips: &[Ipv4Addr],
        now: OffsetDateTime,
    ) -> Result<Leaf, TlsError> {
        let sans: Vec<SanType> = sans.into_iter().collect();
        if sans.is_empty() {
            return Err(TlsError::Cert("la hoja necesita al menos una IP".into()));
        }
        let key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)?;
        let mut params = CertificateParams::default();
        // CN fijo que no parece un nombre de host (lleva espacios). Algunos verificadores (LibreSSL, el
        // `curl` de macOS) comparan un CN con forma de host contra las restricciones `dNSName` de la raíz,
        // y «Tlaku» a secas fallaba contra `tlaku.invalid` aunque la conexión fuera por IP.
        let mut dn = DistinguishedName::new();
        dn.push(DnType::CommonName, LEAF_CN);
        params.distinguished_name = dn;
        params.subject_alt_names = sans;
        params.not_before = now - Duration::days(LEAF_BACKDATE_DAYS);
        params.not_after = now + Duration::days(LEAF_VALID_DAYS);
        params.serial_number = Some(random_serial()?);
        params.is_ca = IsCa::ExplicitNoCa;
        // `digitalSignature` es obligatorio en iOS 18.4 para ECDHE.
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        let issuer = Issuer::from_params(&self.params, &self.key);
        let cert = params.signed_by(&key, &issuer)?;
        Ok(Leaf {
            cert_der: cert.der().to_vec(),
            key_der: key.serialize_der(),
            ips: ips.to_vec(),
            not_after: params.not_after,
        })
    }

    /// Ver [`RootCa::issue`]: solo para pruebas.
    #[cfg(test)]
    pub(super) fn issue_with_sans(
        &self,
        sans: Vec<SanType>,
        now: OffsetDateTime,
    ) -> Result<Leaf, TlsError> {
        self.issue(sans, &[], now)
    }
}

impl Leaf {
    /// ¿Hay que firmar otra hoja? Sí cuando quedan menos de [`LEAF_RENEW_BEFORE_DAYS`] días o cuando
    /// la IP donde se escucha ya no está en el SAN (cambió el DHCP o la red).
    pub fn needs_renewal(&self, now: OffsetDateTime, listening_ip: Ipv4Addr) -> bool {
        self.not_after - now < Duration::days(LEAF_RENEW_BEFORE_DAYS)
            || !self.ips.contains(&listening_ip)
    }
}

/// Huella como pares hexadecimales en mayúsculas separados por `:`.
pub fn fingerprint_hex(fp: &[u8; 32]) -> String {
    fp.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Parámetros de la raíz. Nombre y serie salen **de la clave** (8 hex y serie de 128 bits del SHA-256
/// de su clave pública), así que reconstruirlos da los mismos y la tablet sigue confiando.
fn root_params(pc_name: &str, key: &KeyPair, now: OffsetDateTime) -> CertificateParams {
    let spki_hash = Sha256::digest(key.subject_public_key_info());
    let id: String = spki_hash[..4].iter().map(|b| format!("{b:02x}")).collect();
    let mut dn = DistinguishedName::new();
    dn.push(
        DnType::CommonName,
        format!("Tlaku ({}) {id}", clean_pc_name(pc_name)),
    );
    dn.push(DnType::OrganizationName, "Tlaku");

    let mut serial = [0u8; 16];
    serial.copy_from_slice(&spki_hash[4..20]);
    serial[0] = (serial[0] & 0x7f) | 0x40; // positiva y siempre de 16 bytes

    let mut params = CertificateParams::default();
    params.distinguished_name = dn;
    params.serial_number = Some(SerialNumber::from_slice(&serial));
    params.not_before = now - Duration::days(1);
    params.not_after = now + Duration::days(ROOT_VALID_DAYS);
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let mut nc = CustomExtension::from_oid_content(&OID_NAME_CONSTRAINTS, name_constraints_der());
    nc.set_criticality(true);
    params.custom_extensions = vec![nc];
    params
}

/// Nombre de la PC apto para un CN: sin control, sin paréntesis y de hasta 40 caracteres.
fn clean_pc_name(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '(' && *c != ')')
        .take(40)
        .collect();
    let s = s.trim();
    if s.is_empty() { "PC".into() } else { s.into() }
}

/// Cuerpo DER de la extensión `nameConstraints`:
/// `SEQUENCE { permitted [0] { subtree* } }` con las IP de [`LAN_V4_RANGES`] y `dNSName` y URI
/// [`IMPOSSIBLE_NAME`]. Sin `excluded` ni `minimum`/`maximum`.
fn name_constraints_der() -> Vec<u8> {
    let mut subtrees = Vec::new();
    for (addr, prefix) in LAN_V4_RANGES {
        let mut base = Vec::with_capacity(8);
        base.extend_from_slice(&addr);
        base.extend_from_slice(&(!0u32 << (32 - u32::from(prefix))).to_be_bytes());
        subtrees.extend(tlv(0x30, &tlv(0x87, &base))); // iPAddress [7]
    }
    subtrees.extend(tlv(0x30, &tlv(0x82, IMPOSSIBLE_NAME.as_bytes()))); // dNSName [2]
    subtrees.extend(tlv(0x30, &tlv(0x86, IMPOSSIBLE_NAME.as_bytes()))); // uniformResourceIdentifier [6]
    tlv(0x30, &tlv(0xA0, &subtrees)) // permittedSubtrees [0]
}

/// Un elemento DER: etiqueta, longitud y contenido.
fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let len = content.len();
    if len < 0x80 {
        out.push(len as u8);
    } else {
        let bytes = len.to_be_bytes();
        let skip = bytes.iter().take_while(|b| **b == 0).count();
        out.push(0x80 | (bytes.len() - skip) as u8);
        out.extend_from_slice(&bytes[skip..]);
    }
    out.extend_from_slice(content);
    out
}

/// ¿El certificado lleva la clave pública de `key`? Busca el `SubjectPublicKeyInfo` de la clave
/// tal cual dentro del DER (así se sabe si corresponden sin analizar el certificado).
pub(super) fn cert_has_public_key(cert_der: &[u8], key: &KeyPair) -> bool {
    let spki = key.subject_public_key_info();
    !spki.is_empty() && cert_der.windows(spki.len()).any(|w| w == spki.as_slice())
}

/// Lee un elemento DER: `(etiqueta, contenido, resto)`.
fn der_next(buf: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = buf.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (len, rest) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let n = usize::from(first & 0x7f);
        if n == 0 || n > 4 || rest.len() < n {
            return None;
        }
        let len = rest[..n]
            .iter()
            .fold(0usize, |a, b| (a << 8) | usize::from(*b));
        (len, &rest[n..])
    };
    (rest.len() >= len).then(|| (tag, &rest[..len], &rest[len..]))
}

/// `notAfter` de un certificado X.509 en DER (`UTCTime` o `GeneralizedTime`).
pub(super) fn cert_not_after(cert_der: &[u8]) -> Option<OffsetDateTime> {
    let (_, cert, _) = der_next(cert_der)?; // Certificate
    let (_, mut tbs, _) = der_next(cert)?; // tbsCertificate
    // [0] version (opcional), serie, algoritmo, emisor, validez.
    let (tag, _, rest) = der_next(tbs)?;
    tbs = if tag == 0xA0 { rest } else { tbs };
    for _ in 0..3 {
        tbs = der_next(tbs)?.2; // serie, algoritmo, emisor
    }
    let (_, validity, _) = der_next(tbs)?;
    let after = der_next(validity)?.2; // se salta notBefore
    let (tag, text, _) = der_next(after)?;
    let text = std::str::from_utf8(text).ok()?.strip_suffix('Z')?;
    let (year, rest) = match tag {
        0x17 => {
            let yy: i32 = text.get(..2)?.parse().ok()?;
            (if yy >= 50 { 1900 + yy } else { 2000 + yy }, text.get(2..)?)
        }
        0x18 => (text.get(..4)?.parse().ok()?, text.get(4..)?),
        _ => return None,
    };
    let field = |i: usize| -> Option<u8> { rest.get(i * 2..i * 2 + 2)?.parse().ok() };
    let date =
        time::Date::from_calendar_date(year, time::Month::try_from(field(0)?).ok()?, field(1)?)
            .ok()?;
    let clock = time::Time::from_hms(field(2)?, field(3)?, field(4)?).ok()?;
    Some(date.with_time(clock).assume_utc())
}

/// Serie aleatoria de 128 bits, positiva y de 16 bytes.
fn random_serial() -> Result<SerialNumber, TlsError> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| TlsError::Cert(format!("sin azar del sistema: {e}")))?;
    b[0] = (b[0] & 0x7f) | 0x40;
    Ok(SerialNumber::from_slice(&b))
}

/// PEM con líneas de 64 caracteres.
pub fn pem_encode(label: &str, der: &[u8]) -> String {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        out.push('\n');
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

/// Cuerpo DER de un PEM de ese tipo; `None` si no es válido.
pub fn pem_decode(label: &str, pem: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let begin = format!("-----BEGIN {label}-----");
    let end = format!("-----END {label}-----");
    let start = pem.find(&begin)? + begin.len();
    let stop = pem[start..].find(&end)? + start;
    let body: String = pem[start..stop]
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(body)
        .ok()
        .filter(|d| !d.is_empty())
}
