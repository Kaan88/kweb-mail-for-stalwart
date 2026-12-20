//! M9 stage 5: whether an S/MIME signer's certificate leads to an authority the phone trusts.
//!
//! A path is built from the signer's certificate upwards through the certificates that came with
//! the message and those in the keyring, to one of the trust anchors the host handed in (on Android
//! the system and user CAs). Every certificate on the path must be within its dates now, every
//! issuer must be a CA allowed to sign certificates, the signatures must check out, and the signer's
//! certificate must be meant for mail (key usage for signing, `emailProtection` when it names its
//! uses) and name the From address in its subject alternative names. Anything short of all of that
//! is "not valid", and the caller falls back to what it said before stage 5.
//!
//! Not done here: revocation (only on the user's tap, `revocation.rs`), name constraints and policy
//! checks (a certificate that marks one of those as critical is refused, as is any other critical
//! extension this code does not understand).

use std::sync::RwLock;

use der::{asn1::ObjectIdentifier, Decode, Encode};
use sha2::{Digest, Sha256, Sha384, Sha512};
use x509_cert::{
    ext::pkix::{name::GeneralName, BasicConstraints, ExtendedKeyUsage, KeyUsage, KeyUsages, SubjectAltName},
    spki::SubjectPublicKeyInfoOwned,
    Certificate,
};

const OID_BASIC_CONSTRAINTS: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.19");
const OID_KEY_USAGE: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.15");
const OID_EXT_KEY_USAGE: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.37");
const OID_SAN: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.17");
const OID_NAME_CONSTRAINTS: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.30");
/// The most CA certificates from the message and the keyring a path is built from.
const MAX_POOL: usize = 16;
/// The most signature checks one validation may make.
const MAX_CHECKS: usize = 50;
/// Extensions that may be critical and are fine to ignore for this check.
const HARMLESS_CRITICAL: &[&str] = &[
    "2.5.29.19", // basic constraints
    "2.5.29.15", // key usage
    "2.5.29.37", // extended key usage
    "2.5.29.17", // subject alternative name
    "2.5.29.14", // subject key identifier
    "2.5.29.35", // authority key identifier
    "2.5.29.32", // certificate policies (any policy is accepted; no policy is required)
];
const OID_EMAIL_PROTECTION: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.4");
const OID_ANY_EKU: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.37.0");

const OID_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
const OID_SHA256_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
const OID_SHA384_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.12");
const OID_SHA512_RSA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.13");
const OID_EC_KEY: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.2.1");
const OID_P256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7");
const OID_P384: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.132.0.34");
const OID_ECDSA_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.2");
const OID_ECDSA_SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.3");
const OID_ECDSA_SHA512: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.4");

/// The longest path tried (signer, intermediates, anchor).
const MAX_DEPTH: usize = 6;

/// The trust anchors handed in by the host for the whole process (DER certificates).
static ANCHORS: RwLock<Vec<Vec<u8>>> = RwLock::new(Vec::new());

/// Replaces the process's trust anchors. Certificates that cannot be read are skipped.
pub fn set_anchors(anchors: Vec<Vec<u8>>) -> usize {
    let good: Vec<Vec<u8>> = anchors.into_iter().filter(|d| Certificate::from_der(d).is_ok()).collect();
    let n = good.len();
    *ANCHORS.write().unwrap_or_else(|e| e.into_inner()) = good;
    n
}

