//! M9 stage 5: whether an S/MIME signer's certificate was revoked, asked only on the user's tap.
//!
//! Asking tells the authority (and anyone watching plain HTTP, which OCSP and CRLs use) which
//! certificate is being looked at, so it is never done by itself. On a tap the app sends an OCSP
//! request for that one certificate to the responder the certificate names; when it names none, it
//! fetches the CRL the certificate names. The request carries the certificate id (hashes of the
//! issuer's name and key, the serial number) and nothing else: no nonce, no signature, no name, a
//! generic agent. The answer must be signed by the issuer or by a responder the issuer certified for
//! OCSP, be about this certificate, and be current.
//!
//! Pure here: building the request, reading and checking the answer. The network is the caller's.

use der::{
    asn1::{BitString, GeneralizedTime, ObjectIdentifier, OctetString},
    Decode, Encode, Sequence, Tagged,
};
use sha1::{Digest, Sha1};
use x509_cert::{
    crl::CertificateList,
    ext::pkix::{
        name::{DistributionPointName, GeneralName},
        AuthorityInfoAccessSyntax, CrlDistributionPoints, ExtendedKeyUsage,
    },
    serial_number::SerialNumber,
    spki::AlgorithmIdentifierOwned,
    Certificate,
};

use super::chain;

const OID_AIA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.1.1");
const OID_OCSP: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.48.1");
const OID_CRL_DP: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.31");
const OID_EKU: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.29.37");
const OID_OCSP_SIGNING: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.9");
const OID_BASIC_RESPONSE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.48.1.1");
const OID_SHA1: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.14.3.2.26");

/// Answers older than this without a next update are not taken as current.
const MAX_AGE_WITHOUT_NEXT: i64 = 7 * 24 * 3600;
/// Clock difference allowed between the phone and the responder.
const SKEW: i64 = 5 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RevocationStatus {
    /// The authority says the certificate is not revoked.
    Good,
    Revoked,
    /// The authority does not know the certificate.
    Unknown,
    /// No answer that could be trusted (the text says why).
    NotChecked,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Revocation {
    pub status: RevocationStatus,
    /// "OCSP" or "CRL".
    pub method: String,
    /// The host that was asked.
    pub host: String,
    pub revoked_at: Option<i64>,
    /// Until when the answer holds (the authority's next update).
    pub valid_until: Option<i64>,
    pub detail: Option<String>,
}

/// Where to ask.
#[derive(Debug, Clone, PartialEq)]
pub enum Where {
    Ocsp(String),
    Crl(String),
    Nowhere,
}

fn uri_of(name: &GeneralName) -> Option<String> {
    match name {
        GeneralName::UniformResourceIdentifier(u) => {
            let s = u.as_str();
            (s.starts_with("http://") || s.starts_with("https://")).then(|| s.to_string())
        }
        _ => None,
    }
}

/// The OCSP responder the certificate names, else its first HTTP CRL.
pub fn where_to_ask(cert: &Certificate) -> Where {
    let exts = cert.tbs_certificate.extensions.iter().flatten();
    for e in exts.clone().filter(|e| e.extn_id == OID_AIA) {
        if let Ok(aia) = AuthorityInfoAccessSyntax::from_der(e.extn_value.as_bytes()) {
            if let Some(url) =
                aia.0.iter().filter(|a| a.access_method == OID_OCSP).find_map(|a| uri_of(&a.access_location))
            {
                return Where::Ocsp(url);
            }
        }
    }
    for e in exts.filter(|e| e.extn_id == OID_CRL_DP) {
        if let Ok(dps) = CrlDistributionPoints::from_der(e.extn_value.as_bytes()) {
            for dp in dps.0 {
                // A point limited to some reasons or served by another issuer is not the whole answer: skipped.
                if dp.reasons.is_some() || dp.crl_issuer.is_some() {
                    continue;
                }
                if let Some(DistributionPointName::FullName(names)) = &dp.distribution_point {
                    if let Some(url) = names.iter().find_map(uri_of) {
                        return Where::Crl(url);
                    }
                }
            }
        }
    }
    Where::Nowhere
}

pub fn host_of(url: &str) -> String {
    url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq, Sequence)]
struct CertId {
    hash_algorithm: AlgorithmIdentifierOwned,
    issuer_name_hash: OctetString,
    issuer_key_hash: OctetString,
    serial_number: SerialNumber,
}

