//! Stage 5: chains and revocation against authorities made with OpenSSL (`dev/make_chain_fixtures.sh`).

use der::Decode;
use x509_cert::Certificate;

use super::{
    analyze::{analyze, Context},
    chain::{self, Invalid},
    revocation::{self, RevocationStatus, Where},
    smime,
    types::SignatureState,
};

/// 2027-01-01: the fixtures' certificates run from 2025 to 2125; the expired one ended in 2021.
const NOW: i64 = 1_798_761_600;

fn fx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/chain/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|_| panic!("missing fixture {path}"))
}

fn der(name: &str) -> Vec<u8> {
    smime::parse_certificates(&fx(name)).remove(0)
}

fn cert(name: &str) -> Certificate {
    Certificate::from_der(&der(name)).unwrap()
}

fn check(leaf: &str, from: &str) -> Result<chain::ValidPath, Invalid> {
    chain::validate(&der(leaf), &[der("inter.pem")], &[der("root.pem")], from, NOW)
}

#[test]
fn a_certificate_through_an_intermediate_to_a_trusted_root_is_valid() {
    let path = check("good.pem", "dave@example.org").unwrap();
    assert_eq!(path.issued_by, "Kweb Test Intermediate");
    assert_eq!(path.anchor, "Kweb Test Root");
    assert_eq!(path.issuer_der, der("inter.pem"));
}

#[test]
fn without_the_intermediate_or_without_anchors_there_is_no_path() {
    let none = chain::validate(&der("good.pem"), &[], &[der("root.pem")], "dave@example.org", NOW);
    assert_eq!(none, Err(Invalid::NoPath));
    let none = chain::validate(&der("good.pem"), &[der("inter.pem")], &[], "dave@example.org", NOW);
    assert_eq!(none, Err(Invalid::NoAnchors));
    let other_root =
        chain::validate(&der("good.pem"), &[der("inter.pem")], &[der("stranger.pem")], "dave@example.org", NOW);
    assert_eq!(other_root, Err(Invalid::NoPath));
}

#[test]
fn an_expired_certificate_is_not_valid() {
    assert_eq!(check("expired.pem", "dave@example.org"), Err(Invalid::OutOfDate));
}

#[test]
fn a_certificate_for_web_servers_only_is_not_for_mail() {
    assert_eq!(check("tls.pem", "dave@example.org"), Err(Invalid::NotForMail));
}

#[test]
fn the_from_address_must_be_in_the_certificate() {
    assert_eq!(check("other.pem", "dave@example.org"), Err(Invalid::AddressNotInCertificate));
    assert_eq!(check("good.pem", "mallory@example.org"), Err(Invalid::AddressNotInCertificate));
}

#[test]
fn an_unknown_critical_extension_is_refused() {
    assert_eq!(check("critical.pem", "dave@example.org"), Err(Invalid::NotForMail));
}

#[test]
fn an_intermediate_is_not_an_anchor_by_itself_being_present_and_a_leaf_cannot_issue() {
    // A leaf used as an "intermediate" is not a CA.
    let r = chain::validate(&der("good.pem"), &[der("other.pem")], &[der("root.pem")], "dave@example.org", NOW);
    assert_eq!(r, Err(Invalid::NoPath));
}

fn signed_view(anchors: &[Vec<u8>]) -> super::types::CryptoView {
    let lookup = |_: &str| None;
    let raw = fx("smime-signed-chain.eml");
    analyze(
        &raw,
        &Context { now: NOW, keys: &[], first_seen: &lookup, secrets: &[], passphrase: None, anchors, card: None },
    )
    .view
}

#[test]
fn a_signed_message_says_who_issued_the_certificate_only_when_the_chain_holds() {
    let view = signed_view(&[der("root.pem")]);
    assert_eq!(view.signature, SignatureState::CertificateValid);
    assert_eq!(view.issued_by.as_deref(), Some("Kweb Test Intermediate"));
    assert!(view.notes.contains(&super::types::CryptoNote::SmimeNoRevocationCheck));
    let view = signed_view(&[]);
    assert_eq!(view.signature, SignatureState::CertificateNotChecked);
    assert_eq!(view.issued_by, None);
}

#[test]
fn the_certificate_names_where_to_ask() {
    assert_eq!(revocation::where_to_ask(&cert("good.pem")), Where::Ocsp("http://127.0.0.1:18765".into()));
    assert_eq!(revocation::where_to_ask(&cert("crlonly.pem")), Where::Crl("http://127.0.0.1:18766/inter.crl".into()));
    assert_eq!(revocation::where_to_ask(&cert("tls.pem")), Where::Nowhere);
}

