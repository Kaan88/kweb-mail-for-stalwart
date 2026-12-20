//! The card's answers as OpenPGP: a session key from PSO:DECIPHER, a signature from PSO:CDS.
//!
//! The keyring supplies the public key (with its user ids and bindings); the card only holds the
//! private part. A keyring key is "on a card" when one of its components has the fingerprint the card
//! reports for a slot.

use pgp::{
    composed::{Esk, PlainSessionKey, SignedPublicKey},
    crypto::{hash::HashAlgorithm, public_key::PublicKeyAlgorithm, sym::SymmetricKeyAlgorithm},
    packet::{PublicKey, PublicKeyEncryptedSessionKey, PublicSubkey},
    types::{
        EcdhPublicParamsCurve, Fingerprint, KeyDetails, KeyId, KeyVersion, Mpi, Password, PkeskBytes, PkeskVersion,
        PublicParams, SignatureBytes, SigningKey, Timestamp,
    },
};
use zeroize::Zeroizing;

use super::{tlv, CardFail, CardKeys, Session};

/// One component (primary key or subkey) of a keyring key.
#[derive(Debug, Clone)]
pub enum Component {
    Primary(PublicKey),
    Sub(PublicSubkey),
}

macro_rules! each {
    ($self:ident, $k:ident => $e:expr) => {
        match $self {
            Component::Primary($k) => $e,
            Component::Sub($k) => $e,
        }
    };
}

impl KeyDetails for Component {
    fn version(&self) -> KeyVersion {
        each!(self, k => k.version())
    }
    fn legacy_key_id(&self) -> KeyId {
        each!(self, k => k.legacy_key_id())
    }
    fn fingerprint(&self) -> Fingerprint {
        each!(self, k => k.fingerprint())
    }
    fn algorithm(&self) -> PublicKeyAlgorithm {
        each!(self, k => k.algorithm())
    }
    fn created_at(&self) -> Timestamp {
        each!(self, k => k.created_at())
    }
    fn legacy_v3_expiration_days(&self) -> Option<u16> {
        each!(self, k => k.legacy_v3_expiration_days())
    }
    fn public_params(&self) -> &PublicParams {
        each!(self, k => k.public_params())
    }
}

/// The component of a keyring key with this fingerprint, and the key's index.
pub fn component(keys: &[SignedPublicKey], fpr: &[u8; 20]) -> Option<(usize, Component)> {
    for (i, key) in keys.iter().enumerate() {
        if key.primary_key.fingerprint().as_bytes() == fpr {
            return Some((i, Component::Primary(key.primary_key.clone())));
        }
        for sub in &key.public_subkeys {
            if sub.key.fingerprint().as_bytes() == fpr {
                return Some((i, Component::Sub(sub.key.clone())));
            }
        }
    }
    None
}

fn checksum_ok(key: &[u8], sum: &[u8]) -> bool {
    let s: u16 = key.iter().fold(0u16, |a, b| a.wrapping_add(u16::from(*b)));
    sum == s.to_be_bytes()
}

/// `sym_alg || key || checksum` (v3) or `key || checksum` (v6) into a session key.
fn session_key(plain: &[u8], v6: bool) -> Result<PlainSessionKey, CardFail> {
    if v6 {
        let (key, sum) = plain.split_last_chunk::<2>().ok_or(CardFail::Bad)?;
        if !checksum_ok(key, sum) {
            return Err(CardFail::Bad);
        }
        return Ok(PlainSessionKey::V6 { key: key.into() });
    }
    let (&alg, rest) = plain.split_first().ok_or(CardFail::Bad)?;
    let sym_alg = SymmetricKeyAlgorithm::from(alg);
    if sym_alg == SymmetricKeyAlgorithm::Plaintext || rest.len() != sym_alg.key_size() + 2 {
        return Err(CardFail::Bad);
    }
    let (key, sum) = rest.split_last_chunk::<2>().ok_or(CardFail::Bad)?;
    if !checksum_ok(key, sum) {
        return Err(CardFail::Bad);
    }
    Ok(PlainSessionKey::V3_4 { key: key.into(), sym_alg })
}

