//! Compatibility fixtures made by the previous crypto stack (base commit ec39930: rsa 0.9.10,
//! pgp 0.21.1, cms 0.2.3, p256 0.13, p12-keystore 0.4.2) with throwaway test keys only.
//! Proves that stored secret keys, certificates, PKCS#12 archives, detached signatures, and
//! signed-and-encrypted messages produced by the released app still open cleanly.

use zeroize::Zeroizing;

use super::{analyze::*, openpgp, smime, tests::now, tests_decrypt::text_of, types::*};

const FIX_NOW: i64 = 1_767_323_045;
const RSA3072_PASS: &str = "compat-rsa3072";
const SMIME_P12_PASS: &str = "compat-p12";
const SMIME_P256_P12_PASS: &str = "compat-p256-p12";

fn cfx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/crypto_compat/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("compat fixture {path}: {e}"))
}

fn pgp_pub_row(name: &str) -> KeyRow {
    let key = openpgp::parse_public(&cfx(name)).unwrap().remove(0);
    let info = openpgp::info(&key);
    KeyRow {
        id: format!("pgp:{}", info.fingerprint),
        kind: KeyKind::Pgp,
        label: info.user_ids.first().cloned().unwrap_or_default(),
        emails: info.emails.clone(),
        fingerprint: info.fingerprint.clone(),
        material: openpgp::public_bytes(&key).unwrap(),
        unchecked: false,
        on_card: false,
    }
}

/// The stored form of a secret key is raw bytes. The fixture holds them as base64: F-Droid refuses a
/// source tree with binary `.bin` files.
fn pgp_stored_secret(b64_name: &str, id: &str, stored: Option<&str>) -> SecretKey {
    let material = Zeroizing::new(super::mime::base64_lenient(&cfx(b64_name)).unwrap());
    let key = openpgp::parse_secret(&material).unwrap().remove(0);
    SecretKey {
        id: id.into(),
        kind: KeyKind::Pgp,
        label: id.into(),
        fingerprint: openpgp::fingerprint_of_secret(&key),
        material,
        cert: Vec::new(),
        stored_passphrase: stored.map(|p| Zeroizing::new(p.to_string())),
    }
}

fn smime_der_row(der_name: &str) -> KeyRow {
    let der = cfx(der_name);
    let info = smime::cert_info(&der).unwrap();
    KeyRow {
        id: format!("x509:{}", info.fingerprint),
        kind: KeyKind::Smime,
        label: info.subject,
        emails: info.emails,
        fingerprint: info.fingerprint,
        material: der,
        unchecked: false,
        on_card: false,
    }
}

fn open_at(raw: &[u8], keys: &[KeyRow], secrets: &[SecretKey], passphrase: Option<&str>, at: i64) -> Outcome {
    let lookup = |_: &str| None;
    analyze(raw, &Context { now: at, keys, first_seen: &lookup, secrets, passphrase, anchors: &[], card: None })
}

#[test]
fn old_pgp_rsa2048_key_and_messages_still_work() {
    let pub_row = pgp_pub_row("pgp-rsa2048.pub.asc");
    let sec = pgp_stored_secret("pgp-rsa2048.sec.b64", "rsa2048", None);

    let signed = open_at(&cfx("pgp-rsa2048-detached.eml"), std::slice::from_ref(&pub_row), &[], None, FIX_NOW);
    assert_eq!(signed.view.kind, CryptoKind::PgpSigned);
    assert_eq!(signed.view.signature, SignatureState::Verified, "{:?}", signed.view);

    let enc = open_at(
        &cfx("pgp-rsa2048-enc-signed.eml"),
        std::slice::from_ref(&pub_row),
        std::slice::from_ref(&sec),
        None,
        FIX_NOW,
    );
    assert_eq!(enc.view.kind, CryptoKind::PgpEncrypted);
    assert_eq!(enc.view.encryption, EncryptionState::Decrypted, "{:?}", enc.view);
    assert_eq!(enc.view.signature, SignatureState::Verified, "{:?}", enc.view);
    assert!(text_of(&enc).contains("Compat RSA-2048 message"));
    assert_eq!(enc.view.content.as_ref().unwrap().attachments.len(), 1);
}