#[derive(Clone, Debug, Sequence)]
struct Request {
    req_cert: CertId,
}

#[derive(Clone, Debug, Sequence)]
struct TbsRequest {
    request_list: Vec<Request>,
}

#[derive(Clone, Debug, Sequence)]
struct OcspRequest {
    tbs_request: TbsRequest,
}

fn cert_id(cert: &Certificate, issuer: &Certificate) -> Result<CertId, String> {
    let name = issuer.tbs_certificate.subject.to_der().map_err(|_| "unreadable issuer")?;
    let key = issuer.tbs_certificate.subject_public_key_info.subject_public_key.raw_bytes();
    Ok(CertId {
        hash_algorithm: AlgorithmIdentifierOwned { oid: OID_SHA1, parameters: Some(der::asn1::Null.into()) },
        issuer_name_hash: OctetString::new(Sha1::digest(&name).to_vec()).map_err(|_| "hash")?,
        issuer_key_hash: OctetString::new(Sha1::digest(key).to_vec()).map_err(|_| "hash")?,
        serial_number: cert.tbs_certificate.serial_number.clone(),
    })
}

/// The DER OCSP request for `cert` (SHA-1 certificate id, as every responder takes; it is an identifier, not a signature).
pub fn ocsp_request(cert: &Certificate, issuer: &Certificate) -> Result<Vec<u8>, String> {
    let req =
        OcspRequest { tbs_request: TbsRequest { request_list: vec![Request { req_cert: cert_id(cert, issuer)? }] } };
    req.to_der().map_err(|_| "the request could not be made".to_string())
}

#[derive(Clone, Debug, Sequence)]
struct ResponseBytes {
    response_type: ObjectIdentifier,
    response: OctetString,
}

#[derive(Clone, Debug, Sequence)]
struct OcspResponse {
    response_status: der::asn1::Any,
    #[asn1(context_specific = "0", optional = "true")]
    response_bytes: Option<ResponseBytes>,
}

#[derive(Clone, Debug, Sequence)]
struct BasicOcspResponse {
    tbs_response_data: der::asn1::Any,
    signature_algorithm: AlgorithmIdentifierOwned,
    signature: BitString,
    #[asn1(context_specific = "0", optional = "true")]
    certs: Option<Vec<Certificate>>,
}

#[derive(Clone, Debug, Sequence)]
struct SingleResponse {
    cert_id: CertId,
    cert_status: der::asn1::Any,
    this_update: GeneralizedTime,
    #[asn1(context_specific = "0", optional = "true")]
    next_update: Option<GeneralizedTime>,
    #[asn1(context_specific = "1", optional = "true")]
    extensions: Option<der::asn1::Any>,
}

fn secs(t: &GeneralizedTime) -> i64 {
    t.to_unix_duration().as_secs() as i64
}

fn not_checked(method: &str, host: &str, why: &str) -> Revocation {
    Revocation {
        status: RevocationStatus::NotChecked,
        method: method.into(),
        host: host.into(),
        revoked_at: None,
        valid_until: None,
        detail: Some(why.into()),
    }
}

/// Whether the responder's certificate may answer for `issuer`: the issuer itself, or a certificate the
/// issuer signed for OCSP signing that is within its dates.
fn responder_ok(responder: &Certificate, issuer: &Certificate, now: i64) -> bool {
    if responder == issuer {
        return true;
    }
    if !chain::signed_by(responder, issuer) {
        return false;
    }
    let v = &responder.tbs_certificate.validity;
    let s = |t: &x509_cert::time::Time| t.to_unix_duration().as_secs() as i64;
    if now < s(&v.not_before) || now > s(&v.not_after) {
        return false;
    }
    responder
        .tbs_certificate
        .extensions
        .iter()
        .flatten()
        .filter(|e| e.extn_id == OID_EKU)
        .any(|e| ExtendedKeyUsage::from_der(e.extn_value.as_bytes()).is_ok_and(|eku| eku.0.contains(&OID_OCSP_SIGNING)))
}