/// The data of PSO:DECIPHER for a PKESK made for `comp`.
pub fn decipher_input(comp: &Component, values: &PkeskBytes) -> Result<Zeroizing<Vec<u8>>, CardFail> {
    match (comp.public_params(), values) {
        (PublicParams::RSA(params), PkeskBytes::Rsa { mpi }) => {
            use rsa::traits::PublicKeyParts;
            let size = params.key.size();
            let c = mpi.as_ref();
            if c.len() > size {
                return Err(CardFail::Bad);
            }
            // Padding indicator 00, then the cryptogram as long as the modulus.
            let mut data = vec![0u8; 1 + size - c.len()];
            data.extend_from_slice(c);
            Ok(Zeroizing::new(data))
        }
        (PublicParams::ECDH(params), PkeskBytes::Ecdh { public_point, .. }) => {
            let point = public_point.as_ref();
            let point = match &params.curve_params {
                // The card takes the bare 32 bytes; OpenPGP prefixes them with 0x40.
                EcdhPublicParamsCurve::Curve25519Legacy { .. } => point.strip_prefix(&[0x40]).ok_or(CardFail::Bad)?,
                // An uncompressed point of the curve's size: 04 || X || Y.
                EcdhPublicParamsCurve::P256 { .. } if point.len() == 65 && point[0] == 0x04 => point,
                EcdhPublicParamsCurve::P384 { .. } if point.len() == 97 && point[0] == 0x04 => point,
                EcdhPublicParamsCurve::P521 { .. } if point.len() == 133 && point[0] == 0x04 => point,
                EcdhPublicParamsCurve::P256 { .. }
                | EcdhPublicParamsCurve::P384 { .. }
                | EcdhPublicParamsCurve::P521 { .. } => return Err(CardFail::Bad),
                _ => return Err(CardFail::Unsupported("this curve".into())),
            };
            Ok(Zeroizing::new(tlv(&[0xA6], &tlv(&[0x7F, 0x49], &tlv(&[0x86], point)))))
        }
        _ => Err(CardFail::Unsupported("this kind of key".into())),
    }
}

/// The session key of one PKESK, with the card.
pub fn decrypt_pkesk(
    card: &dyn CardKeys,
    comp: &Component,
    pkesk: &PublicKeyEncryptedSessionKey,
) -> Result<PlainSessionKey, CardFail> {
    let v6 = match pkesk.version() {
        PkeskVersion::V3 => false,
        PkeskVersion::V6 => true,
        _ => return Err(CardFail::Unsupported("this message version".into())),
    };
    let values = pkesk.values().map_err(|_| CardFail::Bad)?;
    let input = decipher_input(comp, values)?;
    let answer = card.decipher(&input)?;
    match (comp.public_params(), values) {
        (PublicParams::RSA(_), _) => session_key(&answer, v6),
        (PublicParams::ECDH(params), PkeskBytes::Ecdh { encrypted_session_key, .. }) => {
            match &params.curve_params {
                EcdhPublicParamsCurve::Curve25519Legacy { .. }
                | EcdhPublicParamsCurve::P256 { .. }
                | EcdhPublicParamsCurve::P384 { .. }
                | EcdhPublicParamsCurve::P521 { .. } => {}
                _ => return Err(CardFail::Unsupported("this curve".into())),
            }
            // Some cards answer X25519 with the 0x40 prefix.
            let shared: &[u8] = match &params.curve_params {
                // Some cards answer X25519 with the 0x40 prefix.
                EcdhPublicParamsCurve::Curve25519Legacy { .. } if answer.len() == 33 && answer[0] == 0x40 => {
                    &answer[1..]
                }
                // A NIST card may answer with the whole point 04 || X || Y: the shared secret is X.
                EcdhPublicParamsCurve::P256 { .. }
                | EcdhPublicParamsCurve::P384 { .. }
                | EcdhPublicParamsCurve::P521 { .. }
                    if answer.len() % 2 == 1 && answer.first() == Some(&0x04) =>
                {
                    &answer[1..1 + answer.len() / 2]
                }
                _ => &answer,
            };
            let plain = pgp::crypto::ecdh::derive_session_key(
                shared,
                encrypted_session_key,
                encrypted_session_key.len(),
                params.curve_params.curve(),
                params.hash,
                params.alg_sym,
                comp.fingerprint().as_bytes(),
            )
            .map_err(|_| CardFail::Bad)?;
            session_key(&plain, v6)
        }
        _ => Err(CardFail::Unsupported("this kind of key".into())),
    }
}

