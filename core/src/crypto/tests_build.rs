//! Writing signed and encrypted mail (stage 3), read back by this program's own stage 1 and 2 code and,
//! where GnuPG and OpenSSL are on this machine, by those too (`tests_external`).

use super::{
    build::{self, Addr, BuildError, Encrypt, File, Headers, Protect, Signer},
    openpgp,
    plan::{self, Ask, PlanError},
    smime,
    tests::{cert_row, fx, now, pgp_row},
    tests_decrypt::{carol_secret, open, pgp_secret, text_of},
    types::*,
};
use crate::store::StoredKey;

fn headers(from: (&str, &str), to: (&str, &str)) -> Headers {
    Headers {
        from: Addr { name: from.0.into(), email: from.1.into() },
        to: vec![Addr { name: to.0.into(), email: to.1.into() }],
        cc: Vec::new(),
        subject: "Plans for Tuesday".into(),
        date: 1_767_323_045,
        message_id: "abc123@example.test".into(),
        in_reply_to: vec!["parent@example.test".into()],
        references: vec!["root@example.test".into(), "parent@example.test".into()],
    }
}

fn alice_secret() -> pgp::composed::SignedSecretKey {
    openpgp::parse_secret(&fx("alice.sec.asc")).unwrap().remove(0)
}

fn bob_public() -> pgp::composed::SignedPublicKey {
    openpgp::parse_public(&fx("bob.pub.asc")).unwrap().remove(0)
}

fn alice_public() -> pgp::composed::SignedPublicKey {
    openpgp::parse_public(&fx("alice.pub.asc")).unwrap().remove(0)
}

fn carol_cert() -> Vec<u8> {
    smime::parse_certificates(&fx("carol.crt.pem")).remove(0)
}

fn carol_pkcs8() -> zeroize::Zeroizing<Vec<u8>> {
    smime::import_pkcs12(&fx("carol.p12"), "carol-pass").unwrap().1
}

fn file() -> File {
    File {
        name: "plan.txt".into(),
        mime_type: "text/plain".into(),
        bytes: b"the attached plan\r\nline two\r\n".to_vec(),
    }
}

fn pgp_sign(alice: &pgp::composed::SignedSecretKey) -> Option<Signer<'_>> {
    Some(Signer::Pgp { key: alice, passphrase: "" })
}

// ---- OpenPGP ------------------------------------------------------------------------------------

#[test]
fn a_pgp_signed_message_is_verified_by_stage_one_and_keeps_its_headers() {
    let alice = alice_secret();
    let h = headers(("Alice", "alice@example.test"), ("Bob", "bob@example.test"));
    let protect = Protect { sign: pgp_sign(&alice), encrypt: None, autocrypt: None, now: now() };
    let raw = build::build(&h, "Hello Bob, a signed note with ünïcode.\n", &[file()], &protect).unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    assert!(text.contains("Subject: Plans for Tuesday\r\n"), "{text}");
    assert!(text.contains("In-Reply-To: <parent@example.test>\r\n"));
    assert!(text.contains("multipart/signed"));
    assert!(!text.contains("Bcc"));
    let out = open(&raw, &[pgp_row("alice.pub.asc")], &[], None);
    assert_eq!(out.view.kind, CryptoKind::PgpSigned);
    assert_eq!(out.view.signature, SignatureState::Verified, "{:?}", out.view);
    assert!(out.view.covers_whole_message);
    // The files are in the signed part: a change to the attachment breaks the signature.
    let tampered = String::from_utf8(raw.clone()).unwrap().replacen("Hello Bob", "Hello Bab", 1);
    // (quoted-printable keeps ASCII words readable)
    let out = open(tampered.as_bytes(), &[pgp_row("alice.pub.asc")], &[], None);
    assert_eq!(out.view.signature, SignatureState::Invalid);
}

#[test]
fn a_pgp_message_is_encrypted_for_the_recipient_and_the_sender_and_both_can_read_it() {
    let alice = alice_secret();
    let (bob_pub, alice_pub) = (bob_public(), alice_public());
    let h = headers(("Alice", "alice@example.test"), ("Bob", "bob@example.test"));
    let protect = Protect {
        sign: None,
        encrypt: Some(Encrypt::Pgp { keys: vec![&bob_pub, &alice_pub], hide: false }),
        autocrypt: None,
        now: now(),
    };
    let raw = build::build(&h, "Secret plans for the week\n", &[file()], &protect).unwrap();
    let text = String::from_utf8_lossy(&raw).into_owned();
    assert!(text.contains("multipart/encrypted"));
    assert!(!text.contains("Secret plans"), "the text is not in the clear");
    assert!(!text.contains("the attached plan"));
    assert!(text.contains("Subject: Plans for Tuesday"), "the subject stays in the clear, as the screens say");
    // Bob (locked key) opens it with his passphrase.
    let bob = pgp_secret("bob.sec.asc", "bob", None);
    let out = open(&raw, &[], std::slice::from_ref(&bob), Some("bob-pass"));
    assert_eq!(out.view.encryption, EncryptionState::Decrypted, "{:?}", out.view);
    assert!(text_of(&out).contains("Secret plans for the week"));
    let c = out.view.content.as_ref().unwrap();
    assert_eq!(c.attachments.len(), 1, "the file is inside the encryption");
    assert_eq!(c.attachments[0].name, "plan.txt");
    // The sender reads her own sent copy.
    let own = pgp_secret("alice.sec.asc", "alice", None);
    let out = open(&raw, &[], std::slice::from_ref(&own), None);
    assert_eq!(out.view.encryption, EncryptionState::Decrypted);
    // Somebody else cannot.
    let mallory = pgp_secret("mallory.sec.asc", "mallory", None);
    let out = open(&raw, &[], std::slice::from_ref(&mallory), Some("x"));
    assert_ne!(out.view.encryption, EncryptionState::Decrypted);
    let _ = alice;
}