/// The issuer's name and key hashed with the algorithm `alg` (SHA-1 or SHA-2), as a certificate id carries them.
fn cert_id_with(issuer: &Certificate, alg: &ObjectIdentifier) -> Option<(Vec<u8>, Vec<u8>)> {
    use sha2::{Sha256, Sha384, Sha512};
    const SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
    const SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.2");
    const SHA512: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.3");
    let name = issuer.tbs_certificate.subject.to_der().ok()?;
    let key = issuer.tbs_certificate.subject_public_key_info.subject_public_key.raw_bytes();
    let h = |f: fn(&[u8]) -> Vec<u8>| (f(&name), f(key));
    Some(match *alg {
        OID_SHA1 => h(|d| Sha1::digest(d).to_vec()),
        SHA256 => h(|d| Sha256::digest(d).to_vec()),
        SHA384 => h(|d| Sha384::digest(d).to_vec()),
        SHA512 => h(|d| Sha512::digest(d).to_vec()),
        _ => return None,
    })
}

/// Reads and checks an OCSP answer for `cert`.
pub fn read_ocsp(answer: &[u8], cert: &Certificate, issuer: &Certificate, host: &str, now: i64) -> Revocation {
    let no = |why: &str| not_checked("OCSP", host, why);
    let Ok(resp) = OcspResponse::from_der(answer) else { return no("the answer could not be read") };
    if resp.response_status.value() != [0] {
        return no("the responder did not give an answer");
    }
    let Some(bytes) = resp.response_bytes.filter(|b| b.response_type == OID_BASIC_RESPONSE) else {
        return no("the answer is of a kind this app does not read");
    };
    let Ok(basic) = BasicOcspResponse::from_der(bytes.response.as_bytes()) else {
        return no("the answer could not be read");
    };
    let Ok(tbs) = basic.tbs_response_data.to_der() else { return no("the answer could not be read") };
    let Some(sig) = basic.signature.as_bytes() else { return no("the answer could not be read") };
    // Who signed: the issuer, or one of the certificates sent along that the issuer made a responder.
    let mut signers: Vec<&Certificate> = vec![issuer];
    signers.extend(basic.certs.iter().flatten().filter(|c| responder_ok(c, issuer, now)));
    let signed = signers.iter().any(|c| {
        chain::verify_signature(&c.tbs_certificate.subject_public_key_info, &basic.signature_algorithm.oid, &tbs, sig)
            == Ok(true)
    });
    if !signed {
        return no("the answer is not signed by the authority");
    }
    let Ok(want) = cert_id(cert, issuer) else { return no("the certificate could not be read") };
    // ResponseData: [0] version?, responderID, producedAt, responses, [1] extensions?
    let Ok(fields) = Vec::<der::asn1::Any>::from_der(&tbs) else { return no("the answer could not be read") };
    let Some(list) = fields.iter().find(|f| f.tag() == der::Tag::Sequence) else {
        return no("the answer could not be read");
    };
    let Ok(list_der) = list.to_der() else { return no("the answer could not be read") };
    let Ok(responses) = Vec::<SingleResponse>::from_der(&list_der) else { return no("the answer could not be read") };
    // The id in the answer is compared with the same hash it names; an unknown hash matches nothing.
    let Some(single) = responses.into_iter().find(|r| {
        r.cert_id.serial_number == want.serial_number
            && cert_id_with(issuer, &r.cert_id.hash_algorithm.oid).is_some_and(|(n, k)| {
                r.cert_id.issuer_name_hash.as_bytes() == n && r.cert_id.issuer_key_hash.as_bytes() == k
            })
    }) else {
        return no("the answer is about another certificate");
    };
    let this = secs(&single.this_update);
    let next = single.next_update.as_ref().map(secs);
    if this > now + SKEW
        || next.is_some_and(|n| n + SKEW < now)
        || (next.is_none() && now - this > MAX_AGE_WITHOUT_NEXT)
    {
        return no("the answer is out of date");
    }
    let tag = single.cert_status.tag();
    let number = match tag {
        der::Tag::ContextSpecific { number, .. } => number.value(),
        _ => return no("the answer could not be read"),
    };
    let (status, revoked_at) = match number {
        0 => (RevocationStatus::Good, None),
        1 => {
            // RevokedInfo: revocationTime GeneralizedTime first.
            let at = der::SliceReader::new(single.cert_status.value())
                .ok()
                .and_then(|mut r| <GeneralizedTime as der::Decode>::decode(&mut r).ok())
                .map(|t| secs(&t));
            (RevocationStatus::Revoked, at)
        }
        _ => (RevocationStatus::Unknown, None),
    };
    Revocation { status, method: "OCSP".into(), host: host.into(), revoked_at, valid_until: next, detail: None }
}