/// The first PKESK of `esk` made for `comp` (or for a hidden recipient), opened with the card.
/// The most hidden-recipient packets (wildcard ids) one message may make the card try.
const MAX_HIDDEN_TRIES: usize = 4;

pub fn session_key_from(card: &dyn CardKeys, comp: &Component, esk: &[Esk]) -> Result<PlainSessionKey, CardFail> {
    let mut last = CardFail::NotThisCard;
    let mut hidden = 0;
    for e in esk {
        let Esk::PublicKeyEncryptedSessionKey(p) = e else { continue };
        if !p.match_identity(comp) {
            continue;
        }
        let wildcard = p.id().is_ok_and(|id| id.is_wildcard()) || p.fingerprint().is_ok_and(|f| f.is_none());
        if wildcard {
            hidden += 1;
            if hidden > MAX_HIDDEN_TRIES {
                break;
            }
        }
        match decrypt_pkesk(card, comp, p) {
            Ok(key) => return Ok(key),
            // A wrong PIN or a lost card ends it; a bad answer may just be a hidden PKESK for someone else.
            Err(
                e @ (CardFail::WrongPin { .. }
                | CardFail::Blocked
                | CardFail::LastTry
                | CardFail::Transport(_)
                | CardFail::Unsupported(_)),
            ) => return Err(e),
            Err(e) => last = e,
        }
    }
    Err(last)
}

// ---- signing ----------------------------------------------------------------------------------

fn digest_info(hash: HashAlgorithm, digest: &[u8]) -> Result<Vec<u8>, CardFail> {
    let prefix: &[u8] = match hash {
        HashAlgorithm::Sha256 => &[
            0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05, 0x00, 0x04,
            0x20,
        ],
        HashAlgorithm::Sha384 => &[
            0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02, 0x05, 0x00, 0x04,
            0x30,
        ],
        HashAlgorithm::Sha512 => &[
            0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03, 0x05, 0x00, 0x04,
            0x40,
        ],
        _ => return Err(CardFail::Unsupported("this hash".into())),
    };
    let mut out = prefix.to_vec();
    out.extend_from_slice(digest);
    Ok(out)
}

/// A keyring component whose private part is on the card, as an rPGP signer. The card's failure (a
/// wrong PIN, a lost card) is kept for the caller, since rPGP's error says nothing useful.
#[derive(Debug)]
pub struct CardSigner<'a> {
    pub comp: Component,
    pub session: &'a SessionRef<'a>,
}

/// A wrapper so the session can sit in a `Debug` struct.
pub struct SessionRef<'a> {
    pub session: &'a Session<'a>,
    pub failure: std::cell::RefCell<Option<CardFail>>,
}

impl std::fmt::Debug for SessionRef<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("card")
    }
}

impl KeyDetails for CardSigner<'_> {
    fn version(&self) -> KeyVersion {
        self.comp.version()
    }
    fn legacy_key_id(&self) -> KeyId {
        self.comp.legacy_key_id()
    }
    fn fingerprint(&self) -> Fingerprint {
        self.comp.fingerprint()
    }
    fn algorithm(&self) -> PublicKeyAlgorithm {
        self.comp.algorithm()
    }
    fn created_at(&self) -> Timestamp {
        self.comp.created_at()
    }
    fn legacy_v3_expiration_days(&self) -> Option<u16> {
        self.comp.legacy_v3_expiration_days()
    }
    fn public_params(&self) -> &PublicParams {
        self.comp.public_params()
    }
}

