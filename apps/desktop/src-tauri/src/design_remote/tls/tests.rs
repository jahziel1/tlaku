//! Pruebas de la autoridad de certificados (T3-1). Verifican con `rustls-webpki`, el mismo
//! verificador que usa `rustls`, usando la raíz como ancla. Las pruebas de disco usan una carpeta
//! temporal propia: nunca tocan la carpeta de datos de la app.

use super::ca::{LAN_V4_RANGES, LEAF_RENEW_BEFORE_DAYS, Leaf, RootCa, fingerprint_hex, pem_decode};
use super::store::{RootOrigin, RootStore};
use crate::remote::net::is_lan_v4;
use rcgen::SanType;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration as StdDuration;
use time::{Duration, OffsetDateTime};
use webpki::{ALL_VERIFICATION_ALGS, EndEntityCert, KeyUsage, anchor_from_trusted_cert};

const PC: &str = "PC de prueba";

fn ip(s: &str) -> Ipv4Addr {
    s.parse().unwrap()
}

/// Carpeta temporal que se borra al terminar.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("tlaku-tls-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        TempDir(dir)
    }

    /// La carpeta de la raíz (todavía no existe: la crea el almacén).
    fn root_dir(&self) -> PathBuf {
        self.0.join("design_remote").join("tls")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Verifica la cadena (firma, validez, restricciones y uso) de la hoja contra la raíz como ancla.
fn verify_chain(root_der: &[u8], leaf_der: &[u8], at: OffsetDateTime) -> Result<(), webpki::Error> {
    let root = CertificateDer::from(root_der.to_vec());
    let anchor = anchor_from_trusted_cert(&root)?;
    let leaf = CertificateDer::from(leaf_der.to_vec());
    let end = EndEntityCert::try_from(&leaf)?;
    let secs = u64::try_from(at.unix_timestamp()).unwrap();
    end.verify_for_usage(
        ALL_VERIFICATION_ALGS,
        &[anchor],
        &[],
        UnixTime::since_unix_epoch(StdDuration::from_secs(secs)),
        KeyUsage::server_auth(),
        None,
        None,
    )
    .map(|_| ())
}

/// Cadena y además que el SAN cubra esa IP, en el instante `at`.
fn verify(
    root_der: &[u8],
    leaf_der: &[u8],
    ip: Ipv4Addr,
    at: OffsetDateTime,
) -> Result<(), webpki::Error> {
    verify_chain(root_der, leaf_der, at)?;
    let leaf = CertificateDer::from(leaf_der.to_vec());
    EndEntityCert::try_from(&leaf)?
        .verify_is_valid_for_subject_name(&ServerName::IpAddress(IpAddr::V4(ip).into()))
}

/// Instantes `(notBefore, notAfter)` de un certificado: los dos primeros `UTCTime` del DER (en el
/// `TBSCertificate` la validez es lo único con fechas antes de las extensiones).
fn validity(der: &[u8]) -> (OffsetDateTime, OffsetDateTime) {
    let mut times = Vec::new();
    for i in 0..der.len().saturating_sub(15) {
        if der[i] == 0x17 && der[i + 1] == 13 {
            let s = &der[i + 2..i + 15];
            if s[..12].iter().all(u8::is_ascii_digit) && s[12] == b'Z' {
                let n = |k: usize| i64::from((s[k] - b'0') * 10 + (s[k + 1] - b'0'));
                let year = 2000 + n(0);
                let date = time::Date::from_calendar_date(
                    year as i32,
                    time::Month::try_from(n(2) as u8).unwrap(),
                    n(4) as u8,
                )
                .unwrap();
                let t = time::Time::from_hms(n(6) as u8, n(8) as u8, n(10) as u8).unwrap();
                times.push(date.with_time(t).assume_utc());
            }
        }
    }
    assert!(times.len() >= 2, "no hay dos fechas en el DER");
    (times[0], times[1])
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

// ---------------------------------------------------------------------------
// Autoridad
// ---------------------------------------------------------------------------

#[test]
fn leaf_for_private_ip_verifies_against_root() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    let leaf = root.issue_leaf(&[ip("192.168.1.20")], now).unwrap();
    verify(root.cert_der(), &leaf.cert_der, ip("192.168.1.20"), now).unwrap();
}

#[test]
fn leaf_with_several_ips_verifies_for_each_one() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    let ips = [
        ip("10.1.2.3"),
        ip("172.16.5.5"),
        ip("192.168.0.9"),
        ip("169.254.7.7"),
    ];
    let leaf = root.issue_leaf(&ips, now).unwrap();
    for one in ips {
        verify(root.cert_der(), &leaf.cert_der, one, now)
            .unwrap_or_else(|e| panic!("{one}: {e:?}"));
    }
    // Una IP que el SAN no lista no pasa aunque sea privada.
    assert!(verify(root.cert_der(), &leaf.cert_der, ip("192.168.0.10"), now).is_err());
}