/// Whether a CRL speaks for every certificate of the point it was fetched from: not a delta, no extension this code
/// does not know marked critical, and an issuing distribution point (if any) that names the URL and is not limited.
fn crl_scope_ok(crl: &CertificateList, url: &str) -> Result<(), &'static str> {
    const CRL_NUMBER: &str = "2.5.29.20";
    const DELTA: &str = "2.5.29.27";
    const IDP: &str = "2.5.29.28";
    const AKI: &str = "2.5.29.35";
    const REASON: &str = "2.5.29.21";
    const INVALIDITY: &str = "2.5.29.24";
    for e in crl.tbs_cert_list.crl_extensions.iter().flatten() {
        let oid = e.extn_id.to_string();
        match oid.as_str() {
            DELTA => return Err("only a change list was offered"),
            IDP => {
                let Ok(idp) =
                    x509_cert::ext::pkix::crl::dp::IssuingDistributionPoint::from_der(e.extn_value.as_bytes())
                else {
                    return Err("the list could not be read");
                };
                if idp.only_contains_user_certs
                    || idp.only_contains_ca_certs
                    || idp.only_contains_attribute_certs
                    || idp.only_some_reasons.is_some()
                    || idp.indirect_crl
                {
                    return Err("the list covers only part of the certificates");
                }
                // The point must be named, as a full name, and include the address the list was fetched from.
                match &idp.distribution_point {
                    Some(DistributionPointName::FullName(names))
                        if names.iter().filter_map(uri_of).any(|u| u == url) => {}
                    _ => return Err("the list is for another place"),
                }
            }
            CRL_NUMBER | AKI => {}
            _ if e.critical => return Err("the list has a part this app does not read"),
            _ => {}
        }
    }
    for r in crl.tbs_cert_list.revoked_certificates.iter().flatten() {
        for e in r.crl_entry_extensions.iter().flatten() {
            let oid = e.extn_id.to_string();
            if e.critical && oid != REASON && oid != INVALIDITY {
                return Err("the list has a part this app does not read");
            }
        }
    }
    Ok(())
}

/// Reads and checks a CRL for `cert`, fetched from `url`.
pub fn read_crl(
    answer: &[u8],
    url: &str,
    cert: &Certificate,
    issuer: &Certificate,
    host: &str,
    now: i64,
) -> Revocation {
    let no = |why: &str| not_checked("CRL", host, why);
    let Ok(crl) = CertificateList::from_der(answer) else { return no("the list could not be read") };
    if crl.tbs_cert_list.issuer != issuer.tbs_certificate.subject {
        return no("the list is from another authority");
    }
    if let Err(why) = crl_scope_ok(&crl, url) {
        return no(why);
    }
    let Ok(tbs) = crl.tbs_cert_list.to_der() else { return no("the list could not be read") };
    let Some(sig) = crl.signature.as_bytes() else { return no("the list could not be read") };
    if chain::verify_signature(&issuer.tbs_certificate.subject_public_key_info, &crl.signature_algorithm.oid, &tbs, sig)
        != Ok(true)
    {
        return no("the list is not signed by the authority");
    }
    let s = |t: &x509_cert::time::Time| t.to_unix_duration().as_secs() as i64;
    let this = s(&crl.tbs_cert_list.this_update);
    let next = crl.tbs_cert_list.next_update.as_ref().map(s);
    if this > now + SKEW
        || next.is_some_and(|n| n + SKEW < now)
        || (next.is_none() && now - this > MAX_AGE_WITHOUT_NEXT)
    {
        return no("the list is out of date");
    }
    let serial = &cert.tbs_certificate.serial_number;
    let revoked = crl.tbs_cert_list.revoked_certificates.iter().flatten().find(|r| &r.serial_number == serial);
    let (status, revoked_at) = match revoked {
        Some(r) => (RevocationStatus::Revoked, Some(s(&r.revocation_date))),
        None => (RevocationStatus::Good, None),
    };
    Revocation { status, method: "CRL".into(), host: host.into(), revoked_at, valid_until: next, detail: None }
}

/// The most an answer may be (a CRL can be large).
pub const MAX_ANSWER: usize = 10 << 20;