pub fn anchors() -> Vec<Vec<u8>> {
    ANCHORS.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What a valid path says.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidPath {
    /// The common name (or the whole name) of the authority that issued the signer's certificate.
    pub issued_by: String,
    /// The anchor's name.
    pub anchor: String,
    /// The signer's issuer (DER), for a revocation check.
    pub issuer_der: Vec<u8>,
}

/// Why a path is not valid; for tests and the notes. Never shown with any content of the mail.
#[derive(Debug, Clone, PartialEq)]
pub enum Invalid {
    NoAnchors,
    /// No path to an anchor was found.
    NoPath,
    /// The signer's certificate is not meant for mail signing.
    NotForMail,
    /// The From address is not among the certificate's alternative names.
    AddressNotInCertificate,
    /// A certificate on the path is outside its dates.
    OutOfDate,
}

fn name_text(name: &x509_cert::name::Name) -> String {
    const CN: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.4.3");
    for rdn in name.0.iter() {
        for atv in rdn.0.iter() {
            if atv.oid == CN {
                if let Ok(s) = std::str::from_utf8(atv.value.value()) {
                    return s.to_string();
                }
            }
        }
    }
    name.to_string()
}

fn ext(cert: &Certificate, oid: ObjectIdentifier) -> Option<&[u8]> {
    cert.tbs_certificate.extensions.iter().flatten().find(|e| e.extn_id == oid).map(|e| e.extn_value.as_bytes())
}

fn unknown_critical(cert: &Certificate) -> bool {
    cert.tbs_certificate
        .extensions
        .iter()
        .flatten()
        .any(|e| e.critical && !HARMLESS_CRITICAL.contains(&e.extn_id.to_string().as_str()))
}

fn within_dates(cert: &Certificate, at: i64) -> bool {
    let v = &cert.tbs_certificate.validity;
    let s = |t: &x509_cert::time::Time| t.to_unix_duration().as_secs() as i64;
    s(&v.not_before) <= at && at <= s(&v.not_after)
}

/// Whether `cert` may issue certificates, with room for `below` CA certificates under it.
fn is_ca(cert: &Certificate, below: usize) -> bool {
    let Some(bc) = ext(cert, OID_BASIC_CONSTRAINTS).and_then(|b| BasicConstraints::from_der(b).ok()) else {
        return false;
    };
    if !bc.ca || bc.path_len_constraint.is_some_and(|n| (n as usize) < below) {
        return false;
    }
    match ext(cert, OID_KEY_USAGE).map(KeyUsage::from_der) {
        Some(Ok(ku)) => ku.0.contains(KeyUsages::KeyCertSign),
        // A key usage that cannot be read is refused, not ignored.
        Some(Err(_)) => false,
        None => true,
    }
}

/// A CA on the path (the anchor too) that limits its extended uses must allow mail; one with name constraints is
/// refused until rfc822 constraints are checked.
fn ca_allows_mail(cert: &Certificate) -> bool {
    if ext(cert, OID_NAME_CONSTRAINTS).is_some() {
        return false;
    }
    match ext(cert, OID_EXT_KEY_USAGE) {
        None => true,
        Some(bytes) => ExtendedKeyUsage::from_der(bytes)
            .is_ok_and(|eku| eku.0.iter().any(|o| *o == OID_EMAIL_PROTECTION || *o == OID_ANY_EKU)),
    }
}

/// The signer's certificate is for mail: it may sign, and its extended uses (if it names any) include mail.
fn for_mail_signing(cert: &Certificate) -> bool {
    match ext(cert, OID_KEY_USAGE).map(KeyUsage::from_der) {
        Some(Ok(ku)) if !(ku.digital_signature() || ku.non_repudiation()) => return false,
        Some(Err(_)) => return false,
        _ => {}
    }
    if ext(cert, OID_NAME_CONSTRAINTS).is_some() {
        return false;
    }
    match ext(cert, OID_EXT_KEY_USAGE) {
        None => true,
        Some(bytes) => match ExtendedKeyUsage::from_der(bytes) {
            Ok(eku) => eku.0.iter().any(|o| *o == OID_EMAIL_PROTECTION || *o == OID_ANY_EKU),
            Err(_) => false,
        },
    }
}

/// The rfc822Name entries of the subject alternative names, lower case.
pub fn san_emails(cert: &Certificate) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(SubjectAltName(names)) = ext(cert, OID_SAN).and_then(|b| SubjectAltName::from_der(b).ok()) {
        for name in names {
            if let GeneralName::Rfc822Name(mail) = name {
                out.push(mail.as_str().to_ascii_lowercase());
            }
        }
    }
    out
}