#[test]
fn leaf_for_public_ip_signed_by_same_root_does_not_verify() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    for public in ["8.8.8.8", "11.0.0.1", "172.32.0.1", "192.169.0.1"] {
        let leaf = root
            .issue_with_sans(vec![SanType::IpAddress(IpAddr::V4(ip(public)))], now)
            .unwrap();
        assert_eq!(
            verify(root.cert_der(), &leaf.cert_der, ip(public), now),
            Err(webpki::Error::NameConstraintViolation),
            "{public} debería violar las nameConstraints"
        );
    }
}

#[test]
fn leaf_with_dns_name_signed_by_same_root_does_not_verify() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    for name in ["example.com", "evil.tlaku.invalid.example.com"] {
        let leaf = root
            .issue_with_sans(vec![SanType::DnsName(name.try_into().unwrap())], now)
            .unwrap();
        let res = verify_chain(root.cert_der(), &leaf.cert_der, now);
        assert_eq!(
            res,
            Err(webpki::Error::NameConstraintViolation),
            "{name} debería violar las nameConstraints"
        );
    }
}

#[test]
fn leaf_does_not_verify_against_another_root() {
    let now = OffsetDateTime::now_utc();
    let a = RootCa::generate(PC, now).unwrap();
    let b = RootCa::generate(PC, now).unwrap();
    let leaf = a.issue_leaf(&[ip("192.168.1.20")], now).unwrap();
    assert!(verify(b.cert_der(), &leaf.cert_der, ip("192.168.1.20"), now).is_err());
}

#[test]
fn root_has_critical_name_constraints_and_pathlen_zero() {
    let root = RootCa::generate(PC, OffsetDateTime::now_utc()).unwrap();
    let der = root.cert_der();
    // OID 2.5.29.30 seguido de `critical = TRUE`.
    assert!(
        contains(der, &[0x06, 0x03, 0x55, 0x1D, 0x1E, 0x01, 0x01, 0xFF]),
        "falta nameConstraints o no es crítica"
    );
    // Los rangos, el nombre imposible como dNSName y como URI.
    for (addr, _) in LAN_V4_RANGES {
        assert!(contains(der, &[0x87, 0x08, addr[0], addr[1]]), "{addr:?}");
    }
    assert!(contains(der, b"\x82\x0dtlaku.invalid"));
    assert!(contains(der, b"\x86\x0dtlaku.invalid"));
    // BasicConstraints: cA = TRUE, pathlen = 0.
    assert!(contains(
        der,
        &[0x30, 0x06, 0x01, 0x01, 0xFF, 0x02, 0x01, 0x00]
    ));
}

#[test]
fn name_constraints_ranges_match_is_lan_v4() {
    let in_ranges = |a: u8, b: u8, c: u8, d: u8| {
        let v = u32::from_be_bytes([a, b, c, d]);
        LAN_V4_RANGES.iter().any(|(base, prefix)| {
            let mask = !0u32 << (32 - u32::from(*prefix));
            v & mask == u32::from_be_bytes(*base) & mask
        })
    };
    for a in 0..=255u8 {
        for b in 0..=255u8 {
            for (c, d) in [(0, 0), (255, 255), (128, 1)] {
                assert_eq!(
                    in_ranges(a, b, c, d),
                    is_lan_v4(Ipv4Addr::new(a, b, c, d)),
                    "{a}.{b}.{c}.{d}"
                );
            }
        }
    }
}

