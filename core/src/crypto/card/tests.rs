//! The card protocol against transcripts recorded from SmartPGP on jCardSim (`kweb card ... ` with
//! `KWEB_CARD_RECORD`, keys made by GnuPG and imported with `kweb card import`), and against made-up answers for
//! the cases a transcript did not show.

use std::{cell::RefCell, collections::VecDeque};

use zeroize::Zeroizing;

use super::*;
use crate::crypto::openpgp;

fn fx(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/card/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|_| panic!("missing fixture {path}"))
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

/// Answers each command with the next recorded answer, and checks the command is the recorded one.
struct Replay {
    steps: RefCell<VecDeque<(Vec<u8>, Vec<u8>)>>,
}

impl Replay {
    fn from(transcript: &[u8]) -> Replay {
        let text = String::from_utf8_lossy(transcript);
        let mut lines = text.lines();
        let mut steps = VecDeque::new();
        while let (Some(c), Some(a)) = (lines.next(), lines.next()) {
            steps.push_back((unhex(c.trim_start_matches("> ")), unhex(a.trim_start_matches("< "))));
        }
        Replay { steps: RefCell::new(steps) }
    }

    fn script(steps: &[(&str, &str)]) -> Replay {
        Replay { steps: RefCell::new(steps.iter().map(|(c, a)| (unhex(c), unhex(a))).collect()) }
    }

    fn done(&self) -> bool {
        self.steps.borrow().is_empty()
    }
}