/// Checks a signature made by the key in `spki` over `data`. `Err` when the algorithm is not one this code knows.
#[allow(clippy::result_unit_err)]
pub fn verify_signature(
    spki: &SubjectPublicKeyInfoOwned,
    alg: &ObjectIdentifier,
    data: &[u8],
    signature: &[u8],
) -> Result<bool, ()> {
    use p256::ecdsa::signature::hazmat::PrehashVerifier;
    let hash: Vec<u8> = match *alg {
        OID_SHA256_RSA | OID_ECDSA_SHA256 => Sha256::digest(data).to_vec(),
        OID_SHA384_RSA | OID_ECDSA_SHA384 => Sha384::digest(data).to_vec(),
        OID_SHA512_RSA | OID_ECDSA_SHA512 => Sha512::digest(data).to_vec(),
        _ => return Err(()),
    };
    let is_rsa_alg = matches!(*alg, OID_SHA256_RSA | OID_SHA384_RSA | OID_SHA512_RSA);
    if spki.algorithm.oid == OID_RSA && is_rsa_alg {
        use rsa::{
            pkcs8::DecodePublicKey,
            sha2::{Sha256 as RsaSha256, Sha384 as RsaSha384, Sha512 as RsaSha512},
            Pkcs1v15Sign, PublicKey,
        };
        let der = spki.to_der().map_err(|_| ())?;
        let key = PublicKey::from_public_key_der(&der).map_err(|_| ())?;
        let scheme = match *alg {
            OID_SHA256_RSA => Pkcs1v15Sign::new::<RsaSha256>(),
            OID_SHA384_RSA => Pkcs1v15Sign::new::<RsaSha384>(),
            _ => Pkcs1v15Sign::new::<RsaSha512>(),
        };
        return Ok(key.verify(scheme, &hash, signature).is_ok());
    }
    if spki.algorithm.oid == OID_EC_KEY && !is_rsa_alg {
        let curve = spki.algorithm.parameters.as_ref().and_then(|p| p.decode_as::<ObjectIdentifier>().ok());
        let point = spki.subject_public_key.raw_bytes();
        return match curve {
            Some(OID_P256) => {
                let key = p256::ecdsa::VerifyingKey::from_sec1_bytes(point).map_err(|_| ())?;
                let Ok(sig) = p256::ecdsa::Signature::from_der(signature) else { return Ok(false) };
                Ok(key.verify_prehash(&hash, &sig).is_ok())
            }
            Some(OID_P384) => {
                let key = p384::ecdsa::VerifyingKey::from_sec1_bytes(point).map_err(|_| ())?;
                let Ok(sig) = p384::ecdsa::Signature::from_der(signature) else { return Ok(false) };
                Ok(key.verify_prehash(&hash, &sig).is_ok())
            }
            _ => Err(()),
        };
    }
    Err(())
}

/// Whether `issuer` signed `cert`.
pub fn signed_by(cert: &Certificate, issuer: &Certificate) -> bool {
    if cert.tbs_certificate.issuer != issuer.tbs_certificate.subject {
        return false;
    }
    // The algorithm named inside the signed part must be the one the signature says it is.
    if cert.tbs_certificate.signature != cert.signature_algorithm {
        return false;
    }
    let Ok(tbs) = cert.tbs_certificate.to_der() else { return false };
    let Some(sig) = cert.signature.as_bytes() else { return false };
    verify_signature(&issuer.tbs_certificate.subject_public_key_info, &cert.signature_algorithm.oid, &tbs, sig)
        == Ok(true)
}

/// Validates the signer's certificate `leaf` at `at` for the From address `from` (lower case).
/// `pool` holds other certificates that may be intermediates (from the message and the keyring).
pub fn validate(leaf: &[u8], pool: &[Vec<u8>], anchors: &[Vec<u8>], from: &str, at: i64) -> Result<ValidPath, Invalid> {
    if anchors.is_empty() {
        return Err(Invalid::NoAnchors);
    }
    let leaf = Certificate::from_der(leaf).map_err(|_| Invalid::NoPath)?;
    if !for_mail_signing(&leaf) || unknown_critical(&leaf) {
        return Err(Invalid::NotForMail);
    }
    if from.is_empty() || !san_emails(&leaf).iter().any(|e| e == from) {
        return Err(Invalid::AddressNotInCertificate);
    }
    if !within_dates(&leaf, at) {
        return Err(Invalid::OutOfDate);
    }
    let leaf_der = leaf.to_der().map_err(|_| Invalid::NoPath)?;
    // Only CA certificates are candidates, each once, at most 16.
    let mut candidates: Vec<Certificate> = Vec::new();
    let mut seen_der: Vec<Vec<u8>> = Vec::new();
    for der in pool {
        if candidates.len() >= MAX_POOL || seen_der.contains(der) || *der == leaf_der {
            continue;
        }
        let Ok(cert) = Certificate::from_der(der) else { continue };
        if !is_ca(&cert, 0) {
            continue;
        }
        seen_der.push(der.clone());
        candidates.push(cert);
    }
    let anchors: Vec<Certificate> = anchors.iter().filter_map(|d| Certificate::from_der(d).ok()).collect();
    let mut walker = Walker {
        pool: &candidates,
        anchors: &anchors,
        leaf_der: &leaf_der,
        at,
        checks: 0,
        failed: Vec::new(),
        out_of_date: false,
    };
    let found = walker.walk(&leaf, 0, &mut Vec::new());
    match found {
        Some((issuer, anchor)) => Ok(ValidPath {
            issued_by: name_text(&leaf.tbs_certificate.issuer),
            anchor: name_text(&anchor.tbs_certificate.subject),
            issuer_der: issuer.to_der().unwrap_or_default(),
        }),
        None if walker.out_of_date => Err(Invalid::OutOfDate),
        None => Err(Invalid::NoPath),
    }
}