#[test]
fn root_validity_is_about_five_years_and_leaf_about_thirty_one_days() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    let leaf = root.issue_leaf(&[ip("192.168.1.20")], now).unwrap();

    let (from, to) = validity(&leaf.cert_der);
    assert_eq!(to - from, Duration::days(31));
    // `notBefore` un día atrás (los certificados guardan segundos enteros).
    assert!((from - (now - Duration::days(1))).abs() <= Duration::seconds(1));
    assert!((to - leaf.not_after).abs() <= Duration::seconds(1));

    let (rfrom, rto) = validity(root.cert_der());
    assert_eq!((rto - rfrom).whole_days(), 5 * 365 + 1);
}

#[test]
fn leaf_has_only_ip_san_cn_tlaku_and_server_auth() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    let leaf = root.issue_leaf(&[ip("192.168.1.20")], now).unwrap();
    let der = &leaf.cert_der;
    assert!(contains(der, super::ca::LEAF_CN.as_bytes()));
    assert!(
        super::ca::LEAF_CN.contains(' '),
        "el CN no debe parecer un nombre de host"
    );
    // SAN (2.5.29.17): una sola IP de 4 bytes ([7]) y ningún dNSName ([2]).
    assert!(contains(der, &[0x06, 0x03, 0x55, 0x1D, 0x11]));
    assert!(contains(der, &[0x30, 0x06, 0x87, 0x04, 192, 168, 1, 20]));
    // EKU serverAuth (1.3.6.1.5.5.7.3.1).
    assert!(contains(
        der,
        &[0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01]
    ));
    // No es CA: no lleva `cA = TRUE`.
    assert!(!contains(der, &[0x30, 0x03, 0x01, 0x01, 0xFF]));
    // La hoja no lleva nameConstraints.
    assert!(!contains(der, &[0x06, 0x03, 0x55, 0x1D, 0x1E]));
}

#[test]
fn leaf_needs_renewal_by_days_left_or_missing_ip() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    let leaf: Leaf = root.issue_leaf(&[ip("192.168.1.20")], now).unwrap();
    let here = ip("192.168.1.20");

    assert!(!leaf.needs_renewal(now, here), "recién firmada");
    // Quedan 11 días: todavía no.
    assert!(!leaf.needs_renewal(now + Duration::days(19), here));
    // Quedan 9 días: sí.
    assert!(leaf.needs_renewal(now + Duration::days(21), here));
    // Justo en el umbral (10 días) todavía no; un poco después sí.
    let edge = leaf.not_after - Duration::days(LEAF_RENEW_BEFORE_DAYS);
    assert!(!leaf.needs_renewal(edge, here));
    assert!(leaf.needs_renewal(edge + Duration::seconds(1), here));
    // Vencida.
    assert!(leaf.needs_renewal(now + Duration::days(40), here));
    // La IP donde se escucha ya no está en el SAN.
    assert!(leaf.needs_renewal(now, ip("192.168.1.21")));
}

#[test]
fn renewed_leaf_works_with_the_same_root() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    let old = root.issue_leaf(&[ip("192.168.1.20")], now).unwrap();
    let later = now + Duration::days(25);
    let new = root.issue_leaf(&[ip("192.168.1.20")], later).unwrap();
    assert_ne!(old.cert_der, new.cert_der);
    verify(root.cert_der(), &new.cert_der, ip("192.168.1.20"), later).unwrap();
}

#[test]
fn leaf_expires() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    let leaf = root.issue_leaf(&[ip("192.168.1.20")], now).unwrap();
    assert!(
        verify(
            root.cert_der(),
            &leaf.cert_der,
            ip("192.168.1.20"),
            now + Duration::days(32)
        )
        .is_err()
    );
}

#[test]
fn issue_leaf_needs_an_ip() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate(PC, now).unwrap();
    assert!(root.issue_leaf(&[], now).is_err());
}

#[test]
fn fingerprint_is_sha256_of_the_der_in_hex() {
    let root = RootCa::generate(PC, OffsetDateTime::now_utc()).unwrap();
    let hex = root.fingerprint_hex();
    assert_eq!(hex.len(), 32 * 3 - 1);
    assert!(hex.split(':').all(|p| {
        p.len() == 2
            && p.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_lowercase())
    }));
    assert_eq!(hex, fingerprint_hex(&root.fingerprint()));
    // El PEM lleva exactamente el mismo DER.
    assert_eq!(
        pem_decode("CERTIFICATE", &root.cert_pem()).unwrap(),
        root.cert_der()
    );
}

// ---------------------------------------------------------------------------
// Almacén
// ---------------------------------------------------------------------------