impl Transport for Replay {
    fn transmit(&self, apdu: &[u8]) -> Result<Vec<u8>, CardFail> {
        let (want, answer) = self.steps.borrow_mut().pop_front().expect("more commands than recorded");
        // A recorded VERIFY keeps only its header (the PIN is not written down).
        let got = if want.len() == 5 && want[1] == 0x20 { &apdu[..5.min(apdu.len())] } else { apdu };
        assert_eq!(hex(got), hex(&want), "a command differs from the recording");
        Ok(answer)
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

#[test]
fn the_card_data_and_a_long_public_key_are_read_through_get_response() {
    let t = Replay::from(&fx("rsa-info.transcript"));
    let info = read_info(&t).unwrap();
    assert_eq!(info.ident, "AFAF:00000001");
    assert_eq!(hex(&info.sign_fpr.unwrap()), "E569A153BD921035EA1925EFD85D31F71B48A394");
    assert_eq!(hex(&info.decrypt_fpr.unwrap()), "2757483E9DB4EC9918E67544194966017D354066");
    // 270 bytes: 256 in the first answer (61 0E), 14 more through GET RESPONSE.
    let CardPublic::Rsa { n, e } = public_key(&t, Slot::Sign).unwrap() else { panic!("not RSA") };
    assert_eq!((n.len(), e), (256, vec![1, 0, 1]));
    assert!(t.done());
}

fn decrypt_with(transcript: &str, public: &str, message: &str, expect: &str) {
    let t = Replay::from(&fx(transcript));
    let session = Session::open(&t, Zeroizing::new("123456".into()), false).unwrap();
    let keys = SessionKeys { session: &session, failure: Default::default() };
    let key = openpgp::parse_public(&fx(public)).unwrap().remove(0);
    let done =
        openpgp::decrypt_with_card(&fx(message), &keys, std::slice::from_ref(&key), std::slice::from_ref(&key), 0)
            .unwrap();
    assert_eq!(String::from_utf8_lossy(&done.plaintext).trim(), expect);
    assert!(t.done());
}

#[test]
fn a_gnupg_message_for_an_rsa_card_key_opens_with_a_chained_decipher() {
    // The 257-byte cryptogram goes in two pieces (CLA 10, then 00).
    decrypt_with("rsa-decrypt.transcript", "rsa.pub.asc", "rsa.msg.asc", "hello from gpg to the card");
}

#[test]
fn a_gnupg_message_for_a_p256_card_key_opens_through_ecdh() {
    decrypt_with("ec-decrypt.transcript", "ec.pub.asc", "ec.msg.asc", "hello P-256 card");
}

#[test]
fn a_gnupg_message_for_a_curve25519_card_key_opens_through_x25519() {
    // Recorded on Nitrokey's opcard-rs (a virtual card through vpcd), keys made on the card.
    decrypt_with("x25519-decrypt.transcript", "x25519.pub.asc", "x25519.msg.asc", "hello X25519 card");
}

#[test]
fn short_and_chained_commands_are_encoded_as_the_specification_says() {
    let c = Command::new(0xCA, 0x00, 0x6E, &[], true).encode();
    assert_eq!(hex(&c[0]), "00CA006E00");
    let c = Command::new(0x20, 0x00, 0x82, b"123456", false).encode();
    assert_eq!(hex(&c[0]), "0020008206313233343536");
    let data = vec![0xAB; 300];
    let c = Command::new(0x2A, 0x80, 0x86, &data, true).encode();
    assert_eq!(c.len(), 2);
    assert_eq!(hex(&c[0][..5]), "102A8086FF");
    assert_eq!(c[0].len(), 5 + 255);
    assert_eq!(hex(&c[1][..5]), "002A80862D");
    assert_eq!(c[1].len(), 5 + 45 + 1);
    assert_eq!(*c[1].last().unwrap(), 0x00);
}

#[test]
fn a_wrong_length_answer_is_asked_again_and_errors_say_what_happened() {
    let t = Replay::script(&[("00CA006E00", "6C05"), ("00CA006E05", "01020304059000")]);
    let (data, sw) = exchange(&t, &Command::new(0xCA, 0x00, 0x6E, &[], true)).unwrap();
    assert_eq!((data.to_vec(), sw), (vec![1, 2, 3, 4, 5], 0x9000));
    let t = Replay::script(&[("0020008206313233343536", "63C2")]);
    assert_eq!(verify_pin(&t, Slot::Decrypt, "123456", &Kdf::None), Err(CardFail::WrongPin { left: Some(2) }));
    let t = Replay::script(&[("0020008206313233343536", "6983")]);
    assert_eq!(verify_pin(&t, Slot::Decrypt, "123456", &Kdf::None), Err(CardFail::Blocked));
    let t = Replay::script(&[("00A4040006D27600012401", "6A82")]);
    assert_eq!(select(&t), Err(CardFail::NotOpenPgp));
    // A PIN under six digits never reaches the card.
    let t = Replay::script(&[]);
    assert_eq!(verify_pin(&t, Slot::Sign, "123", &Kdf::None), Err(CardFail::WrongPin { left: None }));
}

#[test]
fn the_pin_and_card_data_never_appear_in_error_texts() {
    for f in [
        CardFail::Transport("x".into()),
        CardFail::WrongPin { left: Some(1) },
        CardFail::Blocked,
        CardFail::NotThisCard,
        CardFail::Status(0x6A80),
        CardFail::Bad,
    ] {
        assert!(!f.text().contains("123456"));
    }
}

#[test]
fn tlv_reads_nested_and_long_forms() {
    let data = unhex("6E0B4F02D2767305C503010203");
    assert_eq!(find(&data, 0x4F), Some(&[0xD2, 0x76][..]));
    assert_eq!(find(&data, 0xC5), Some(&[1, 2, 3][..]));
    let long = tlv(&[0x7F, 0x49], &[0u8; 300]);
    assert_eq!(&long[..5], &[0x7F, 0x49, 0x82, 0x01, 0x2C]);
    assert_eq!(find(&long, 0x7F49).map(<[u8]>::len), Some(300));
}

/// The application data of a card with this serial, signing fingerprint and PW1 tries (DO C4 byte 4).
fn app_data(sign_fpr: &[u8; 20], tries: u8) -> String {
    let aid = "D276000124010304AFAF000000010000";
    let c4 = format!("C407017F7F7F{tries:02X}0003");
    let c5 = format!("C53C{}{}", hex(sign_fpr), "00".repeat(40));
    let inner = format!("{c4}{c5}");
    let s73 = format!("73{:02X}{inner}", inner.len() / 2);
    let body = format!("4F10{aid}{s73}");
    format!("6E81{:02X}{body}9000", body.len() / 2)
}

fn opening(sign_fpr: &[u8; 20], tries: u8) -> Vec<(String, String)> {
    vec![
        ("00A4040006D27600012401".into(), "9000".into()),
        ("00CA006E00".into(), app_data(sign_fpr, tries)),
        ("00CAF900".into(), "".into()),
    ]
}

fn script_owned(steps: Vec<(String, String)>) -> Replay {
    Replay { steps: RefCell::new(steps.into_iter().map(|(c, a)| (unhex(&c), unhex(&a))).collect()) }
}

fn with_kdf_absent(mut steps: Vec<(String, String)>) -> Vec<(String, String)> {
    // GET DATA F9 on a card without a KDF-DO.
    steps[2] = ("00CA00F900".into(), "6A88".into());
    steps
}

#[test]
fn with_one_try_left_no_pin_is_sent_without_the_users_yes_and_none_at_all_when_blocked() {
    let fpr = [0x11; 20];
    let t = script_owned(with_kdf_absent(opening(&fpr, 1)));
    let s = Session::open(&t, Zeroizing::new("123456".into()), false).unwrap();
    assert_eq!(s.sign(&[0; 32]).unwrap_err(), CardFail::LastTry);
    assert!(t.done());
    let t = script_owned(with_kdf_absent(opening(&fpr, 0)));
    let s = Session::open(&t, Zeroizing::new("123456".into()), true).unwrap();
    assert_eq!(s.sign(&[0; 32]).unwrap_err(), CardFail::Blocked);
    assert!(t.done());
}

#[test]
fn a_wrong_pin_is_sent_once_and_never_again_in_the_same_session() {
    let fpr = [0x11; 20];
    let mut steps = with_kdf_absent(opening(&fpr, 3));
    steps.push(("0020008106".into(), "63C2".into()));
    let t = script_owned(steps);
    let s = Session::open(&t, Zeroizing::new("123456".into()), false).unwrap();
    assert_eq!(s.sign(&[0; 32]).unwrap_err(), CardFail::WrongPin { left: Some(2) });
    // No second VERIFY: the script has no more steps and would panic.
    assert_eq!(s.sign(&[0; 32]).unwrap_err(), CardFail::WrongPin { left: None });
    assert!(t.done());
}

#[test]
fn pin_words_belong_to_verify_only_and_63c0_means_blocked() {
    let t = Replay::script(&[("0020008206313233343536", "63C0")]);
    assert_eq!(verify_pin(&t, Slot::Decrypt, "123456", &Kdf::None), Err(CardFail::Blocked));
    // 6982 on PSO is "security status not satisfied", not a wrong PIN.
    let t = Replay::script(&[("002A9E9A010100", "6982")]);
    let r = sign(&t, &[1]);
    assert_eq!(r.unwrap_err(), CardFail::Status(0x6982));
}

#[test]
fn an_answer_longer_than_a_short_apdu_allows_is_refused() {
    let long = format!("{}9000", "00".repeat(300));
    let t = Replay::script(&[("00CA006E00", &long)]);
    assert_eq!(exchange(&t, &Command::new(0xCA, 0x00, 0x6E, &[], true)).unwrap_err(), CardFail::Bad);
}

#[test]
fn tlv_search_stops_at_depth_eight() {
    // 12 nested constructed tags (0x73) around a C5.
    let mut v = unhex("C50101");
    for _ in 0..12 {
        v = tlv(&[0x73], &v);
    }
    assert_eq!(find(&v, 0xC5), None);
    let mut v = unhex("C50101");
    for _ in 0..4 {
        v = tlv(&[0x73], &v);
    }
    assert_eq!(find(&v, 0xC5), Some(&[1u8][..]));
}

#[test]
fn the_kdf_do_is_read_and_the_pin_derived_as_rfc4880_iterated_salted_s2k() {
    use ::pgp::{crypto::hash::HashAlgorithm, types::StringToKey};
    // Coded count 0x60 = 65536 bytes; RFC 4880 3.7.1.3.
    let salt = [1u8, 2, 3, 4, 5, 6, 7, 8];
    let mut f9 = unhex("810103820108830400010000");
    f9.extend(tlv(&[0x84], &salt));
    let kdf = parse_kdf(&f9);
    assert_eq!(kdf, Kdf::Iterated { sha512: false, count: 65536, salt: salt.to_vec() });
    let ours = pin_bytes(&kdf, "123456").unwrap();
    let s2k = StringToKey::IteratedAndSalted { hash_alg: HashAlgorithm::Sha256, salt, count: 0x60 };
    let theirs = s2k.derive_key(b"123456", 32).unwrap();
    assert_eq!(ours.as_slice(), theirs.as_ref());
    // A KDF this app does not know: the PIN is never sent.
    assert_eq!(parse_kdf(&unhex("810109")), Kdf::Unknown);
    assert!(matches!(pin_bytes(&Kdf::Unknown, "123456"), Err(CardFail::Unsupported(_))));
    assert_eq!(parse_kdf(&unhex("810100")), Kdf::None);
}

#[test]
fn a_card_signature_that_does_not_verify_with_the_keyring_key_is_never_used() {
    use ::pgp::{
        crypto::hash::HashAlgorithm,
        types::{KeyDetails, Password, SigningKey},
    };
    let key = openpgp::parse_public(&fx("rsa.pub.asc")).unwrap().remove(0);
    let mut fpr = [0u8; 20];
    fpr.copy_from_slice(key.primary_key.fingerprint().as_bytes());
    let mut steps = with_kdf_absent(opening(&fpr, 3));
    steps.push(("0020008106".into(), "9000".into()));
    let t = RecordedSign { inner: script_owned(steps) };
    let session = Session::open(&t, Zeroizing::new("123456".into()), false).unwrap();
    let comp = super::pgp::signing_component(&key, &fpr, 0).expect("the primary key may sign");
    let r = super::pgp::SessionRef { session: &session, failure: Default::default() };
    let signer = super::pgp::CardSigner { comp, session: &r };
    let digest = [7u8; 32];
    assert!(signer.sign(&Password::empty(), HashAlgorithm::Sha256, &digest).is_err());
    assert_eq!(r.failure.borrow().clone(), Some(CardFail::NotThisCard));
}

/// The replay, plus a PSO:CDS that answers with 256 bytes that are not a signature of the key.
struct RecordedSign {
    inner: Replay,
}

impl Transport for RecordedSign {
    fn transmit(&self, apdu: &[u8]) -> Result<Vec<u8>, CardFail> {
        if apdu.get(1) == Some(&0x2A) && apdu.get(2) == Some(&0x9E) {
            let mut out = vec![0x5A; 256];
            out.extend_from_slice(&[0x90, 0x00]);
            return Ok(out);
        }
        self.inner.transmit(apdu)
    }
}

#[test]
fn a_kdf_do_that_cannot_be_read_is_unknown_and_an_empty_one_is_none() {
    assert_eq!(parse_kdf(&[]), Kdf::None);
    assert_eq!(parse_kdf(&unhex("0000")), Kdf::None);
    assert_eq!(parse_kdf(&unhex("820108")), Kdf::Unknown);
}

#[test]
fn a_card_that_does_not_say_its_tries_needs_the_users_yes_too() {
    // Application data without the PW status bytes (no C4).
    let aid = "D276000124010304AFAF000000010000";
    let c5 = format!("C53C{}", "11".repeat(20) + &"00".repeat(40));
    let s73 = format!("73{:02X}{c5}", c5.len() / 2);
    let body = format!("4F10{aid}{s73}");
    let t = script_owned(vec![
        ("00A4040006D27600012401".into(), "9000".into()),
        ("00CA006E00".into(), format!("6E{:02X}{body}9000", body.len() / 2)),
        ("00CA00F900".into(), "6A88".into()),
    ]);
    let s = Session::open(&t, Zeroizing::new("123456".into()), false).unwrap();
    assert_eq!(s.info.pin_tries, None);
    assert_eq!(s.sign(&[0; 32]).unwrap_err(), CardFail::LastTry);
}
