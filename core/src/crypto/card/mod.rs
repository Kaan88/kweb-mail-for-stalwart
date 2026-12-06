//! M9 stage 5: OpenPGP cards (YubiKey, Nitrokey and the like) over the host's transport.
//!
//! The host only moves bytes: it hands each command APDU to the card (NFC `IsoDep`, USB CCID) and
//! returns the response. Everything else is here: building the commands of the OpenPGP card
//! specification (3.4) that this app needs (SELECT, GET DATA, VERIFY, PSO:DECIPHER, PSO:COMPUTE
//! DIGITAL SIGNATURE, reading a public key), reading their answers, and turning a card's answer
//! into an OpenPGP session key or signature (`pgp.rs`).
//!
//! The PIN is held in a `Zeroizing` string for one call, sent only in the VERIFY command, and never
//! put in an error, a log or the store. No command here changes the card (no key generation, no
//! PIN change, no reset); a test-only key import lives in the tests.

pub mod pgp;
/// The simulator over TCP: only for the CLI's developer tools (feature `dev-card`) and the tests.
#[cfg(any(test, feature = "dev-card"))]
pub mod tcp;

use zeroize::Zeroizing;

/// The OpenPGP application's AID prefix (RID and PIX application part).
pub const OPENPGP_AID: [u8; 6] = [0xD2, 0x76, 0x00, 0x01, 0x24, 0x01];

/// Why a card call failed. The texts never hold card data or the PIN.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardFail {
    /// The host could not reach the card (it was taken away, the reader failed).
    Transport(String),
    /// There is no OpenPGP application on it.
    NotOpenPgp,
    /// The PIN was wrong; `left` tries remain when the card says.
    WrongPin { left: Option<u8> },
    /// The PIN is blocked (no tries left).
    Blocked,
    /// One try is left and the user has not confirmed using it: no VERIFY was sent.
    LastTry,
    /// The card holds no key for this, or a different one than the keyring says.
    NotThisCard,
    /// A kind of key the app cannot use with a card.
    Unsupported(String),
    /// The card refused with this status word.
    Status(u16),
    /// The card's answer could not be read.
    Bad,
}

impl CardFail {
    /// The plain text shown to the user.
    pub fn text(&self) -> String {
        match self {
            CardFail::Transport(_) => {
                "The connection to the security key was lost. Hold it still and try again.".into()
            }
            CardFail::NotOpenPgp => "This security key has no OpenPGP keys.".into(),
            CardFail::WrongPin { left: Some(n) } => format!("Wrong PIN. {n} tries left before the key locks."),
            CardFail::WrongPin { left: None } => "Wrong PIN.".into(),
            CardFail::Blocked => {
                "The PIN of this security key is blocked. Unblock it with its admin PIN on a computer.".into()
            }
            CardFail::LastTry => "Only one PIN try is left. If it is wrong, the security key locks.".into(),
            CardFail::NotThisCard => "This security key does not hold the key this message needs.".into(),
            CardFail::Unsupported(why) => format!("This security key cannot be used here: {why}."),
            CardFail::Status(sw) => format!("The security key refused (status {sw:04X})."),
            CardFail::Bad => "The security key's answer could not be read.".into(),
        }
    }
}

/// Moves one command APDU to the card and returns the whole response (data and the two status bytes).
pub trait Transport {
    fn transmit(&self, apdu: &[u8]) -> Result<Vec<u8>, CardFail>;
}

// ---- APDUs ---------------------------------------------------------------------------------------

/// A command. Sent as short APDUs; longer data goes in a chain (CLA bit 0x10) and longer answers come
/// back through GET RESPONSE (`61xx`), which every reader and card handles, unlike extended length.
#[derive(Debug, Clone)]
pub struct Command {
    pub cla: u8,
    pub ins: u8,
    pub p1: u8,
    pub p2: u8,
    pub data: Zeroizing<Vec<u8>>,
    /// An answer is expected (Le = 00, up to 256 bytes per piece).
    pub expect: bool,
}