fn files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn first_run_creates_root_files_and_reload_keeps_it() {
    let tmp = TempDir::new();
    let store = RootStore::new(tmp.root_dir());
    let now = OffsetDateTime::now_utc();

    let first = store.load_or_create(PC, now).unwrap();
    assert_eq!(first.origin, RootOrigin::Created);
    assert!(!first.origin.tablets_must_reinstall());
    // Sin temporales sueltos.
    assert_eq!(
        files(&tmp.root_dir()),
        ["root.crt.der", "root.crt.pem", "root.key.pem"]
    );

    let second = store.load_or_create(PC, now).unwrap();
    assert_eq!(second.origin, RootOrigin::Existing);
    assert_eq!(second.root.fingerprint(), first.root.fingerprint());
    assert_eq!(second.root.key_pem(), first.root.key_pem());

    // Una hoja firmada con la raíz recargada pasa con el certificado original.
    let leaf = second.root.issue_leaf(&[ip("192.168.1.20")], now).unwrap();
    verify(
        first.root.cert_der(),
        &leaf.cert_der,
        ip("192.168.1.20"),
        now,
    )
    .unwrap();
}

#[cfg(unix)]
#[test]
fn files_are_0600_and_dir_is_0700() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = TempDir::new();
    let store = RootStore::new(tmp.root_dir());
    store.load_or_create(PC, OffsetDateTime::now_utc()).unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&tmp.root_dir()), 0o700);
    for f in ["root.key.pem", "root.crt.pem", "root.crt.der"] {
        assert_eq!(mode(&tmp.root_dir().join(f)), 0o600, "{f}");
    }
    // Una carpeta que ya existía abierta se corrige.
    std::fs::set_permissions(tmp.root_dir(), std::fs::Permissions::from_mode(0o755)).unwrap();
    store.regenerate(PC, OffsetDateTime::now_utc()).unwrap();
    assert_eq!(mode(&tmp.root_dir()), 0o700);
}

#[test]
fn missing_key_creates_a_new_root_and_says_so() {
    let tmp = TempDir::new();
    let store = RootStore::new(tmp.root_dir());
    let now = OffsetDateTime::now_utc();
    let old = store.load_or_create(PC, now).unwrap().root;

    std::fs::remove_file(tmp.root_dir().join("root.key.pem")).unwrap();
    let loaded = store.load_or_create(PC, now).unwrap();
    assert_eq!(loaded.origin, RootOrigin::Replaced);
    assert!(loaded.origin.tablets_must_reinstall());
    assert_ne!(loaded.root.fingerprint(), old.fingerprint());
    // La raíz vieja ya no sirve para las hojas nuevas.
    let leaf = loaded.root.issue_leaf(&[ip("192.168.1.20")], now).unwrap();
    assert!(verify(old.cert_der(), &leaf.cert_der, ip("192.168.1.20"), now).is_err());
    // Y lo nuevo quedó guardado y es coherente.
    let again = store.load_or_create(PC, now).unwrap();
    assert_eq!(again.origin, RootOrigin::Existing);
    assert_eq!(again.root.fingerprint(), loaded.root.fingerprint());
}

#[test]
fn key_that_does_not_match_the_certificate_creates_a_new_root() {
    let tmp = TempDir::new();
    let store = RootStore::new(tmp.root_dir());
    let now = OffsetDateTime::now_utc();
    let old = store.load_or_create(PC, now).unwrap().root;
    let other = RootCa::generate(PC, now).unwrap();
    // Clave de otra raíz con el certificado de la primera.
    std::fs::write(tmp.root_dir().join("root.key.pem"), other.key_pem()).unwrap();

    let loaded = store.load_or_create(PC, now).unwrap();
    assert_eq!(loaded.origin, RootOrigin::Replaced);
    assert_ne!(loaded.root.fingerprint(), old.fingerprint());
    assert_ne!(loaded.root.fingerprint(), other.fingerprint());
}

#[test]
fn garbage_key_creates_a_new_root() {
    let tmp = TempDir::new();
    let store = RootStore::new(tmp.root_dir());
    let now = OffsetDateTime::now_utc();
    store.load_or_create(PC, now).unwrap();
    std::fs::write(
        tmp.root_dir().join("root.key.pem"),
        b"\xff\xfe no es una clave",
    )
    .unwrap();
    assert_eq!(
        store.load_or_create(PC, now).unwrap().origin,
        RootOrigin::Replaced
    );
}