#[test]
fn the_ocsp_request_is_the_one_openssl_makes() {
    // OpenSSL's request without a nonce carries the same certificate id and nothing else.
    let ours = revocation::ocsp_request(&cert("good.pem"), &cert("inter.pem")).unwrap();
    assert_eq!(ours, fx("ocsp-good.req"));
}

#[test]
fn ocsp_answers_are_read_and_checked() {
    let (good, inter) = (cert("good.pem"), cert("inter.pem"));
    let r = revocation::read_ocsp(&fx("ocsp-good.resp"), &good, &inter, "h", NOW);
    assert_eq!(r.status, RevocationStatus::Good, "{:?}", r.detail);
    assert!(r.valid_until.is_some());
    let r = revocation::read_ocsp(&fx("ocsp-by-issuer.resp"), &good, &inter, "h", NOW);
    assert_eq!(r.status, RevocationStatus::Good, "{:?}", r.detail);
    let r = revocation::read_ocsp(&fx("ocsp-revoked.resp"), &cert("revoked.pem"), &inter, "h", NOW);
    assert_eq!(r.status, RevocationStatus::Revoked);
    assert!(r.revoked_at.is_some());
}

#[test]
fn a_false_stale_or_misdirected_ocsp_answer_checks_nothing() {
    let (good, inter) = (cert("good.pem"), cert("inter.pem"));
    let r = revocation::read_ocsp(&fx("ocsp-stranger.resp"), &good, &inter, "h", NOW);
    assert_eq!(r.status, RevocationStatus::NotChecked);
    let r = revocation::read_ocsp(&fx("ocsp-stale.resp"), &good, &inter, "h", NOW);
    assert_eq!(r.status, RevocationStatus::NotChecked);
    assert_eq!(r.detail.as_deref(), Some("the answer is out of date"));
    // The answer about the good certificate does not speak for the revoked one.
    let r = revocation::read_ocsp(&fx("ocsp-good.resp"), &cert("revoked.pem"), &inter, "h", NOW);
    assert_eq!(r.status, RevocationStatus::NotChecked);
    let r = revocation::read_ocsp(b"not der", &good, &inter, "h", NOW);
    assert_eq!(r.status, RevocationStatus::NotChecked);
}

#[test]
fn the_crl_is_checked_against_its_issuer() {
    let inter = cert("inter.pem");
    let crl = fx("inter.crl");
    assert_eq!(revocation::read_crl(&crl, &cert("good.pem"), &inter, "h", NOW).status, RevocationStatus::Good);
    let r = revocation::read_crl(&crl, &cert("revoked.pem"), &inter, "h", NOW);
    assert_eq!(r.status, RevocationStatus::Revoked);
    // Read as if the root had issued it: another authority.
    let r = revocation::read_crl(&crl, &cert("good.pem"), &cert("root.pem"), "h", NOW);
    assert_eq!(r.status, RevocationStatus::NotChecked);
}

#[tokio::test]
async fn a_check_sends_one_ocsp_post_with_only_the_certificate_id() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:18765").await.unwrap();
    let answer = fx("ocsp-good.resp");
    let server = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = vec![0u8; 8192];
        let mut got = Vec::new();
        loop {
            let n = sock.read(&mut buf).await.unwrap();
            got.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&got).to_string();
            if let Some(end) = text.find("\r\n\r\n") {
                let len: usize = text
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                if got.len() >= end + 4 + len {
                    break;
                }
            }
        }
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/ocsp-response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            answer.len()
        );
        sock.write_all(head.as_bytes()).await.unwrap();
        sock.write_all(&answer).await.unwrap();
        got
    });
    let r = revocation::check(&der("good.pem"), &der("inter.pem"), NOW).await;
    assert_eq!(r.status, RevocationStatus::Good, "{:?}", r.detail);
    assert_eq!(r.method, "OCSP");
    assert_eq!(r.host, "127.0.0.1");
    let got = server.await.unwrap();
    let text = String::from_utf8_lossy(&got).to_ascii_lowercase();
    assert!(text.starts_with("post / http/1.1"));
    assert!(text.contains("user-agent: kweb-mail"));
    assert!(!text.contains("cookie") && !text.contains("authorization"));
    assert!(got.ends_with(&fx("ocsp-good.req")));
}
