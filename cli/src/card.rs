//! `kweb card ...`: developer tools for OpenPGP cards, against the simulator in `dev/cardsim` (TCP). They exist to
//! prove the core's card path against GnuPG; the app never uses them. The address is `KWEB_CARD` (default
//! 127.0.0.1:35963); the PIN is `KWEB_CARD_PIN` (default 123456), the admin PIN `KWEB_CARD_ADMIN_PIN` (12345678).
//! With `KWEB_CARD_RECORD=<file>` every APDU and answer is written there as hex, for test transcripts.

use kweb_core::crypto::{
    analyze::{self, KeyRow},
    card::{self, pgp::CardSigner, tcp::TcpCard, Command, Session, SessionKeys, Slot, Transport},
    openpgp,
    types::KeyKind,
};
use p256::elliptic_curve::sec1::ToSec1Point;
use pgp::{
    composed::{ArmorOptions, Deserializable, DetachedSignature, SignedPublicKey, SignedSecretKey},
    types::{KeyDetails, KeyVersion, Password, PlainSecretParams, PublicParams},
};
use zeroize::Zeroizing;

pub const USAGE: &str = "kweb card info
kweb card import SECRET-KEY.asc        put a GnuPG key (no passphrase) on the simulated card
kweb card decrypt MESSAGE PUBLIC.asc   open an encrypted message (.eml or armored) with the card
kweb card sign FILE PUBLIC.asc         print an armored detached signature made by the card";