impl Command {
    pub fn new(ins: u8, p1: u8, p2: u8, data: &[u8], expect: bool) -> Command {
        Command { cla: 0x00, ins, p1, p2, data: Zeroizing::new(data.to_vec()), expect }
    }

    /// The short APDUs this command is sent as (more than one when chained).
    pub fn encode(&self) -> Vec<Zeroizing<Vec<u8>>> {
        let mut out = Vec::new();
        if self.data.is_empty() {
            let mut apdu = vec![self.cla, self.ins, self.p1, self.p2];
            if self.expect {
                apdu.push(0x00);
            }
            out.push(Zeroizing::new(apdu));
            return out;
        }
        let pieces: Vec<&[u8]> = self.data.chunks(255).collect();
        for (i, piece) in pieces.iter().enumerate() {
            let last = i + 1 == pieces.len();
            let mut apdu = Vec::with_capacity(piece.len() + 6);
            apdu.extend_from_slice(&[if last { self.cla } else { self.cla | 0x10 }, self.ins, self.p1, self.p2]);
            apdu.push(piece.len() as u8);
            apdu.extend_from_slice(piece);
            if last && self.expect {
                apdu.push(0x00);
            }
            out.push(Zeroizing::new(apdu));
        }
        out
    }
}

fn split_sw(resp: &[u8]) -> Result<(&[u8], u16), CardFail> {
    if resp.len() < 2 {
        return Err(CardFail::Bad);
    }
    let (data, sw) = resp.split_at(resp.len() - 2);
    Ok((data, u16::from_be_bytes([sw[0], sw[1]])))
}

/// Sends a command and gathers the answer: the chain, `61xx` (GET RESPONSE) and `6Cxx` (wrong Le).
/// Returns the data and the final status word.
pub fn exchange(t: &dyn Transport, cmd: &Command) -> Result<(Zeroizing<Vec<u8>>, u16), CardFail> {
    let apdus = cmd.encode();
    let mut resp = Zeroizing::new(Vec::new());
    for (i, apdu) in apdus.iter().enumerate() {
        resp = Zeroizing::new(t.transmit(apdu)?);
        if i + 1 < apdus.len() {
            let (_, sw) = split_sw(&resp)?;
            if sw != 0x9000 {
                return Ok((Zeroizing::new(Vec::new()), sw));
            }
        }
    }
    let mut data = Zeroizing::new(Vec::new());
    for _ in 0..64 {
        // A short APDU's answer is at most 256 data bytes and the status word.
        if resp.len() > MAX_PIECE {
            return Err(CardFail::Bad);
        }
        let (piece, sw) = split_sw(&resp)?;
        data.extend_from_slice(piece);
        if data.len() > MAX_ANSWER {
            return Err(CardFail::Bad);
        }
        match sw >> 8 {
            0x61 => {
                let le = (sw & 0xFF) as u8;
                resp = Zeroizing::new(t.transmit(&[0x00, 0xC0, 0x00, 0x00, le])?);
            }
            0x6C => {
                // Same command again with the length the card asked for (only for commands without data).
                let mut apdu = vec![cmd.cla, cmd.ins, cmd.p1, cmd.p2];
                apdu.push((sw & 0xFF) as u8);
                data.clear();
                resp = Zeroizing::new(t.transmit(&apdu)?);
            }
            _ => return Ok((data, sw)),
        }
    }
    Err(CardFail::Bad)
}

/// The most one answer APDU may be (256 data bytes and the status word).
const MAX_PIECE: usize = 258;
/// The most a whole answer may be after GET RESPONSE.
const MAX_ANSWER: usize = 8192;