#[test]
fn sign_then_encrypt_puts_the_signature_inside_and_it_is_checked_on_opening() {
    let alice = alice_secret();
    let (bob_pub, alice_pub) = (bob_public(), alice_public());
    let h = headers(("Alice", "alice@example.test"), ("Bob", "bob@example.test"));
    let protect = Protect {
        sign: pgp_sign(&alice),
        encrypt: Some(Encrypt::Pgp { keys: vec![&bob_pub, &alice_pub], hide: false }),
        autocrypt: None,
        now: now(),
    };
    let raw = build::build(&h, "Signed and sealed\n", &[], &protect).unwrap();
    let bob = pgp_secret("bob.sec.asc", "bob", None);
    let out = open(&raw, &[pgp_row("alice.pub.asc")], std::slice::from_ref(&bob), Some("bob-pass"));
    assert_eq!(out.view.encryption, EncryptionState::Decrypted);
    assert!(out.view.notes.contains(&CryptoNote::SignedInsideEncryption));
    assert_eq!(out.view.signature, SignatureState::Verified, "{:?}", out.view);
    assert!(text_of(&out).contains("Signed and sealed"));
}

#[test]
fn a_bcc_recipient_is_not_named_by_the_message_or_its_packets_when_hidden() {
    let (bob_pub, alice_pub) = (bob_public(), alice_public());
    let h = headers(("Alice", "alice@example.test"), ("Carl", "carl@example.test"));
    let make = |hide: bool| {
        let protect = Protect {
            sign: None,
            encrypt: Some(Encrypt::Pgp { keys: vec![&bob_pub, &alice_pub], hide }),
            autocrypt: None,
            now: now(),
        };
        build::build(&h, "for bob too\n", &[], &protect).unwrap()
    };
    let armored_ids = |raw: &[u8]| {
        let text = String::from_utf8_lossy(raw).into_owned();
        let start = text.find("-----BEGIN PGP MESSAGE-----").unwrap();
        let end = text.find("-----END PGP MESSAGE-----").unwrap() + "-----END PGP MESSAGE-----".len();
        openpgp::recipient_ids(&text.as_bytes()[start..end]).unwrap()
    };
    let hidden = make(true);
    assert!(armored_ids(&hidden).is_empty(), "the packets do not say whose keys they are for");
    assert!(!String::from_utf8_lossy(&hidden).to_ascii_lowercase().contains("bob@example.test"));
    let named = make(false);
    assert_eq!(armored_ids(&named).len(), 2);
    // Hidden mail still opens: the keys are tried one by one.
    let bob = pgp_secret("bob.sec.asc", "bob", None);
    let out = open(&hidden, &[], std::slice::from_ref(&bob), Some("bob-pass"));
    assert_eq!(out.view.encryption, EncryptionState::Decrypted);
}

#[test]
fn a_locked_signing_key_needs_its_passphrase_and_a_wrong_one_is_told() {
    let bob = openpgp::parse_secret(&fx("bob.sec.asc")).unwrap().remove(0);
    let h = headers(("Bob", "bob@example.test"), ("Alice", "alice@example.test"));
    let with = |pass: &'static str| {
        let protect = Protect {
            sign: Some(Signer::Pgp { key: &bob, passphrase: pass }),
            encrypt: None,
            autocrypt: None,
            now: now(),
        };
        build::build(&h, "x\n", &[], &protect)
    };
    assert_eq!(with("").unwrap_err(), BuildError::NeedPassphrase);
    assert_eq!(with("nope").unwrap_err(), BuildError::WrongPassphrase);
    let raw = with("bob-pass").unwrap();
    assert_eq!(open(&raw, &[pgp_row("bob.pub.asc")], &[], None).view.signature, SignatureState::Verified);
    // No error says anything of the passphrase or the message.
    for e in [BuildError::NeedPassphrase, BuildError::WrongPassphrase] {
        assert!(!e.text().contains("bob-pass"));
    }
}

#[test]
fn a_revoked_key_is_not_encrypted_to() {
    let rex = openpgp::parse_public(&fx("rex-revoked.pub.asc")).unwrap().remove(0);
    assert!(!build::pgp_can_encrypt(&rex, now()));
    let alice_pub = alice_public();
    let h = headers(("Alice", "alice@example.test"), ("Rex", "rex@example.test"));
    let protect = Protect {
        sign: None,
        encrypt: Some(Encrypt::Pgp { keys: vec![&rex, &alice_pub], hide: false }),
        autocrypt: None,
        now: now(),
    };
    assert!(matches!(build::build(&h, "x\n", &[], &protect), Err(BuildError::NoEncryptionKey(_))));
}

// ---- S/MIME -------------------------------------------------------------------------------------

#[test]
fn an_smime_signed_message_is_verified_by_stage_one() {
    let pkcs8 = carol_pkcs8();
    let cert = carol_cert();
    let h = headers(("Carol", "carol@example.test"), ("Bob", "bob@example.test"));
    let protect = Protect {
        sign: Some(Signer::Smime { cert: &cert, pkcs8: &pkcs8 }),
        encrypt: None,
        autocrypt: None,
        now: now(),
    };
    let raw = build::build(&h, "Signed by Carol\n", &[file()], &protect).unwrap();
    let out = open(&raw, &[cert_row("carol.crt.pem")], &[], None);
    assert_eq!(out.view.kind, CryptoKind::SmimeSigned);
    assert_eq!(out.view.signature, SignatureState::Verified, "{:?}", out.view);
    // Without her certificate in the keyring it is only "certificate not checked".
    let out = open(&raw, &[], &[], None);
    assert_eq!(out.view.signature, SignatureState::CertificateNotChecked);
    let tampered = String::from_utf8(raw).unwrap().replacen("Signed by Carol", "Signed by Carob", 1);
    assert_eq!(
        open(tampered.as_bytes(), &[cert_row("carol.crt.pem")], &[], None).view.signature,
        SignatureState::Invalid
    );
}