impl CardSigner<'_> {
    fn card_sign(&self, hash: HashAlgorithm, digest: &[u8]) -> Result<SignatureBytes, CardFail> {
        match self.comp.public_params() {
            PublicParams::RSA(_) => {
                let sig = self.session.session.sign(&digest_info(hash, digest)?)?;
                Ok(SignatureBytes::Mpis(vec![Mpi::from_slice(&sig)]))
            }
            PublicParams::ECDSA(_) | PublicParams::EdDSALegacy(_) => {
                let sig = self.session.session.sign(digest)?;
                if sig.len() % 2 != 0 || sig.is_empty() {
                    return Err(CardFail::Bad);
                }
                let (r, s) = sig.split_at(sig.len() / 2);
                Ok(SignatureBytes::Mpis(vec![Mpi::from_slice(r), Mpi::from_slice(s)]))
            }
            PublicParams::Ed25519(_) => {
                let sig = self.session.session.sign(digest)?;
                if sig.len() != 64 {
                    return Err(CardFail::Bad);
                }
                Ok(SignatureBytes::Native(sig.to_vec().into()))
            }
            _ => Err(CardFail::Unsupported("this kind of key".into())),
        }
    }

    /// Signs and checks the card's signature with the keyring's public key before it is used: a card that signed
    /// with another key, or gave a broken answer, never puts a bad signature into a message.
    fn checked_sign(&self, hash: HashAlgorithm, digest: &[u8]) -> Result<SignatureBytes, CardFail> {
        use pgp::types::VerifyingKey;
        let sig = self.card_sign(hash, digest)?;
        let ok = match &self.comp {
            Component::Primary(k) => k.verify(hash, digest, &sig).is_ok(),
            Component::Sub(k) => k.verify(hash, digest, &sig).is_ok(),
        };
        if ok {
            Ok(sig)
        } else {
            Err(CardFail::NotThisCard)
        }
    }
}

/// The component of `key` with the card's signing fingerprint, if it may sign at `now`: the primary key when the key
/// is neither revoked nor expired and its latest self-signature allows signing (or says nothing), else a subkey whose
/// latest binding allows signing and has not expired.
pub fn signing_component(key: &SignedPublicKey, fpr: &[u8; 20], now: i64) -> Option<Component> {
    let info = crate::crypto::openpgp::info(key);
    if info.revoked || info.expires.is_some_and(|at| at < now) {
        return None;
    }
    // Only the key's own signatures count (a third party's certification says nothing about its use).
    let primary_id = key.primary_key.legacy_key_id();
    let primary_fp = key.primary_key.fingerprint();
    let own = |s: &&pgp::packet::Signature| {
        s.issuer_key_id().iter().any(|id| **id == primary_id)
            || s.issuer_fingerprint().iter().any(|f| **f == primary_fp)
    };
    if key.primary_key.fingerprint().as_bytes() == fpr {
        let latest = key
            .details
            .users
            .iter()
            .flat_map(|u| u.signatures.iter())
            .chain(key.details.direct_signatures.iter())
            .filter(own)
            .filter(|s| s.created().is_some())
            .max_by_key(|s| s.created().map(|t| t.as_secs()));
        let may = latest.is_none_or(|s| {
            let f = s.key_flags();
            f.sign() || !(f.certify() || f.encrypt_comms() || f.encrypt_storage())
        });
        return may.then(|| Component::Primary(key.primary_key.clone()));
    }
    for sub in &key.public_subkeys {
        if sub.key.fingerprint().as_bytes() != fpr {
            continue;
        }
        let binding = sub
            .signatures
            .iter()
            .filter(own)
            .filter(|s| s.created().is_some())
            .max_by_key(|s| s.created().map(|t| t.as_secs()))?;
        if !binding.key_flags().sign() {
            return None;
        }
        let created = i64::from(sub.key.created_at().as_secs());
        if binding.key_expiration_time().and_then(|d| d.as_secs()).is_some_and(|d| created + i64::from(d) < now) {
            return None;
        }
        return Some(Component::Sub(sub.key.clone()));
    }
    None
}

impl SigningKey for CardSigner<'_> {
    fn sign(&self, _key_pw: &Password, hash: HashAlgorithm, data: &[u8]) -> pgp::errors::Result<SignatureBytes> {
        self.checked_sign(hash, data).map_err(|e| {
            *self.session.failure.borrow_mut() = Some(e);
            pgp::errors::Error::Message { message: "the security key did not sign".into(), backtrace: None }
        })
    }

    fn hash_alg(&self) -> HashAlgorithm {
        match self.comp.public_params() {
            PublicParams::ECDSA(pgp::types::EcdsaPublicParams::P384 { .. }) => HashAlgorithm::Sha384,
            PublicParams::ECDSA(pgp::types::EcdsaPublicParams::P521 { .. }) => HashAlgorithm::Sha512,
            _ => HashAlgorithm::Sha256,
        }
    }
}