fn ok(t: &dyn Transport, cmd: &Command) -> Result<Zeroizing<Vec<u8>>, CardFail> {
    let (data, sw) = exchange(t, cmd)?;
    match sw {
        0x9000 => Ok(data),
        0x6A88 | 0x6A82 => Err(CardFail::NotThisCard),
        sw => Err(CardFail::Status(sw)),
    }
}

/// What a VERIFY answer means. Only here do 63Cx and 6982 speak about the PIN.
fn verify_status(sw: u16) -> Result<(), CardFail> {
    match sw {
        0x9000 => Ok(()),
        0x63C0 | 0x6983 => Err(CardFail::Blocked),
        sw if sw & 0xFFF0 == 0x63C0 => Err(CardFail::WrongPin { left: Some((sw & 0x0F) as u8) }),
        0x6982 => Err(CardFail::WrongPin { left: None }),
        sw => Err(CardFail::Status(sw)),
    }
}

// ---- BER-TLV -------------------------------------------------------------------------------------

/// One TLV: its tag (as the bytes read, big-endian in a u32) and its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Tlv<'a> {
    pub tag: u32,
    pub value: &'a [u8],
}

impl Tlv<'_> {
    fn constructed(&self) -> bool {
        let mut first = self.tag;
        while first > 0xFF {
            first >>= 8;
        }
        first & 0x20 != 0
    }
}

/// The TLVs at one level of `data`. Stops at the first that cannot be read; padding (00, FF) is skipped.
pub fn tlvs(mut data: &[u8]) -> Vec<Tlv<'_>> {
    let mut out = Vec::new();
    while let Some(&first) = data.first() {
        if first == 0x00 || first == 0xFF {
            data = &data[1..];
            continue;
        }
        let mut tag = u32::from(first);
        let mut i = 1;
        if first & 0x1F == 0x1F {
            loop {
                let Some(&b) = data.get(i) else { return out };
                tag = (tag << 8) | u32::from(b);
                i += 1;
                if b & 0x80 == 0 || i > 3 {
                    break;
                }
            }
        }
        let Some(&l0) = data.get(i) else { return out };
        i += 1;
        let len = match l0 {
            n if n < 0x80 => usize::from(n),
            0x81 => {
                let Some(&n) = data.get(i) else { return out };
                i += 1;
                usize::from(n)
            }
            0x82 => {
                let (Some(&a), Some(&b)) = (data.get(i), data.get(i + 1)) else { return out };
                i += 2;
                usize::from(a) << 8 | usize::from(b)
            }
            _ => return out,
        };
        let Some(value) = data.get(i..i + len) else { return out };
        out.push(Tlv { tag, value });
        data = &data[i + len..];
    }
    out
}

/// The first TLV with `tag`, looked for down to a depth of 8.
pub fn find(data: &[u8], tag: u32) -> Option<&[u8]> {
    find_at(data, tag, 0)
}

fn find_at(data: &[u8], tag: u32, depth: usize) -> Option<&[u8]> {
    if depth > 8 {
        return None;
    }
    for tlv in tlvs(data) {
        if tlv.tag == tag {
            return Some(tlv.value);
        }
        if tlv.constructed() {
            if let Some(v) = find_at(tlv.value, tag, depth + 1) {
                return Some(v);
            }
        }
    }
    None
}

/// A BER length.
pub fn ber_len(n: usize, out: &mut Vec<u8>) {
    match n {
        n if n < 0x80 => out.push(n as u8),
        n if n < 0x100 => out.extend_from_slice(&[0x81, n as u8]),
        n => out.extend_from_slice(&[0x82, (n >> 8) as u8, n as u8]),
    }
}

pub fn tlv(tag: &[u8], value: &[u8]) -> Vec<u8> {
    let mut out = tag.to_vec();
    ber_len(value.len(), &mut out);
    out.extend_from_slice(value);
    out
}

// ---- the OpenPGP application ---------------------------------------------------------------------

/// Which key slot of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Sign,
    Decrypt,
}