#[test]
fn an_smime_message_is_encrypted_and_signed_inside_and_the_owner_opens_it() {
    let pkcs8 = carol_pkcs8();
    let cert = carol_cert();
    let h = headers(("Carol", "carol@example.test"), ("Carol", "carol@example.test"));
    let seal = |sign: bool| {
        let protect = Protect {
            sign: sign.then_some(Signer::Smime { cert: &cert, pkcs8: &pkcs8 }),
            encrypt: Some(Encrypt::Smime { certs: vec![cert.as_slice()] }),
            autocrypt: None,
            now: now(),
        };
        build::build(&h, "Sealed for Carol\n", &[file()], &protect).unwrap()
    };
    for sign in [false, true] {
        let raw = seal(sign);
        assert!(!String::from_utf8_lossy(&raw).contains("Sealed for Carol"));
        let carol = carol_secret();
        let out = open(&raw, &[cert_row("carol.crt.pem")], std::slice::from_ref(&carol), None);
        assert_eq!(out.view.encryption, EncryptionState::Decrypted, "{:?}", out.view);
        assert!(text_of(&out).contains("Sealed for Carol"));
        assert_eq!(out.view.content.as_ref().unwrap().attachments.len(), 1);
        if sign {
            assert_eq!(out.view.signature, SignatureState::Verified, "{:?}", out.view);
        }
    }
}

// ---- which keys ---------------------------------------------------------------------------------

fn stored(file: &str, secret: bool, kind: KeyKind, origin: KeyOrigin) -> StoredKey {
    let row = if kind == KeyKind::Pgp { pgp_row(file) } else { cert_row(file) };
    StoredKey {
        entry: KeyEntry {
            id: row.id,
            kind,
            label: row.label,
            emails: row.emails,
            fingerprint: row.fingerprint,
            origin,
            origin_detail: String::new(),
            added_at: 10,
            has_secret: secret,
            needs_passphrase: false,
            unlocked: false,
            expires_at: None,
            verified: false,
            changed_for: Vec::new(),
            on_card: None,
        },
        material: row.material,
    }
}

fn ask<'a>(recipients: &'a [String], sign: bool, encrypt: bool, bcc: bool) -> Ask<'a> {
    Ask { sender: "alice@example.test", recipients, has_bcc: bcc, sign, encrypt, now: now() }
}

#[test]
fn the_protocol_follows_the_keys_of_the_sender_and_all_recipients() {
    let keys = vec![
        stored("alice.pub.asc", true, KeyKind::Pgp, KeyOrigin::Own),
        stored("bob.pub.asc", false, KeyKind::Pgp, KeyOrigin::File),
        stored("carol.crt.pem", false, KeyKind::Smime, KeyOrigin::File),
    ];
    let none = |_: &str| None;
    let to = vec!["bob@example.test".to_string()];
    let ok = plan::resolve(&keys, &ask(&to, true, true, false), &none).unwrap();
    assert_eq!(ok.protocol, KeyKind::Pgp);
    assert_eq!(ok.signer.as_deref(), Some(keys[0].entry.id.as_str()));
    assert_eq!(ok.recipients.len(), 1);
    // Sign only needs only the sender's key.
    let to = vec!["nobody@example.test".to_string()];
    assert_eq!(plan::resolve(&keys, &ask(&to, true, false, false), &none).unwrap().protocol, KeyKind::Pgp);
    // A recipient without a key: exactly who is named.
    let to = vec!["bob@example.test".to_string(), "nobody@example.test".to_string(), "other@example.test".to_string()];
    match plan::resolve(&keys, &ask(&to, false, true, false), &none) {
        Err(PlanError::Missing { protocol: KeyKind::Pgp, emails }) => {
            assert_eq!(emails, vec!["nobody@example.test", "other@example.test"]);
        }
        other => panic!("{other:?}"),
    }
    // The sender without any private key for the address.
    let none_own = vec![stored("bob.pub.asc", false, KeyKind::Pgp, KeyOrigin::File)];
    assert_eq!(plan::resolve(&none_own, &ask(&to, true, false, false), &none), Err(PlanError::NoOwnKey));
    // Nothing asked for.
    assert_eq!(plan::resolve(&keys, &ask(&to, false, false, false), &none), Err(PlanError::NothingAsked));
}

#[test]
fn smime_cannot_hide_a_bcc_and_is_refused_with_a_reason() {
    let mut carol = stored("carol.crt.pem", true, KeyKind::Smime, KeyOrigin::Own);
    carol.entry.emails = vec!["alice@example.test".into()];
    let keys = vec![carol, stored("erin.crt.pem", false, KeyKind::Smime, KeyOrigin::File)];
    let none = |_: &str| None;
    let to = vec!["erin@example.test".to_string()];
    assert_eq!(plan::resolve(&keys, &ask(&to, true, true, false), &none).unwrap().protocol, KeyKind::Smime);
    assert_eq!(plan::resolve(&keys, &ask(&to, true, true, true), &none), Err(PlanError::BccWithSmime));
}

#[test]
fn a_key_that_came_by_autocrypt_is_used_with_a_warning_and_the_first_seen_one_wins() {
    let mut bob = stored("bob.pub.asc", false, KeyKind::Pgp, KeyOrigin::Autocrypt);
    bob.entry.added_at = 5;
    let alice = stored("alice.pub.asc", true, KeyKind::Pgp, KeyOrigin::Own);
    let keys = vec![alice, bob.clone()];
    let none = |_: &str| None;
    let to = vec!["bob@example.test".to_string()];
    let ok = plan::resolve(&keys, &ask(&to, false, true, false), &none).unwrap();
    assert!(ok.warnings.iter().any(|w| w.contains("Autocrypt")), "{:?}", ok.warnings);
    // A second key for the same address: the one first seen is used, and the warning says so.
    let mut other = stored("mallory.pub.asc", false, KeyKind::Pgp, KeyOrigin::File);
    other.entry.emails = vec!["bob@example.test".into()];
    other.entry.added_at = 99;
    let keys = vec![stored("alice.pub.asc", true, KeyKind::Pgp, KeyOrigin::Own), bob.clone(), other];
    let first = bob.entry.fingerprint.clone();
    let seen = move |_: &str| Some(first.clone());
    let ok = plan::resolve(&keys, &ask(&to, false, true, false), &seen).unwrap();
    assert_eq!(ok.recipients[0].1, bob.entry.id);
    assert!(ok.warnings.iter().any(|w| w.contains("more than one key")));
}