#[test]
fn old_pgp_rsa3072_passphrase_protected_key_and_messages_still_work() {
    // Passphrase-protected armored key import
    let imported = openpgp::parse_secret(&cfx("pgp-rsa3072-locked.sec.asc")).unwrap().remove(0);
    assert!(openpgp::is_locked(&imported));
    assert!(!openpgp::passphrase_opens(&imported, "wrong-pass"));
    assert!(openpgp::passphrase_opens(&imported, RSA3072_PASS));

    let pub_row = pgp_pub_row("pgp-rsa3072.pub.asc");
    let sec = pgp_stored_secret("pgp-rsa3072-locked.sec.b64", "rsa3072", None);

    let signed = open_at(&cfx("pgp-rsa3072-detached.eml"), std::slice::from_ref(&pub_row), &[], None, FIX_NOW);
    assert_eq!(signed.view.signature, SignatureState::Verified, "{:?}", signed.view);

    let need_pw = open_at(
        &cfx("pgp-rsa3072-enc-signed.eml"),
        std::slice::from_ref(&pub_row),
        std::slice::from_ref(&sec),
        None,
        FIX_NOW,
    );
    assert_eq!(need_pw.view.encryption, EncryptionState::NeedPassphrase);

    let wrong_pw = open_at(
        &cfx("pgp-rsa3072-enc-signed.eml"),
        std::slice::from_ref(&pub_row),
        std::slice::from_ref(&sec),
        Some("wrong-pass"),
        FIX_NOW,
    );
    assert_eq!(wrong_pw.view.encryption, EncryptionState::WrongPassphrase);

    let enc = open_at(
        &cfx("pgp-rsa3072-enc-signed.eml"),
        std::slice::from_ref(&pub_row),
        std::slice::from_ref(&sec),
        Some(RSA3072_PASS),
        FIX_NOW,
    );
    assert_eq!(enc.view.encryption, EncryptionState::Decrypted, "{:?}", enc.view);
    assert_eq!(enc.view.signature, SignatureState::Verified, "{:?}", enc.view);
    assert!(text_of(&enc).contains("Compat RSA-3072 message"));
}

#[test]
fn old_pgp_ed25519_x25519_key_and_messages_still_work() {
    let pub_row = pgp_pub_row("pgp-ed25519.pub.asc");
    let sec = pgp_stored_secret("pgp-ed25519.sec.b64", "ed25519", None);

    let signed = open_at(&cfx("pgp-ed25519-detached.eml"), std::slice::from_ref(&pub_row), &[], None, FIX_NOW);
    assert_eq!(signed.view.signature, SignatureState::Verified, "{:?}", signed.view);

    let enc = open_at(
        &cfx("pgp-ed25519-enc-signed.eml"),
        std::slice::from_ref(&pub_row),
        std::slice::from_ref(&sec),
        None,
        FIX_NOW,
    );
    assert_eq!(enc.view.encryption, EncryptionState::Decrypted, "{:?}", enc.view);
    assert_eq!(enc.view.signature, SignatureState::Verified, "{:?}", enc.view);
    assert!(text_of(&enc).contains("Compat Ed25519/X25519 message"));
}

#[test]
fn old_pgp_p256_key_and_messages_still_work() {
    let pub_row = pgp_pub_row("pgp-p256.pub.asc");
    let sec = pgp_stored_secret("pgp-p256.sec.b64", "p256", None);

    let signed = open_at(&cfx("pgp-p256-detached.eml"), std::slice::from_ref(&pub_row), &[], None, FIX_NOW);
    assert_eq!(signed.view.signature, SignatureState::Verified, "{:?}", signed.view);

    let enc = open_at(
        &cfx("pgp-p256-enc-signed.eml"),
        std::slice::from_ref(&pub_row),
        std::slice::from_ref(&sec),
        None,
        FIX_NOW,
    );
    assert_eq!(enc.view.encryption, EncryptionState::Decrypted, "{:?}", enc.view);
    assert_eq!(enc.view.signature, SignatureState::Verified, "{:?}", enc.view);
    assert!(text_of(&enc).contains("Compat P-256 message"));
}

#[test]
fn old_smime_rsa_and_pkcs12_and_messages_still_work() {
    // PKCS#12 import
    let (p12_cert, p12_pkcs8) = smime::import_pkcs12(&cfx("smime-rsa.p12"), SMIME_P12_PASS).unwrap();
    assert_eq!(smime::import_pkcs12(&cfx("smime-rsa.p12"), "wrong").unwrap_err(), smime::P12Error::WrongPassphrase);
    assert_eq!(p12_cert, cfx("smime-rsa.crt.der"));
    assert_eq!(p12_pkcs8.as_slice(), cfx("smime-rsa.pkcs8.der").as_slice());

    let cert_row = smime_der_row("smime-rsa.crt.der");
    let sec = SecretKey {
        id: "smime-rsa".into(),
        kind: KeyKind::Smime,
        label: "Carol".into(),
        fingerprint: cert_row.fingerprint.clone(),
        material: Zeroizing::new(cfx("smime-rsa.pkcs8.der")),
        cert: cfx("smime-rsa.crt.der"),
        stored_passphrase: None,
    };

    let detached_raw = cfx("smime-rsa-detached.eml");
    let parsed = super::mime::parse(&detached_raw).unwrap();
    let signed_bytes = super::mime::canonical_crlf(&detached_raw[parsed.children[0].whole.clone()]);
    let sig_der = parsed.children[1].decoded_body(&detached_raw);
    let verified = smime::verify(&sig_der, Some(&signed_bytes), std::slice::from_ref(&p12_cert), now());
    assert!(
        matches!(verified.verdict, smime::Verdict::Valid { from_keyring: true, signed_at: Some(FIX_NOW), .. }),
        "{:?}",
        verified.verdict
    );

    // The fixture was stamped with FIX_NOW (2026-01-02), before carol.crt.pem's notBefore (2026-11-15),
    // so after cryptographic verification succeeds, analyze reports KeyExpired.
    let signed = open_at(&detached_raw, std::slice::from_ref(&cert_row), &[], None, now());
    assert_eq!(signed.view.kind, CryptoKind::SmimeSigned);
    assert_eq!(signed.view.signature, SignatureState::KeyExpired, "{:?}", signed.view);

    let enc = open_at(
        &cfx("smime-rsa-enc-signed.eml"),
        std::slice::from_ref(&cert_row),
        std::slice::from_ref(&sec),
        None,
        now(),
    );
    assert_eq!(enc.view.encryption, EncryptionState::Decrypted, "{:?}", enc.view);
    assert_eq!(enc.view.signature, SignatureState::KeyExpired, "{:?}", enc.view);
    assert!(enc.view.remote_content_blocked);
    assert!(text_of(&enc).contains("Compat S/MIME RSA message"));
}