fn env(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

fn connect() -> Result<TcpCard, String> {
    let mut card = TcpCard::connect(&env("KWEB_CARD", "127.0.0.1:35963")).map_err(|e| e.text())?;
    card.reset().map_err(|e| e.text())?;
    if std::env::var("KWEB_CARD_RECORD").is_ok() {
        card.record = Some(Default::default());
    }
    Ok(card)
}

fn save_record(card: &TcpCard) -> Result<(), String> {
    let (Ok(path), Some(rec)) = (std::env::var("KWEB_CARD_RECORD"), &card.record) else { return Ok(()) };
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02X}")).collect::<String>();
    let lines: Vec<String> = rec.lock().unwrap().iter().map(|(c, a)| format!("> {}\n< {}", hex(c), hex(a))).collect();
    std::fs::write(&path, lines.join("\n") + "\n").map_err(|e| e.to_string())
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

fn public(path: &str) -> Result<SignedPublicKey, String> {
    openpgp::parse_public(&read(path)?)?.into_iter().next().ok_or("no key".into())
}

pub fn run(args: &[String]) -> Result<(), String> {
    let arg = |i: usize| args.get(i).map(String::as_str).ok_or_else(|| USAGE.to_string());
    match arg(0)? {
        "info" => {
            let card = connect()?;
            let info = card::read_info(&card).map_err(|e| e.text())?;
            let hex = |f: Option<[u8; 20]>| {
                f.map(|f| f.iter().map(|b| format!("{b:02X}")).collect::<String>()).unwrap_or_else(|| "-".to_string())
            };
            println!("card {}\nsign     {}\ndecrypt  {}", info.ident, hex(info.sign_fpr), hex(info.decrypt_fpr));
            if let Ok(card::CardPublic::Rsa { n, .. }) = card::public_key(&card, Slot::Sign) {
                println!("sign key RSA {} bits", n.len() * 8);
            }
            save_record(&card)
        }
        "import" => import(&read(arg(1)?)?),
        "decrypt" => {
            let card = connect()?;
            let key = public(arg(2)?)?;
            let session = Session::open(
                &card,
                Zeroizing::new(env("KWEB_CARD_PIN", "123456")),
                std::env::var("KWEB_CARD_LAST_TRY").is_ok(),
            )
            .map_err(|e| e.text())?;
            let keys = SessionKeys { session: &session, failure: Default::default() };
            let data = read(arg(1)?)?;
            let rows = [KeyRow {
                id: "pgp:card".into(),
                kind: KeyKind::Pgp,
                label: "card".into(),
                emails: openpgp::info(&key).emails,
                fingerprint: openpgp::info(&key).fingerprint,
                material: openpgp::public_bytes(&key)?,
                unchecked: false,
                on_card: true,
            }];
            let text = if data.starts_with(b"-----BEGIN PGP MESSAGE") {
                let done =
                    openpgp::decrypt_with_card(&data, &keys, std::slice::from_ref(&key), std::slice::from_ref(&key), 0)
                        .map_err(|e| format!("{e:?}"))?;
                String::from_utf8_lossy(&done.plaintext).into_owned()
            } else {
                let seen = |_: &str| None;
                let ctx = analyze::Context {
                    now: 0,
                    keys: &rows,
                    first_seen: &seen,
                    secrets: &[],
                    passphrase: None,
                    anchors: &[],
                    card: Some(&keys),
                };
                let out = analyze::analyze(&data, &ctx);
                if let Some(why) = card::CardKeys::failed(&keys) {
                    return Err(why.text());
                }
                let c = out.view.content.ok_or(format!("not opened: {:?}", out.view.encryption))?;
                c.text.or(c.html).unwrap_or_default()
            };
            save_record(&card)?;
            println!("{text}");
            Ok(())
        }
        "sign" => {
            let card = connect()?;
            let key = public(arg(2)?)?;
            let session = Session::open(
                &card,
                Zeroizing::new(env("KWEB_CARD_PIN", "123456")),
                std::env::var("KWEB_CARD_LAST_TRY").is_ok(),
            )
            .map_err(|e| e.text())?;
            let fpr = session.info.sign_fpr.ok_or("the card has no signing key")?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let comp = card::pgp::signing_component(&key, &fpr, now)
                .ok_or("the card's key is not this one, or may not sign")?;
            let r = card::pgp::SessionRef { session: &session, failure: Default::default() };
            let signer = CardSigner { comp, session: &r };
            let data = read(arg(1)?)?;
            let boxed: Box<&dyn pgp::types::SigningKey> = Box::new(&signer);
            let sig = DetachedSignature::sign_binary_data(
                &mut kweb_core::crypto::build::SysRng,
                &boxed,
                &Password::empty(),
                pgp::types::SigningKey::hash_alg(&signer),
                &data[..],
            )
            .map_err(|_| r.failure.borrow().clone().map(|f| f.text()).unwrap_or("signing failed".into()))?;
            save_record(&card)?;
            print!("{}", sig.to_armored_string(ArmorOptions::default()).map_err(|e| e.to_string())?);
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// The MPIs at the start of serialized secret parameters.
fn mpis(mut b: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    while b.len() >= 2 {
        let bits = usize::from(u16::from_be_bytes([b[0], b[1]]));
        let len = bits.div_ceil(8);
        if b.len() < 2 + len || len == 0 {
            break;
        }
        out.push(b[2..2 + len].to_vec());
        b = &b[2 + len..];
    }
    out
}

fn pad(v: &[u8], n: usize) -> Vec<u8> {
    let mut out = vec![0u8; n.saturating_sub(v.len())];
    out.extend_from_slice(v);
    out
}

const P256: [u8; 8] = [0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];

fn ok(card: &dyn Transport, cmd: Command) -> Result<(), String> {
    let (_, sw) = card::exchange(card, &cmd).map_err(|e| e.text())?;
    if sw != 0x9000 {
        return Err(format!("card refused {:02X}: {sw:04X}", cmd.ins));
    }
    Ok(())
}

/// Writes one component's private key into a slot, with its attributes, fingerprint and time.
fn put_key(
    card: &dyn Transport,
    slot: Slot,
    public: &PublicParams,
    secret: &PlainSecretParams,
    fpr: &[u8],
    created: u32,
) -> Result<(), String> {
    let mut raw = Vec::new();
    secret.to_writer(&mut raw, KeyVersion::V4).map_err(|e| e.to_string())?;
    let parts = mpis(&raw);
    let (crt, attr_tag, fpr_tag, time_tag) = match slot {
        Slot::Sign => (0xB6u8, 0xC1u8, 0xC7u8, 0xCEu8),
        Slot::Decrypt => (0xB8, 0xC2, 0xC8, 0xCF),
    };
    let (attrs, template, values) = match public {
        PublicParams::RSA(p) => {
            // Import format 03 (CRT with modulus), the one SmartPGP and most cards take.
            use rsa::{traits::PrivateKeyParts, traits::PublicKeyParts, BoxedUint, PrivateKey};
            let big = |v: &[u8]| -> Result<BoxedUint, String> {
                let bits = u32::try_from(v.len() * 8).map_err(|e| e.to_string())?;
                BoxedUint::from_be_slice(v, bits).map_err(|e| e.to_string())
            };
            let key = PrivateKey::from_components(
                p.key.n().clone().get(),
                p.key.e().clone(),
                big(&parts[0])?,
                vec![big(&parts[1])?, big(&parts[2])?],
            )
            .map_err(|e| e.to_string())?;
            let size = p.key.size();
            let half = size / 2;
            let primes = key.primes();
            let qinv = key.qinv().ok_or("no CRT coefficient")?.retrieve();
            let fields: Vec<(u8, Vec<u8>)> = vec![
                (0x91, pad(&p.key.e_bytes(), 3)),
                (0x92, pad(&primes[0].to_be_bytes_trimmed_vartime(), half)),
                (0x93, pad(&primes[1].to_be_bytes_trimmed_vartime(), half)),
                (0x94, pad(&qinv.to_be_bytes_trimmed_vartime(), half)),
                (0x95, pad(&key.dp().ok_or("no dp")?.to_be_bytes_trimmed_vartime(), half)),
                (0x96, pad(&key.dq().ok_or("no dq")?.to_be_bytes_trimmed_vartime(), half)),
                (0x97, pad(&p.key.n_bytes(), size)),
            ];
            let mut t = Vec::new();
            let mut v = Vec::new();
            for (tag, value) in fields {
                t.push(tag);
                card::ber_len(value.len(), &mut t);
                v.extend_from_slice(&value);
            }
            let bits = (size * 8) as u16;
            (vec![0x01, (bits >> 8) as u8, bits as u8, 0x00, 0x11, 0x03], t, v)
        }
        PublicParams::ECDSA(_) | PublicParams::ECDH(_) => {
            let first = if matches!(public, PublicParams::ECDSA(_)) { 0x13 } else { 0x12 };
            let d = pad(&parts[0], 32);
            let point: Vec<u8> = match public {
                PublicParams::ECDSA(pgp::types::EcdsaPublicParams::P256 { key }) => {
                    key.to_sec1_point(false).as_bytes().to_vec()
                }
                PublicParams::ECDH(pgp::types::EcdhPublicParams {
                    curve_params: pgp::types::EcdhPublicParamsCurve::P256 { p },
                    ..
                }) => p.to_sec1_point(false).as_bytes().to_vec(),
                _ => return Err("only P-256 among the curves".into()),
            };
            let t = vec![0x92, d.len() as u8, 0x99, point.len() as u8];
            ([vec![first], P256.to_vec()].concat(), t, [d, point].concat())
        }
        _ => return Err("only RSA and P-256 keys go on the simulated card".into()),
    };
    ok(card, Command::new(0xDA, 0x00, attr_tag, &attrs, false))?;
    let mut inner = vec![crt, 0x00];
    inner.extend(card::tlv(&[0x7F, 0x48], &template));
    inner.extend(card::tlv(&[0x5F, 0x48], &values));
    let data = card::tlv(&[0x4D], &inner);
    ok(card, Command::new(0xDB, 0x3F, 0xFF, &data, false))?;
    ok(card, Command::new(0xDA, 0x00, fpr_tag, fpr, false))?;
    ok(card, Command::new(0xDA, 0x00, time_tag, &created.to_be_bytes(), false))
}

fn import(data: &[u8]) -> Result<(), String> {
    let key = if data.starts_with(b"-----") {
        SignedSecretKey::from_armor_single(std::io::Cursor::new(data)).map_err(|e| e.to_string())?.0
    } else {
        SignedSecretKey::from_bytes(std::io::Cursor::new(data)).map_err(|e| e.to_string())?
    };
    let card = connect()?;
    card::select(&card).map_err(|e| e.text())?;
    ok(&card, Command::new(0x20, 0x00, 0x83, env("KWEB_CARD_ADMIN_PIN", "12345678").as_bytes(), false))?;
    let pw = Password::empty();
    let p = &key.primary_key;
    p.unlock(&pw, |public, secret| {
        put_key(&card, Slot::Sign, public, secret, p.fingerprint().as_bytes(), p.created_at().as_secs())
            .map_err(|e| pgp::errors::Error::Message { message: e, backtrace: None })
    })
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    let sub = key
        .secret_subkeys
        .iter()
        .find(|s| matches!(s.key.public_params(), PublicParams::RSA(_) | PublicParams::ECDH(_)))
        .ok_or("the key has no encryption subkey")?;
    sub.key
        .unlock(&pw, |public, secret| {
            put_key(
                &card,
                Slot::Decrypt,
                public,
                secret,
                sub.key.fingerprint().as_bytes(),
                sub.key.created_at().as_secs(),
            )
            .map_err(|e| pgp::errors::Error::Message { message: e, backtrace: None })
        })
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let info = card::read_info(&card).map_err(|e| e.text())?;
    save_record(&card)?;
    println!("on card {}: sign and decrypt keys written", info.ident);
    Ok(())
}