/// Writes messages for programs other than this one to read (`dev/check_crypto_built.py` runs this with
/// `KWEB_CRYPTO_OUT` set and has GnuPG and OpenSSL check them). Does nothing without it.
#[test]
fn messages_for_other_programs_are_written_when_asked() {
    let Ok(dir) = std::env::var("KWEB_CRYPTO_OUT") else { return };
    let (alice, bob_pub, alice_pub) = (alice_secret(), bob_public(), alice_public());
    let h = headers(("Alice", "alice@example.test"), ("Bob", "bob@example.test"));
    let write = |name: &str, protect: Protect<'_>, files: &[File]| {
        let raw = build::build(
            &h,
            "Secret plans for the week
with a second line
",
            files,
            &protect,
        )
        .unwrap();
        std::fs::write(std::path::Path::new(&dir).join(name), raw).unwrap();
    };
    write("pgp-signed.eml", Protect { sign: pgp_sign(&alice), encrypt: None, autocrypt: None, now: now() }, &[file()]);
    write(
        "pgp-encrypted.eml",
        Protect {
            sign: pgp_sign(&alice),
            encrypt: Some(Encrypt::Pgp { keys: vec![&bob_pub, &alice_pub], hide: false }),
            autocrypt: None,
            now: now(),
        },
        &[file()],
    );
    let (cert, pkcs8) = (carol_cert(), carol_pkcs8());
    let h = headers(("Carol", "carol@example.test"), ("Carol", "carol@example.test"));
    let smime = |name: &str, sign: bool, encrypt: bool| {
        let protect = Protect {
            sign: sign.then_some(Signer::Smime { cert: &cert, pkcs8: &pkcs8 }),
            encrypt: encrypt.then(|| Encrypt::Smime { certs: vec![cert.as_slice()] }),
            autocrypt: None,
            now: now(),
        };
        let raw = build::build(
            &h,
            "Secret plans for the week
with a second line
",
            &[file()],
            &protect,
        )
        .unwrap();
        std::fs::write(std::path::Path::new(&dir).join(name), raw).unwrap();
    };
    smime("smime-signed.eml", true, false);
    smime("smime-encrypted.eml", true, true);
}

// ---- headers: RFC 2047 folding, addresses, control chars, attachments ---------------------------

/// Checks RFC 5322 wire invariants on the outer header block of a built message:
/// CRLF only, no empty line inside headers, every continuation line starts with whitespace,
/// every encoded word is at most 75 chars and decodes to valid UTF-8, and foldable headers stay
/// within 78 columns.
fn assert_valid_wire_headers(raw: &[u8]) {
    let sep = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("header/body CRLF separator");
    let block = &raw[..sep];
    // CRLF only: no bare LF, no bare CR.
    for (i, &b) in block.iter().enumerate() {
        if b == b'\n' {
            assert!(i > 0 && block[i - 1] == b'\r', "bare LF in headers at byte {i}");
        }
        if b == b'\r' {
            assert!(block.get(i + 1) == Some(&b'\n'), "bare CR in headers at byte {i}");
        }
    }
    let text = std::str::from_utf8(block).expect("headers must be ASCII/UTF-8");
    let mut current_name = String::new();
    for (idx, line) in text.split("\r\n").enumerate() {
        assert!(!line.is_empty(), "empty line inside header block at line {idx}:\n{text}");
        if line.starts_with([' ', '\t']) {
            assert!(idx > 0, "header block starts with continuation whitespace");
        } else {
            let Some((name, _)) = line.split_once(':') else {
                panic!("line without leading whitespace or header name at line {idx}: {line:?}\n{text}");
            };
            assert!(
                !name.is_empty() && name.bytes().all(|b| (0x21..=0x7e).contains(&b)),
                "invalid header name {name:?}"
            );
            current_name = name.to_ascii_lowercase();
        }
        // No control characters anywhere on a header line.
        assert!(
            line.bytes().all(|b| b == b'\t' || (0x20..0x7f).contains(&b)),
            "non-ASCII or control in line: {line:?}"
        );
        // Foldable outer headers stay within 78 columns unless a single unbreakable token is longer.
        if matches!(current_name.as_str(), "from" | "to" | "cc" | "subject" | "date" | "in-reply-to" | "references") {
            let trimmed = line.trim_start();
            if line.starts_with([' ', '\t']) {
                assert!(
                    line.len() <= 78 || !trimmed.contains(' '),
                    "continuation line exceeds 78 cols ({}): {line:?}",
                    line.len()
                );
            } else {
                let val = line.split_once(':').map_or("", |(_, v)| v.trim_start());
                assert!(
                    line.len() <= 78 || (!val.contains(' ') && 1 + val.len() > 78),
                    "header line exceeds 78 cols ({}): {line:?}",
                    line.len()
                );
            }
        }
        // Every RFC 2047 encoded word is at most 75 characters and decodes to valid UTF-8.
        for token in line.split_whitespace() {
            let token = token.trim_end_matches(',');
            if token.starts_with("=?") && token.ends_with("?=") {
                assert!(token.len() <= 75, "encoded word exceeds 75 chars ({}): {token}", token.len());
                if let Some(b64) = token.strip_prefix("=?UTF-8?B?").and_then(|s| s.strip_suffix("?=")) {
                    use base64::Engine;
                    let decoded =
                        base64::engine::general_purpose::STANDARD.decode(b64).expect("valid base64 in encoded word");
                    assert!(std::str::from_utf8(&decoded).is_ok(), "encoded word split a UTF-8 character: {token}");
                }
            }
        }
    }
}

fn parsed_addrs(list: Option<mail_parser::AddressList<'_>>) -> Vec<(String, String)> {
    list.map(|a| {
        a.mailboxes()
            .map(|addr| (addr.name().unwrap_or_default().to_string(), addr.address().unwrap_or_default().to_string()))
            .collect()
    })
    .unwrap_or_default()
}