impl Slot {
    fn crt(self) -> u8 {
        match self {
            Slot::Sign => 0xB6,
            Slot::Decrypt => 0xB8,
        }
    }
}

/// What a card says about itself. Public data only.
#[derive(Debug, Clone, PartialEq)]
pub struct CardInfo {
    /// The full AID; bytes 10..14 are the serial number.
    pub aid: Vec<u8>,
    /// Manufacturer id and serial, as GnuPG shows them ("0006:12345678").
    pub ident: String,
    pub sign_fpr: Option<[u8; 20]>,
    pub decrypt_fpr: Option<[u8; 20]>,
    /// Algorithm attributes of the two slots (C1, C2).
    pub sign_algo: Vec<u8>,
    pub decrypt_algo: Vec<u8>,
    /// Tries left for PW1 (from the PW status bytes, DO C4), when the card says.
    pub pin_tries: Option<u8>,
    /// How the card wants the PIN derived (KDF-DO F9), if it does.
    pub kdf: Kdf,
}

/// The card's KDF-DO (OpenPGP card 3.4, 4.3.2): the PIN is sent as a hash of itself.
#[derive(Debug, Clone, PartialEq)]
pub enum Kdf {
    /// The PIN is sent as it is.
    None,
    /// Iterated and salted S2K (RFC 4880 3.7.1.3) with this hash, byte count and PW1 salt.
    Iterated { sha512: bool, count: u32, salt: Vec<u8> },
    /// A KDF this app does not do: the PIN is not sent.
    Unknown,
}

/// Reads the KDF-DO; a card without one (or one switched off) sends the PIN as it is.
pub fn parse_kdf(data: &[u8]) -> Kdf {
    let Some(alg) = find(data, 0x81) else {
        // An empty DO is no KDF; one that says something this code cannot read is not guessed at.
        return if data.iter().all(|b| *b == 0) { Kdf::None } else { Kdf::Unknown };
    };
    match alg {
        [0x00] => Kdf::None,
        [0x03] => {
            let sha512 = match find(data, 0x82) {
                Some([0x08]) => false,
                Some([0x0A]) => true,
                _ => return Kdf::Unknown,
            };
            let count = match find(data, 0x83) {
                Some(c) if c.len() == 4 => u32::from_be_bytes([c[0], c[1], c[2], c[3]]),
                _ => return Kdf::Unknown,
            };
            match find(data, 0x84) {
                Some(salt) if (1..=64).contains(&salt.len()) && count > 0 && count <= 1 << 26 => {
                    Kdf::Iterated { sha512, count, salt: salt.to_vec() }
                }
                _ => Kdf::Unknown,
            }
        }
        _ => Kdf::Unknown,
    }
}

/// The bytes VERIFY carries for `pin` under `kdf`.
pub fn pin_bytes(kdf: &Kdf, pin: &str) -> Result<Zeroizing<Vec<u8>>, CardFail> {
    use sha2::Digest;
    match kdf {
        Kdf::None => Ok(Zeroizing::new(pin.as_bytes().to_vec())),
        Kdf::Unknown => Err(CardFail::Unsupported("a PIN derivation this app does not know".into())),
        Kdf::Iterated { sha512, count, salt } => {
            let mut unit = Zeroizing::new(salt.clone());
            unit.extend_from_slice(pin.as_bytes());
            // At least one whole salt-and-PIN, as RFC 4880 says.
            let total = (*count as usize).max(unit.len());
            let feed = |mut h: Box<dyn sha2::digest::DynDigest>| {
                let mut left = total;
                while left > 0 {
                    let n = left.min(unit.len());
                    h.update(&unit[..n]);
                    left -= n;
                }
                let mut out = Zeroizing::new(vec![0u8; h.output_size()]);
                // Into the wiped buffer directly: no copy of the derived PIN is left behind.
                let _ = h.finalize_into_reset(&mut out);
                out
            };
            Ok(if *sha512 { feed(Box::new(sha2::Sha512::new())) } else { feed(Box::new(sha2::Sha256::new())) })
        }
    }
}

