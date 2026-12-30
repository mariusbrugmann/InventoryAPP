//! The self-signed certificate, kept between runs so a phone only has to accept it once.

use std::fs;
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;

use inv_core::{ApiError, ApiResult};
use rcgen::{CertificateParams, DnType, ExtendedKeyUsagePurpose, KeyPair, SanType};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::ServerConfig;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

const CERT_FILE: &str = "phone-cert.pem";
const KEY_FILE: &str = "phone-key.pem";
const META_FILE: &str = "phone-cert.json";
/// iOS rejects server certificates valid for more than 825 days.
const VALID_DAYS: i64 = 397;
const RENEW_WITHIN_DAYS: i64 = 30;

pub struct Identity {
    pub cert_pem: String,
    pub tls: Arc<ServerConfig>,
}

/// What the stored certificate covers, so it need not be parsed to find out.
#[derive(Serialize, Deserialize)]
struct Meta {
    ips: Vec<IpAddr>,
    not_after: i64,
}

pub fn load_or_create(dir: &Path, ip: IpAddr) -> ApiResult<Identity> {
    load_or_create_at(dir, ip, OffsetDateTime::now_utc())
}

fn load_or_create_at(dir: &Path, ip: IpAddr, now: OffsetDateTime) -> ApiResult<Identity> {
    if let Some(identity) = load(dir, ip, now) {
        return Ok(identity);
    }
    create(dir, ip, now).ok_or_else(|| {
        ApiError::internal(
            "Phone scanning could not create its security certificate. Check that the disk is not full.",
        )
    })
}

fn load(dir: &Path, ip: IpAddr, now: OffsetDateTime) -> Option<Identity> {
    let meta: Meta = serde_json::from_slice(&fs::read(dir.join(META_FILE)).ok()?).ok()?;
    if !meta.ips.contains(&ip)
        || meta.not_after - now.unix_timestamp() < Duration::days(RENEW_WITHIN_DAYS).whole_seconds()
    {
        return None;
    }
    let cert_pem = fs::read_to_string(dir.join(CERT_FILE)).ok()?;
    let key_pem = fs::read_to_string(dir.join(KEY_FILE)).ok()?;
    identity(cert_pem, &key_pem)
}

fn create(dir: &Path, ip: IpAddr, now: OffsetDateTime) -> Option<Identity> {
    let ips = vec![ip, IpAddr::V4(Ipv4Addr::LOCALHOST)];
    let mut params = CertificateParams::new(vec!["localhost".to_owned()]).ok()?;
    params.subject_alt_names.extend(ips.iter().copied().map(SanType::IpAddress));
    params.distinguished_name.push(DnType::CommonName, "Inventory phone scanner");
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.not_before = now - Duration::days(1);
    params.not_after = now + Duration::days(VALID_DAYS - 1);
    let meta = Meta { ips, not_after: params.not_after.unix_timestamp() };

    let key = KeyPair::generate().ok()?;
    let cert_pem = params.self_signed(&key).ok()?.pem();
    let key_pem = key.serialize_pem();
    fs::create_dir_all(dir).ok()?;
    write_private(&dir.join(KEY_FILE), key_pem.as_bytes()).ok()?;
    fs::write(dir.join(CERT_FILE), &cert_pem).ok()?;
    fs::write(dir.join(META_FILE), serde_json::to_vec(&meta).ok()?).ok()?;
    identity(cert_pem, &key_pem)
}

fn write_private(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(contents)
}

/// `None` when the certificate and key are damaged or do not belong together.
fn identity(cert_pem: String, key_pem: &str) -> Option<Identity> {
    let cert = CertificateDer::from_pem_slice(cert_pem.as_bytes()).ok()?;
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).ok()?;
    // Deprecated for lacking post-quantum key exchange, which only aws-lc offers; ring is what
    // cross-compiles, and this server is only reachable on the shop's own network.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .ok()?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .ok()?;
    Some(Identity { cert_pem, tls: Arc::new(tls) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
    const MOVED: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 21));

    fn pem(dir: &Path, ip: IpAddr, days_later: i64) -> String {
        let now = OffsetDateTime::now_utc() + Duration::days(days_later);
        load_or_create_at(dir, ip, now).unwrap().cert_pem
    }

    #[test]
    fn kept_while_it_covers_the_address_and_has_time_left() {
        let dir = tempfile::tempdir().unwrap();
        let first = pem(dir.path(), HOME, 0);
        assert_eq!(pem(dir.path(), HOME, 300), first);
    }

    #[test]
    fn replaced_when_the_address_changes() {
        let dir = tempfile::tempdir().unwrap();
        let first = pem(dir.path(), HOME, 0);
        assert_ne!(pem(dir.path(), MOVED, 0), first);
    }

    #[test]
    fn replaced_when_close_to_expiry() {
        let dir = tempfile::tempdir().unwrap();
        let first = pem(dir.path(), HOME, 0);
        assert_ne!(pem(dir.path(), HOME, VALID_DAYS - 10), first);
    }

    #[test]
    fn replaced_when_the_files_are_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let first = pem(dir.path(), HOME, 0);
        fs::write(dir.path().join(KEY_FILE), "not a key").unwrap();
        assert_ne!(pem(dir.path(), HOME, 0), first);
    }
}