#[test]
fn non_ascii_subjects_round_trip_without_breaking_headers() {
    let alice = alice_secret();
    let protect = Protect { sign: pgp_sign(&alice), encrypt: None, autocrypt: None, now: now() };
    let cases = [
        // Long Turkish subject.
        "Değerli müşterimiz, şubat ayı faturanızın ödeme günü yaklaşıyor, lütfen ığüşöç".to_string(),
        // Exactly 42 UTF-8 bytes (21 * 2 = 42, and 40 + 2 = 42).
        "ü".repeat(21),
        format!("{}ü", "a".repeat(40)),
        // Exactly 43 UTF-8 bytes (41 + 2 = 43, and 21 * 2 + 1 = 43).
        format!("{}ü", "a".repeat(41)),
        format!("{}a", "ü".repeat(21)),
        // Emoji (4-byte code points and ZWJ sequences).
        format!("{} 👨‍👩‍👧‍👦🎉", "🚀✨🔥 ".repeat(10)),
        // One very long non-ASCII word without any spaces, and long ASCII words without spaces.
        "ğüşıöçĞÜŞİÖÇ".repeat(10),
        "x".repeat(72),
        "y".repeat(100),
        // Mixed ASCII and non-ASCII with spaces at and around the 42-byte boundary.
        format!("{} şubat ayı  ödeme   planı", "a".repeat(41)),
        format!("{} şubat ayı  ödeme   planı", "a".repeat(42)),
        "Invoice #123 — ödeme özeti (2026)   with   spaces   preserved".to_string(),
    ];
    for subject in cases {
        let mut h = headers(("Alice", "alice@example.test"), ("Bob", "bob@example.test"));
        h.subject = subject.clone();
        let raw = build::build(&h, "Body text\n", &[], &protect).unwrap();
        assert_valid_wire_headers(&raw);
        let msg = mail_parser::MessageParser::default().parse(&raw).expect("mail-parser parses message");
        assert_eq!(msg.subject(), Some(subject.as_str()), "subject mismatch for {subject:?}");
        assert_eq!(msg.message_id(), Some("abc123@example.test"), "Message-ID lost for {subject:?}");
        let ct = msg.content_type().expect("Content-Type header present");
        assert_eq!(ct.ctype(), "multipart");
        assert_eq!(ct.subtype(), Some("signed"));
    }
}

#[test]
fn long_non_ascii_addresses_and_multiple_recipients_round_trip() {
    let alice = alice_secret();
    let protect = Protect { sign: pgp_sign(&alice), encrypt: None, autocrypt: None, now: now() };
    let from = Addr {
        name: "\"Öztürk, Çağrı\" — Genel Müdür Yardımcısı ve Şube Sorumlusu".into(),
        email: "alice@example.test".into(),
    };
    let to = vec![
        Addr {
            name: "Şebnem Güneş Aydın — Muhasebe ve Finans Departmanı".into(), email: "sebnem@example.test".into()
        },
        Addr { name: "Doe, Jane".into(), email: "jane@example.test".into() },
        Addr {
            name: "İbrahim Yıldırım ığüşöç ĞÜŞİÖÇ Çok Uzun İsimli Alıcı".into(),
            email: "ibrahim@example.test".into(),
        },
        Addr { name: String::new(), email: "bare@example.test".into() },
    ];
    let cc = vec![
        Addr {
            name: "Müller-Lüdenscheidt, Jürgen — Geschäftsführung Köln".into(),
            email: "juergen@example.test".into(),
        },
        Addr { name: "Zeynep Çelik 🧾📋".into(), email: "zeynep@example.test".into() },
    ];
    let h = Headers {
        from: from.clone(),
        to: to.clone(),
        cc: cc.clone(),
        subject: "Değerli müşterimiz, şubat ayı faturanızın ödeme günü yaklaşıyor, lütfen ığüşöç".into(),
        date: 1_767_323_045,
        message_id: "multi-rcpt@example.test".into(),
        in_reply_to: vec![],
        references: vec![],
    };
    let raw = build::build(&h, "Hello all\n", &[], &protect).unwrap();
    assert_valid_wire_headers(&raw);
    let msg = mail_parser::MessageParser::default().parse(&raw).expect("mail-parser parses message");
    assert_eq!(msg.subject(), Some(h.subject.as_str()));
    assert_eq!(msg.message_id(), Some("multi-rcpt@example.test"));
    let ct = msg.content_type().expect("Content-Type header present");
    assert_eq!((ct.ctype(), ct.subtype()), ("multipart", Some("signed")));
    assert_eq!(parsed_addrs(msg.from()), vec![(from.name, from.email)]);
    assert_eq!(parsed_addrs(msg.to()), to.into_iter().map(|a| (a.name, a.email)).collect::<Vec<_>>());
    assert_eq!(parsed_addrs(msg.cc()), cc.into_iter().map(|a| (a.name, a.email)).collect::<Vec<_>>());
}

#[test]
fn control_characters_cannot_inject_headers() {
    let alice = alice_secret();
    let protect = Protect { sign: pgp_sign(&alice), encrypt: None, autocrypt: None, now: now() };
    let h = Headers {
        from: Addr { name: "Alice, Bob\r\nX-Injected: from".into(), email: "alice@example.test".into() },
        to: vec![
            Addr { name: "Şahin\r\nBcc: evil@example.test".into(), email: "bob@example.test".into() },
            Addr { name: "\r\n\t".into(), email: "only-ctrl@example.test".into() },
        ],
        cc: vec![],
        subject: "Hi\r\nBcc: evil@example.test\nX-Evil: 1\x00\x07".into(),
        date: 1_767_323_045,
        message_id: "ctrl-test@example.test".into(),
        in_reply_to: vec![],
        references: vec![],
    };
    let raw = build::build(&h, "Body\n", &[], &protect).unwrap();
    assert_valid_wire_headers(&raw);
    let msg = mail_parser::MessageParser::default().parse(&raw).expect("mail-parser parses message");
    assert!(msg.bcc().is_none(), "Bcc must not be injected");
    assert!(msg.headers().get("X-Injected").is_none(), "X-Injected must not exist");
    assert!(msg.headers().get("X-Evil").is_none(), "X-Evil must not exist");
    assert_eq!(msg.message_id(), Some("ctrl-test@example.test"));
    assert_eq!(parsed_addrs(msg.from()), vec![("Alice, BobX-Injected: from".into(), "alice@example.test".into())]);
    assert_eq!(
        parsed_addrs(msg.to()),
        vec![
            ("ŞahinBcc: evil@example.test".into(), "bob@example.test".into()),
            (String::new(), "only-ctrl@example.test".into()),
        ]
    );
}