fn fpr(bytes: Option<&[u8]>) -> Option<[u8; 20]> {
    let b: [u8; 20] = bytes?.try_into().ok()?;
    (b != [0; 20]).then_some(b)
}

pub fn select(t: &dyn Transport) -> Result<(), CardFail> {
    match ok(t, &Command::new(0xA4, 0x04, 0x00, &OPENPGP_AID, false)) {
        Ok(_) => Ok(()),
        Err(CardFail::NotThisCard) | Err(CardFail::Status(_)) => Err(CardFail::NotOpenPgp),
        Err(e) => Err(e),
    }
}

/// Selects the application and reads its public data.
pub fn read_info(t: &dyn Transport) -> Result<CardInfo, CardFail> {
    select(t)?;
    let data = ok(t, &Command::new(0xCA, 0x00, 0x6E, &[], true))?;
    let aid = find(&data, 0x4F).ok_or(CardFail::Bad)?.to_vec();
    if aid.len() < 14 || aid[..6] != OPENPGP_AID {
        return Err(CardFail::NotOpenPgp);
    }
    let fprs = find(&data, 0xC5).unwrap_or(&[]);
    let pin_tries = find(&data, 0xC4).and_then(|c| c.get(4)).copied();
    // The KDF-DO is read on its own; a card without it answers with an error.
    let kdf = match exchange(t, &Command::new(0xCA, 0x00, 0xF9, &[], true))? {
        (d, 0x9000) => parse_kdf(&d),
        _ => Kdf::None,
    };
    let ident = format!("{:02X}{:02X}:{:02X}{:02X}{:02X}{:02X}", aid[8], aid[9], aid[10], aid[11], aid[12], aid[13]);
    Ok(CardInfo {
        ident,
        sign_fpr: fpr(fprs.get(0..20)),
        decrypt_fpr: fpr(fprs.get(20..40)),
        sign_algo: find(&data, 0xC1).unwrap_or(&[]).to_vec(),
        decrypt_algo: find(&data, 0xC2).unwrap_or(&[]).to_vec(),
        pin_tries,
        kdf,
        aid,
    })
}

/// The public key of a slot, as the card holds it: RSA `(modulus, exponent)` or an EC point.
#[derive(Debug, Clone, PartialEq)]
pub enum CardPublic {
    Rsa { n: Vec<u8>, e: Vec<u8> },
    Ec { point: Vec<u8> },
}

pub fn public_key(t: &dyn Transport, slot: Slot) -> Result<CardPublic, CardFail> {
    let data = ok(t, &Command::new(0x47, 0x81, 0x00, &[slot.crt(), 0x00], true))?;
    let inner = find(&data, 0x7F49).ok_or(CardFail::Bad)?;
    if let Some(point) = find(inner, 0x86) {
        return Ok(CardPublic::Ec { point: point.to_vec() });
    }
    match (find(inner, 0x81), find(inner, 0x82)) {
        (Some(n), Some(e)) => Ok(CardPublic::Rsa { n: n.to_vec(), e: e.to_vec() }),
        _ => Err(CardFail::Bad),
    }
}

/// VERIFY with PW1: `0x81` for signing, `0x82` for decrypting.
pub fn verify_pin(t: &dyn Transport, slot: Slot, pin: &str, kdf: &Kdf) -> Result<(), CardFail> {
    let p2 = match slot {
        Slot::Sign => 0x81,
        Slot::Decrypt => 0x82,
    };
    if pin.len() < 6 || pin.len() > 127 {
        return Err(CardFail::WrongPin { left: None });
    }
    let bytes = pin_bytes(kdf, pin)?;
    let (_, sw) = exchange(t, &Command::new(0x20, 0x00, p2, &bytes, false))?;
    verify_status(sw)
}