#[test]
fn old_smime_p256_cert_signature_and_p12_refusal_still_work() {
    // P-256 PKCS#12 is still refused as non-RSA
    assert_eq!(smime::import_pkcs12(&cfx("smime-p256.p12"), SMIME_P256_P12_PASS).unwrap_err(), smime::P12Error::NotRsa);

    let cert_row = smime_der_row("smime-p256.crt.der");
    let signed = open_at(&cfx("smime-p256-detached.eml"), std::slice::from_ref(&cert_row), &[], None, FIX_NOW);
    assert_eq!(signed.view.kind, CryptoKind::SmimeSigned);
    assert_eq!(signed.view.signature, SignatureState::Verified, "{:?}", signed.view);
}

#[test]
fn smime_rsa_decryption_failures_return_the_same_error() {
    use cms::{content_info::ContentInfo, enveloped_data::EnvelopedData, enveloped_data::RecipientInfo};
    use der::{
        asn1::{OctetString, SetOfVec},
        Any, Decode, Encode,
    };

    let cert = cfx("smime-rsa.crt.der");
    let pkcs8 = cfx("smime-rsa.pkcs8.der");
    let priv_key = smime::Private { cert: &cert, pkcs8: &pkcs8 };

    let raw = cfx("smime-rsa-enc-signed.eml");
    let body = &raw[raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4..];
    let cms_der = super::mime::base64_lenient(body).unwrap();
    assert!(smime::decrypt(&cms_der, &[priv_key]).is_ok());

    let mutate = |f: &dyn Fn(&mut EnvelopedData)| -> Vec<u8> {
        let mut info = ContentInfo::from_der(&cms_der).unwrap();
        let mut env = info.content.decode_as::<EnvelopedData>().unwrap();
        f(&mut env);
        info.content = Any::encode_from(&env).unwrap();
        info.to_der().unwrap()
    };

    // Corrupted RSA key-transport ciphertext (triggers PKCS#1 v1.5 implicit rejection -> Failed)
    let bad_rsa_pad = mutate(&|env| {
        let mut recips = std::mem::take(&mut env.recip_infos.0).into_vec();
        if let RecipientInfo::Ktri(k) = &mut recips[0] {
            let mut b = k.enc_key.as_bytes().to_vec();
            b[0] ^= 0x01;
            k.enc_key = OctetString::new(b).unwrap();
        }
        env.recip_infos.0 = SetOfVec::try_from(recips).unwrap();
    });
    assert_eq!(
        smime::decrypt(&bad_rsa_pad, &[smime::Private { cert: &cert, pkcs8: &pkcs8 }]),
        Err(smime::DecryptFail::Failed)
    );

    // Truncated RSA key-transport ciphertext (wrong ciphertext length -> Failed)
    let short_rsa = mutate(&|env| {
        let mut recips = std::mem::take(&mut env.recip_infos.0).into_vec();
        if let RecipientInfo::Ktri(k) = &mut recips[0] {
            let b = k.enc_key.as_bytes()[..16].to_vec();
            k.enc_key = OctetString::new(b).unwrap();
        }
        env.recip_infos.0 = SetOfVec::try_from(recips).unwrap();
    });
    assert_eq!(
        smime::decrypt(&short_rsa, &[smime::Private { cert: &cert, pkcs8: &pkcs8 }]),
        Err(smime::DecryptFail::Failed)
    );

    // Corrupted AES-CBC ciphertext (invalid PKCS#7 padding -> Failed)
    let bad_cbc = mutate(&|env| {
        let mut b = env.encrypted_content.encrypted_content.as_ref().unwrap().as_bytes().to_vec();
        *b.last_mut().unwrap() ^= 0xFF;
        env.encrypted_content.encrypted_content = Some(OctetString::new(b).unwrap());
    });
    assert_eq!(
        smime::decrypt(&bad_cbc, &[smime::Private { cert: &cert, pkcs8: &pkcs8 }]),
        Err(smime::DecryptFail::Failed)
    );
}
