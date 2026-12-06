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
        assert_eq!(hex(apdu), hex(&want), "a command differs from the recording");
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
    let session = Session::open(&t, Zeroizing::new("123456".into())).unwrap();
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
    assert_eq!(verify_pin(&t, Slot::Decrypt, "123456"), Err(CardFail::WrongPin { left: Some(2) }));
    let t = Replay::script(&[("0020008206313233343536", "6983")]);
    assert_eq!(verify_pin(&t, Slot::Decrypt, "123456"), Err(CardFail::Blocked));
    let t = Replay::script(&[("00A4040006D27600012401", "6A82")]);
    assert_eq!(select(&t), Err(CardFail::NotOpenPgp));
    // A PIN under six digits never reaches the card.
    let t = Replay::script(&[]);
    assert_eq!(verify_pin(&t, Slot::Sign, "123"), Err(CardFail::WrongPin { left: None }));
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