/// PSO:DECIPHER with the data the specification asks for (see `pgp.rs`).
pub fn decipher(t: &dyn Transport, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, CardFail> {
    ok(t, &Command::new(0x2A, 0x80, 0x86, data, true))
}

/// PSO:COMPUTE DIGITAL SIGNATURE over a DigestInfo (RSA) or a hash (ECDSA, EdDSA).
pub fn sign(t: &dyn Transport, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, CardFail> {
    ok(t, &Command::new(0x2A, 0x9E, 0x9A, data, true))
}

/// A card presented for one call, with the PIN the user typed. The PIN is sent once per slot, on first use.
pub struct Session<'a> {
    pub transport: &'a dyn Transport,
    pub pin: Zeroizing<String>,
    pub info: CardInfo,
    /// The user agreed to use the last PIN try.
    pub last_try_ok: bool,
    verified: std::cell::Cell<[bool; 2]>,
    /// One wrong PIN ends the session: the same PIN is never sent twice.
    spent: std::cell::Cell<bool>,
}

impl<'a> Session<'a> {
    pub fn open(
        transport: &'a dyn Transport,
        pin: Zeroizing<String>,
        last_try_ok: bool,
    ) -> Result<Session<'a>, CardFail> {
        let info = read_info(transport)?;
        if info.kdf == Kdf::Unknown {
            return Err(CardFail::Unsupported("a PIN derivation this app does not know".into()));
        }
        Ok(Session {
            transport,
            pin,
            info,
            last_try_ok,
            verified: std::cell::Cell::new([false; 2]),
            spent: std::cell::Cell::new(false),
        })
    }

    fn ensure_pin(&self, slot: Slot) -> Result<(), CardFail> {
        let i = usize::from(slot == Slot::Decrypt);
        let mut done = self.verified.get();
        if !done[i] {
            if self.spent.get() {
                return Err(CardFail::WrongPin { left: None });
            }
            match self.info.pin_tries {
                Some(0) => return Err(CardFail::Blocked),
                // One try left, or a card that does not say: the user agrees first.
                Some(1) | None if !self.last_try_ok => return Err(CardFail::LastTry),
                _ => {}
            }
            if let Err(e) = verify_pin(self.transport, slot, &self.pin, &self.info.kdf) {
                self.spent.set(true);
                return Err(e);
            }
            done[i] = true;
            self.verified.set(done);
        }
        Ok(())
    }

    pub fn decipher(&self, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, CardFail> {
        self.ensure_pin(Slot::Decrypt)?;
        decipher(self.transport, data)
    }

    pub fn sign(&self, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, CardFail> {
        self.ensure_pin(Slot::Sign)?;
        sign(self.transport, data)
    }
}

/// What the message analysis needs of a card: the decryption key's fingerprint and PSO:DECIPHER.
/// A failure is kept so the caller can tell the user (wrong PIN, card taken away).
pub trait CardKeys {
    fn decrypt_fingerprint(&self) -> Option<[u8; 20]>;
    fn decipher(&self, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, CardFail>;
    fn fail(&self, why: CardFail);
    fn failed(&self) -> Option<CardFail>;
}

/// A [`Session`] as [`CardKeys`].
pub struct SessionKeys<'a> {
    pub session: &'a Session<'a>,
    pub failure: std::cell::RefCell<Option<CardFail>>,
}

impl CardKeys for SessionKeys<'_> {
    fn decrypt_fingerprint(&self) -> Option<[u8; 20]> {
        self.session.info.decrypt_fpr
    }
    fn decipher(&self, data: &[u8]) -> Result<Zeroizing<Vec<u8>>, CardFail> {
        self.session.decipher(data)
    }
    fn fail(&self, why: CardFail) {
        *self.failure.borrow_mut() = Some(why);
    }
    fn failed(&self) -> Option<CardFail> {
        self.failure.borrow().clone()
    }
}

#[cfg(test)]
mod tests;