#[test]
fn protected_messages_with_long_non_ascii_headers_and_attachments_round_trip() {
    let long_subject = "Değerli müşterimiz, şubat ayı faturanızın ödeme günü yaklaşıyor, lütfen ığüşöç";
    let long_filename = "Değerli_müşterimiz_şubat_ayı_faturanızın_ödeme_özeti_ığüşöç_2026.pdf";
    let attachment =
        File { name: long_filename.into(), mime_type: "application/pdf".into(), bytes: b"%PDF-1.4\nfake\n".to_vec() };
    let from_pgp =
        Addr { name: "Ayşe Yılmaz — Uzun Gönderici Adı ığüşöç".into(), email: "alice@example.test".into() };
    let to_pgp = vec![
        Addr {
            name: "Mehmet Demir — Birinci Uzun Alıcı Adı ığüşöç".into(), email: "bob@example.test".into()
        },
        Addr {
            name: "Fatma Kaya — İkinci Uzun Alıcı Adı ığüşöç".into(), email: "fatma@example.test".into()
        },
    ];
    let h_pgp = Headers {
        from: from_pgp.clone(),
        to: to_pgp.clone(),
        cc: vec![],
        subject: long_subject.into(),
        date: 1_767_323_045,
        message_id: "pgp-long@example.test".into(),
        in_reply_to: vec![],
        references: vec![],
    };

    // 1. OpenPGP signed only.
    let alice = alice_secret();
    let (bob_pub, alice_pub) = (bob_public(), alice_public());
    let raw = build::build(
        &h_pgp,
        "İmzalı mesaj gövdesi\n",
        std::slice::from_ref(&attachment),
        &Protect { sign: pgp_sign(&alice), encrypt: None, autocrypt: None, now: now() },
    )
    .unwrap();
    assert_valid_wire_headers(&raw);
    let msg = mail_parser::MessageParser::default().parse(&raw).unwrap();
    assert_eq!(msg.subject(), Some(long_subject));
    assert_eq!(msg.message_id(), Some("pgp-long@example.test"));
    assert_eq!(parsed_addrs(msg.from()), vec![(from_pgp.name.clone(), from_pgp.email.clone())]);
    assert_eq!(parsed_addrs(msg.to()), to_pgp.iter().map(|a| (a.name.clone(), a.email.clone())).collect::<Vec<_>>());
    assert_eq!(
        (msg.content_type().unwrap().ctype(), msg.content_type().unwrap().subtype()),
        ("multipart", Some("signed"))
    );
    assert!(msg.attachments().any(|a| a.attachment_name() == Some(long_filename)));
    let out = open(&raw, &[pgp_row("alice.pub.asc")], &[], None);
    assert_eq!(out.view.kind, CryptoKind::PgpSigned);
    assert_eq!(out.view.signature, SignatureState::Verified, "{:?}", out.view);

    // 2. OpenPGP signed + encrypted.
    let raw = build::build(
        &h_pgp,
        "Şifreli mesaj gövdesi\n",
        std::slice::from_ref(&attachment),
        &Protect {
            sign: pgp_sign(&alice),
            encrypt: Some(Encrypt::Pgp { keys: vec![&bob_pub, &alice_pub], hide: false }),
            autocrypt: None,
            now: now(),
        },
    )
    .unwrap();
    assert_valid_wire_headers(&raw);
    let msg = mail_parser::MessageParser::default().parse(&raw).unwrap();
    assert_eq!(msg.subject(), Some(long_subject));
    assert_eq!(msg.message_id(), Some("pgp-long@example.test"));
    assert_eq!(parsed_addrs(msg.from()), vec![(from_pgp.name.clone(), from_pgp.email.clone())]);
    assert_eq!(parsed_addrs(msg.to()), to_pgp.iter().map(|a| (a.name.clone(), a.email.clone())).collect::<Vec<_>>());
    assert_eq!(
        (msg.content_type().unwrap().ctype(), msg.content_type().unwrap().subtype()),
        ("multipart", Some("encrypted"))
    );
    let bob = pgp_secret("bob.sec.asc", "bob", None);
    let out = open(&raw, &[pgp_row("alice.pub.asc")], std::slice::from_ref(&bob), Some("bob-pass"));
    assert_eq!(out.view.encryption, EncryptionState::Decrypted, "{:?}", out.view);
    assert_eq!(out.view.signature, SignatureState::Verified, "{:?}", out.view);
    assert_eq!(out.view.content.as_ref().unwrap().attachments[0].name, long_filename);

    // 3. S/MIME signed only & 4. S/MIME signed + encrypted.
    let (cert, pkcs8) = (carol_cert(), carol_pkcs8());
    let from_smime =
        Addr { name: "Çiğdem Arslan — Uzun S/MIME Gönderici Adı".into(), email: "carol@example.test".into() };
    let to_smime = vec![Addr {
        name: "Ömer Faruk Şen — Uzun S/MIME Alıcı Adı ığüşöç".into(),
        email: "carol@example.test".into(),
    }];
    let h_smime = Headers {
        from: from_smime.clone(),
        to: to_smime.clone(),
        cc: vec![],
        subject: long_subject.into(),
        date: 1_767_323_045,
        message_id: "smime-long@example.test".into(),
        in_reply_to: vec![],
        references: vec![],
    };

    let raw = build::build(
        &h_smime,
        "S/MIME imzalı gövde\n",
        std::slice::from_ref(&attachment),
        &Protect {
            sign: Some(Signer::Smime { cert: &cert, pkcs8: &pkcs8 }),
            encrypt: None,
            autocrypt: None,
            now: now(),
        },
    )
    .unwrap();
    assert_valid_wire_headers(&raw);
    let msg = mail_parser::MessageParser::default().parse(&raw).unwrap();
    assert_eq!(msg.subject(), Some(long_subject));
    assert_eq!(msg.message_id(), Some("smime-long@example.test"));
    assert_eq!(parsed_addrs(msg.from()), vec![(from_smime.name.clone(), from_smime.email.clone())]);
    assert_eq!(parsed_addrs(msg.to()), vec![(to_smime[0].name.clone(), to_smime[0].email.clone())]);
    assert_eq!(
        (msg.content_type().unwrap().ctype(), msg.content_type().unwrap().subtype()),
        ("multipart", Some("signed"))
    );
    assert!(msg.attachments().any(|a| a.attachment_name() == Some(long_filename)));
    let out = open(&raw, &[cert_row("carol.crt.pem")], &[], None);
    assert_eq!(out.view.kind, CryptoKind::SmimeSigned);
    assert_eq!(out.view.signature, SignatureState::Verified, "{:?}", out.view);

    let raw = build::build(
        &h_smime,
        "S/MIME şifreli gövde\n",
        std::slice::from_ref(&attachment),
        &Protect {
            sign: Some(Signer::Smime { cert: &cert, pkcs8: &pkcs8 }),
            encrypt: Some(Encrypt::Smime { certs: vec![cert.as_slice()] }),
            autocrypt: None,
            now: now(),
        },
    )
    .unwrap();
    assert_valid_wire_headers(&raw);
    let msg = mail_parser::MessageParser::default().parse(&raw).unwrap();
    assert_eq!(msg.subject(), Some(long_subject));
    assert_eq!(msg.message_id(), Some("smime-long@example.test"));
    assert_eq!(parsed_addrs(msg.from()), vec![(from_smime.name.clone(), from_smime.email.clone())]);
    assert_eq!(parsed_addrs(msg.to()), vec![(to_smime[0].name.clone(), to_smime[0].email.clone())]);
    assert_eq!(
        (msg.content_type().unwrap().ctype(), msg.content_type().unwrap().subtype()),
        ("application", Some("pkcs7-mime"))
    );
    let carol = carol_secret();
    let out = open(&raw, &[cert_row("carol.crt.pem")], std::slice::from_ref(&carol), None);
    assert_eq!(out.view.encryption, EncryptionState::Decrypted, "{:?}", out.view);
    assert_eq!(out.view.signature, SignatureState::Verified, "{:?}", out.view);
    assert_eq!(out.view.content.as_ref().unwrap().attachments[0].name, long_filename);
}