/// A depth-first search for a path, with a budget of signature checks and a memory of pairs that failed.
struct Walker<'a> {
    pool: &'a [Certificate],
    anchors: &'a [Certificate],
    leaf_der: &'a [u8],
    at: i64,
    checks: usize,
    /// `(child, issuer)` DER pairs whose signature did not check out.
    failed: Vec<(Vec<u8>, Vec<u8>)>,
    out_of_date: bool,
}

impl Walker<'_> {
    fn signed(&mut self, cert: &Certificate, issuer: &Certificate) -> bool {
        if cert.tbs_certificate.issuer != issuer.tbs_certificate.subject {
            return false;
        }
        let (Ok(c), Ok(i)) = (cert.to_der(), issuer.to_der()) else { return false };
        if self.failed.iter().any(|(a, b)| *a == c && *b == i) || self.checks >= MAX_CHECKS {
            return false;
        }
        self.checks += 1;
        let ok = signed_by(cert, issuer);
        if !ok {
            self.failed.push((c, i));
        }
        ok
    }

    /// The direct issuer of `cert` on a valid path and the anchor it ends in.
    fn walk(
        &mut self,
        cert: &Certificate,
        depth: usize,
        seen: &mut Vec<Vec<u8>>,
    ) -> Option<(Certificate, Certificate)> {
        if depth + 1 >= MAX_DEPTH {
            return None;
        }
        let anchors = self.anchors;
        for anchor in anchors {
            // The signer itself is never its own anchor.
            if anchor.to_der().is_ok_and(|d| d == self.leaf_der) || !self.signed(cert, anchor) {
                continue;
            }
            if !within_dates(anchor, self.at) {
                self.out_of_date = true;
                continue;
            }
            if anchor.tbs_certificate.basic_constraints_ok_for(depth) && ca_allows_mail(anchor) {
                return Some((anchor.clone(), anchor.clone()));
            }
        }
        let pool = self.pool;
        for candidate in pool {
            let Ok(der) = candidate.to_der() else { continue };
            if seen.contains(&der) || !self.signed(cert, candidate) {
                continue;
            }
            if !within_dates(candidate, self.at) {
                self.out_of_date = true;
                continue;
            }
            if !is_ca(candidate, depth) || unknown_critical(candidate) || !ca_allows_mail(candidate) {
                continue;
            }
            seen.push(der);
            if let Some((_, anchor)) = self.walk(candidate, depth + 1, seen) {
                return Some((candidate.clone(), anchor));
            }
        }
        None
    }
}

trait AnchorRules {
    fn basic_constraints_ok_for(&self, below: usize) -> bool;
}

impl AnchorRules for x509_cert::TbsCertificate {
    /// An anchor with basic constraints must be a CA with room for the path below it; one without
    /// (old roots) is accepted as the platform trusts it.
    fn basic_constraints_ok_for(&self, below: usize) -> bool {
        let bc = self
            .extensions
            .iter()
            .flatten()
            .find(|e| e.extn_id == OID_BASIC_CONSTRAINTS)
            .and_then(|e| BasicConstraints::from_der(e.extn_value.as_bytes()).ok());
        match bc {
            None => true,
            Some(bc) => bc.ca && !bc.path_len_constraint.is_some_and(|n| (n as usize) < below),
        }
    }
}