/// One request: an OCSP POST or a CRL GET. No cookies, no credentials, a generic agent, redirects not followed.
/// Whether an address may be asked: a public one only. Loopback is allowed in debug builds (tests, the emulator).
fn public_address(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    if ip.is_loopback() {
        return cfg!(debug_assertions);
    }
    match ip {
        IpAddr::V4(v4) => {
            !(v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || v4.octets()[0] == 0
                || v4.octets()[0] >= 240
                || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]))
                || (v4.octets()[0] == 192 && v4.octets()[1] == 0 && v4.octets()[2] == 0)
                || (v4.octets()[0] == 198 && (18..20).contains(&v4.octets()[1])))
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            let seg = s[0];
            !(v6.is_unspecified()
                || v6.is_multicast()
                || (seg & 0xfe00) == 0xfc00
                || (seg & 0xffc0) == 0xfe80
                || (seg & 0xffc0) == 0xfec0
                || seg == 0x2002
                || (seg == 0x0064 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0])
                || s[..6] == [0, 0, 0, 0, 0, 0]
                || v6.to_ipv4_mapped().is_some_and(|v4| !public_address(std::net::IpAddr::V4(v4))))
        }
    }
}

/// Checks the address the certificate names and resolves it once: http or https, no user info, the standard port
/// (any port in debug builds), and only public addresses. The request then goes to exactly the address checked.
async fn target(url: &str) -> Result<(url::Url, String, Vec<std::net::SocketAddr>), String> {
    let parsed = url::Url::parse(url).map_err(|_| "the address could not be read".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("the certificate names an address this app does not ask".into());
    }
    let port = parsed.port_or_known_default().ok_or("the address has no port")?;
    if parsed.port().is_some() && !cfg!(debug_assertions) && port != 80 && port != 443 {
        return Err("the certificate names an unusual port".into());
    }
    let host = parsed.host_str().ok_or("the address has no host")?.to_string();
    let bare = host.trim_start_matches('[').trim_end_matches(']').to_string();
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((bare.as_str(), port))
        .await
        .map_err(|_| "the server could not be found".to_string())?
        .collect();
    if addrs.is_empty() {
        return Err("the server could not be found".into());
    }
    if !addrs.iter().all(|a| public_address(a.ip())) {
        return Err("the certificate names a private address".into());
    }
    Ok((parsed, bare, addrs))
}

pub async fn fetch(url: &str, ocsp_body: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let (parsed, host, addrs) = target(url).await?;
    // Every address checked, and only those, may be used.
    let client = reqwest::Client::builder()
        .resolve_to_addrs(&host, &addrs)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(20))
        .user_agent("kweb-mail")
        .build()
        .map_err(|_| "no connection could be made".to_string())?;
    let url = parsed.as_str();
    let request = match ocsp_body {
        Some(body) => client.post(url).header("Content-Type", "application/ocsp-request").body(body),
        None => client.get(url),
    };
    let mut resp = request.send().await.map_err(|_| "the server could not be reached".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("the server answered {}", resp.status().as_u16()));
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| "the answer was cut off".to_string())? {
        out.extend_from_slice(&chunk);
        if out.len() > MAX_ANSWER {
            return Err("the answer is too large".into());
        }
    }
    Ok(out)
}

/// Asks for the status of `cert` (DER) issued by `issuer` (DER).
pub async fn check(cert_der: &[u8], issuer_der: &[u8], now: i64) -> Revocation {
    let (Ok(cert), Ok(issuer)) = (Certificate::from_der(cert_der), Certificate::from_der(issuer_der)) else {
        return not_checked("", "", "the certificate could not be read");
    };
    match where_to_ask(&cert) {
        Where::Ocsp(url) => {
            let host = host_of(&url);
            let body = match ocsp_request(&cert, &issuer) {
                Ok(b) => b,
                Err(e) => return not_checked("OCSP", &host, &e),
            };
            match fetch(&url, Some(body)).await {
                Ok(answer) => read_ocsp(&answer, &cert, &issuer, &host, now),
                Err(e) => not_checked("OCSP", &host, &e),
            }
        }
        Where::Crl(url) => {
            let host = host_of(&url);
            match fetch(&url, None).await {
                Ok(answer) => read_crl(&answer, &url, &cert, &issuer, &host, now),
                Err(e) => not_checked("CRL", &host, &e),
            }
        }
        Where::Nowhere => not_checked("", "", "the certificate names no place to ask"),
    }
}