/// Checks that EVERY physical line of the entire built message (headers and body) is at most 998
/// bytes (excluding CRLF), and that outer headers satisfy all wire invariants.
fn assert_whole_message_under_998(raw: &[u8]) {
    assert_valid_wire_headers(raw);
    for (idx, line) in raw.split(|&b| b == b'\n').enumerate() {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        assert!(line.len() <= 998, "physical line {idx} exceeds 998 bytes ({} bytes)", line.len());
    }
}

#[test]
fn overlong_headers_and_filenames_stay_under_998_and_round_trip() {
    let alice = alice_secret();
    let (bob_pub, alice_pub) = (bob_public(), alice_public());
    let bob = pgp_secret("bob.sec.asc", "bob", None);
    let (cert, pkcs8) = (carol_cert(), carol_pkcs8());
    let carol = carol_secret();

    // Cases covering: 1,000+ ASCII without space, long run of spaces, quotes/commas/backslashes,
    // Turkish, emoji, and mixed input.
    let cases: Vec<(&str, String, String, String)> = vec![
        ("ascii-unspaced", "A".repeat(1_050), "N".repeat(1_020), format!("{}.txt", "f".repeat(1_010))),
        (
            "long-spaces",
            format!("Start{}End", " ".repeat(1_050)),
            format!("First{}Last", " ".repeat(1_020)),
            format!("file{}name.pdf", " ".repeat(400)),
        ),
        (
            "ascii-quoted-specials",
            format!("Subject \"quoted\" \\ {}", "S".repeat(1_000)),
            format!("Doe, \"Jane\" \\ {}", "D".repeat(1_000)),
            format!("report \"final\" \\ {}.txt", "r".repeat(1_000)),
        ),
        (
            "turkish",
            "ĞÜŞİÖÇğüşıöç".repeat(120),
            "Çağrı Şebnem Öztürk ığüşöç ".repeat(45).trim().to_string(),
            format!("{}.pdf", "şubat_faturası_ığüşöç_".repeat(30)),
        ),
        (
            "emoji",
            "🚀✨🔥🎉".repeat(150),
            "👩‍💻🎉🚀 ".repeat(80).trim().to_string(),
            format!("{}.png", "🎉🚀✨🔥_".repeat(45)),
        ),
        (
            "mixed",
            format!("Re: {} — şubat 🚀 {} end", "X".repeat(600), " ".repeat(500)),
            format!("\"Müdür, Ali\" 🚀 {}", "M".repeat(980)),
            format!("mixed_ASCII_ığüşöç_🚀_{}.bin", "z".repeat(400)),
        ),
    ];

    let overlong_ref = format!("{}@example.test", "r".repeat(1_000));
    let good_ref = "kept-ref@example.test".to_string();

    for (label, subject, display_name, filename) in &cases {
        let attachment = File {
            name: filename.clone(),
            mime_type: "application/octet-stream".into(),
            bytes: b"payload bytes\r\n".to_vec(),
        };
        let h_pgp = Headers {
            from: Addr { name: display_name.clone(), email: "alice@example.test".into() },
            to: vec![Addr { name: display_name.clone(), email: "bob@example.test".into() }],
            cc: vec![Addr { name: "Doe, Jane".into(), email: "jane@example.test".into() }],
            subject: subject.clone(),
            date: 1_767_323_045,
            message_id: "ok-id@example.test".into(),
            in_reply_to: vec![overlong_ref.clone(), good_ref.clone()],
            references: vec![good_ref.clone(), overlong_ref.clone()],
        };

        // 1. OpenPGP signed
        let raw = build::build(
            &h_pgp,
            "Body\n",
            std::slice::from_ref(&attachment),
            &Protect { sign: pgp_sign(&alice), encrypt: None, autocrypt: None, now: now() },
        )
        .unwrap();
        assert_whole_message_under_998(&raw);
        let msg = mail_parser::MessageParser::default().parse(&raw).expect("parse pgp signed");
        assert_eq!(msg.subject(), Some(subject.as_str()), "pgp signed subject ({label})");
        assert_eq!(
            parsed_addrs(msg.from()),
            vec![(display_name.clone(), "alice@example.test".into())],
            "pgp signed from ({label})"
        );
        assert_eq!(
            parsed_addrs(msg.to()),
            vec![(display_name.clone(), "bob@example.test".into())],
            "pgp signed to ({label})"
        );
        assert!(
            msg.attachments().any(|a| a.attachment_name() == Some(filename.as_str())),
            "pgp signed filename ({label})"
        );
        assert!(
            !String::from_utf8_lossy(&raw).contains(&overlong_ref),
            "over-long reference must be omitted ({label})"
        );
        assert!(String::from_utf8_lossy(&raw).contains(&format!("<{good_ref}>")), "valid reference kept ({label})");
        let out = open(&raw, &[pgp_row("alice.pub.asc")], &[], None);
        assert_eq!(out.view.signature, SignatureState::Verified, "pgp signed verify ({label})");

        // 2. OpenPGP signed + encrypted
        let raw = build::build(
            &h_pgp,
            "Secret body\n",
            std::slice::from_ref(&attachment),
            &Protect {
                sign: pgp_sign(&alice),
                encrypt: Some(Encrypt::Pgp { keys: vec![&bob_pub, &alice_pub], hide: false }),
                autocrypt: None,
                now: now(),
            },
        )
        .unwrap();
        assert_whole_message_under_998(&raw);
        let msg = mail_parser::MessageParser::default().parse(&raw).expect("parse pgp encrypted");
        assert_eq!(msg.subject(), Some(subject.as_str()), "pgp enc subject ({label})");
        assert_eq!(
            parsed_addrs(msg.from()),
            vec![(display_name.clone(), "alice@example.test".into())],
            "pgp enc from ({label})"
        );
        let out = open(&raw, &[pgp_row("alice.pub.asc")], std::slice::from_ref(&bob), Some("bob-pass"));
        assert_eq!(out.view.encryption, EncryptionState::Decrypted, "pgp enc decrypt ({label})");
        assert_eq!(out.view.signature, SignatureState::Verified, "pgp enc verify ({label})");
        assert_eq!(out.view.content.as_ref().unwrap().attachments[0].name, *filename, "pgp enc filename ({label})");

        // 3. S/MIME signed & 4. S/MIME signed + encrypted
        let h_smime = Headers {
            from: Addr { name: display_name.clone(), email: "carol@example.test".into() },
            to: vec![Addr { name: display_name.clone(), email: "carol@example.test".into() }],
            ..h_pgp.clone()
        };
        let raw = build::build(
            &h_smime,
            "S/MIME signed\n",
            std::slice::from_ref(&attachment),
            &Protect {
                sign: Some(Signer::Smime { cert: &cert, pkcs8: &pkcs8 }),
                encrypt: None,
                autocrypt: None,
                now: now(),
            },
        )
        .unwrap();
        assert_whole_message_under_998(&raw);
        let msg = mail_parser::MessageParser::default().parse(&raw).expect("parse smime signed");
        assert_eq!(msg.subject(), Some(subject.as_str()), "smime signed subject ({label})");
        assert_eq!(
            parsed_addrs(msg.from()),
            vec![(display_name.clone(), "carol@example.test".into())],
            "smime signed from ({label})"
        );
        assert!(
            msg.attachments().any(|a| a.attachment_name() == Some(filename.as_str())),
            "smime signed filename ({label})"
        );
        let out = open(&raw, &[cert_row("carol.crt.pem")], &[], None);
        assert_eq!(out.view.signature, SignatureState::Verified, "smime signed verify ({label})");

        let raw = build::build(
            &h_smime,
            "S/MIME encrypted\n",
            std::slice::from_ref(&attachment),
            &Protect {
                sign: Some(Signer::Smime { cert: &cert, pkcs8: &pkcs8 }),
                encrypt: Some(Encrypt::Smime { certs: vec![cert.as_slice()] }),
                autocrypt: None,
                now: now(),
            },
        )
        .unwrap();
        assert_whole_message_under_998(&raw);
        let msg = mail_parser::MessageParser::default().parse(&raw).expect("parse smime encrypted");
        assert_eq!(msg.subject(), Some(subject.as_str()), "smime enc subject ({label})");
        assert_eq!(
            parsed_addrs(msg.from()),
            vec![(display_name.clone(), "carol@example.test".into())],
            "smime enc from ({label})"
        );
        let out = open(&raw, &[cert_row("carol.crt.pem")], std::slice::from_ref(&carol), None);
        assert_eq!(out.view.encryption, EncryptionState::Decrypted, "smime enc decrypt ({label})");
        assert_eq!(out.view.signature, SignatureState::Verified, "smime enc verify ({label})");
        assert_eq!(out.view.content.as_ref().unwrap().attachments[0].name, *filename, "smime enc filename ({label})");
    }

    // Over-long Message-ID is replaced rather than cut; all-over-long In-Reply-To/References are omitted cleanly.
    let h_bad_ids = Headers {
        from: Addr { name: "Alice".into(), email: "alice@example.test".into() },
        to: vec![Addr { name: "Bob".into(), email: "bob@example.test".into() }],
        cc: vec![],
        subject: "Plain subject".into(),
        date: 1_767_323_045,
        message_id: format!("{}@example.test", "m".repeat(1_000)),
        in_reply_to: vec![overlong_ref.clone()],
        references: vec![overlong_ref],
    };
    let raw = build::build(
        &h_bad_ids,
        "Body\n",
        &[],
        &Protect { sign: pgp_sign(&alice), encrypt: None, autocrypt: None, now: now() },
    )
    .unwrap();
    assert_whole_message_under_998(&raw);
    let msg = mail_parser::MessageParser::default().parse(&raw).unwrap();
    assert!(msg.message_id().is_some_and(|id| id.ends_with("@example.test") && id.len() < 100));
    assert!(msg.in_reply_to().is_empty());
    assert!(msg.references().is_empty());
}