#[test]
fn missing_one_certificate_format_is_restored_with_the_same_fingerprint() {
    for gone in ["root.crt.der", "root.crt.pem"] {
        let tmp = TempDir::new();
        let store = RootStore::new(tmp.root_dir());
        let now = OffsetDateTime::now_utc();
        let old = store.load_or_create(PC, now).unwrap().root;

        std::fs::remove_file(tmp.root_dir().join(gone)).unwrap();
        let loaded = store.load_or_create(PC, now).unwrap();
        assert_eq!(loaded.origin, RootOrigin::Existing, "{gone}");
        assert_eq!(loaded.root.fingerprint(), old.fingerprint(), "{gone}");
        assert_eq!(
            files(&tmp.root_dir()),
            ["root.crt.der", "root.crt.pem", "root.key.pem"]
        );
        let der = std::fs::read(tmp.root_dir().join("root.crt.der")).unwrap();
        assert_eq!(der, old.cert_der());
    }
}

#[test]
fn missing_certificate_is_rebuilt_from_the_key_and_tablets_keep_trusting() {
    let tmp = TempDir::new();
    let store = RootStore::new(tmp.root_dir());
    let now = OffsetDateTime::now_utc();
    let old = store.load_or_create(PC, now).unwrap().root;

    std::fs::remove_file(tmp.root_dir().join("root.crt.der")).unwrap();
    std::fs::remove_file(tmp.root_dir().join("root.crt.pem")).unwrap();
    let loaded = store.load_or_create(PC, now).unwrap();
    assert_eq!(loaded.origin, RootOrigin::CertRebuilt);
    assert!(!loaded.origin.tablets_must_reinstall());
    // Misma clave: la raíz es la misma para quien ya la instaló.
    assert_eq!(loaded.root.key_pem(), old.key_pem());
    // La tablet sigue teniendo el certificado ORIGINAL como ancla y acepta las hojas de la nueva.
    let leaf = loaded.root.issue_leaf(&[ip("192.168.1.20")], now).unwrap();
    verify(old.cert_der(), &leaf.cert_der, ip("192.168.1.20"), now).unwrap();
    // Y el certificado reconstruido también sirve como ancla.
    verify(
        loaded.root.cert_der(),
        &leaf.cert_der,
        ip("192.168.1.20"),
        now,
    )
    .unwrap();
    // Quedó guardado: la siguiente carga ya no reconstruye y conserva la huella nueva.
    let again = store.load_or_create(PC, now).unwrap();
    assert_eq!(again.origin, RootOrigin::Existing);
    assert_eq!(again.root.fingerprint(), loaded.root.fingerprint());
}

#[test]
fn regenerate_replaces_everything() {
    let tmp = TempDir::new();
    let store = RootStore::new(tmp.root_dir());
    let now = OffsetDateTime::now_utc();
    let old = store.load_or_create(PC, now).unwrap().root;

    let new = store.regenerate(PC, now).unwrap();
    assert_ne!(new.fingerprint(), old.fingerprint());
    assert_ne!(new.key_pem(), old.key_pem());
    let again = store.load_or_create(PC, now).unwrap();
    assert_eq!(again.origin, RootOrigin::Existing);
    assert_eq!(again.root.fingerprint(), new.fingerprint());
}

#[test]
fn root_name_has_pc_name_and_eight_hex_and_is_stable() {
    let now = OffsetDateTime::now_utc();
    let root = RootCa::generate("Taller (1)\n", now).unwrap();
    let der = root.cert_der();
    // Se limpian paréntesis y saltos de línea del nombre de la PC.
    assert!(contains(der, b"Tlaku (Taller 1) "));
    // El mismo nombre sale de la misma clave: reconstruir da el mismo emisor.
    let rebuilt = RootCa::from_key(
        "Taller (1)\n",
        rcgen::KeyPair::from_pem(&root.key_pem()).unwrap(),
        now,
    )
    .unwrap();
    let cn = |d: &[u8]| {
        let i = d
            .windows(17)
            .position(|w| w == b"Tlaku (Taller 1) ")
            .unwrap();
        d[i..i + 17 + 8].to_vec()
    };
    assert_eq!(cn(der), cn(rebuilt.cert_der()));
}
