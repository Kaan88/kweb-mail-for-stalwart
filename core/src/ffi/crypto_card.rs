//! M9 stage 5 as the host sees it: trust anchors for S/MIME chains, the revocation check on a tap,
//! and security keys (OpenPGP cards) whose bytes the host moves.

use std::sync::Arc;

use super::{crypto::now, Core};
use crate::{
    crypto::{
        card::{self, CardFail, Session, SessionKeys, Transport},
        revocation::{self, Revocation},
        types::{CryptoView, KeyEntry},
    },
    Error, Result,
};

pub(super) const CARD_KV_PREFIX: &str = "crypto_card.";

pub(super) fn card_kv(key_id: &str) -> String {
    format!("{CARD_KV_PREFIX}{key_id}")
}

#[derive(Debug, Clone, PartialEq, thiserror::Error, uniffi::Error)]
pub enum CardTransportError {
    #[error("{msg}")]
    Lost { msg: String },
}

/// Anything the host throws that is not a `CardTransportError` is a lost card, never a crash of the core.
impl From<uniffi::UnexpectedUniFFICallbackError> for CardTransportError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        CardTransportError::Lost { msg: "the transport failed".into() }
    }
}

/// Moves one command APDU to the card (NFC IsoDep, USB CCID, or the debug bridge) and returns the response.
#[uniffi::export(with_foreign)]
pub trait CardTransport: Send + Sync {
    fn transmit(&self, apdu: Vec<u8>) -> std::result::Result<Vec<u8>, CardTransportError>;
}

struct Host(Arc<dyn CardTransport>);

impl Transport for Host {
    fn transmit(&self, apdu: &[u8]) -> std::result::Result<Vec<u8>, CardFail> {
        self.0.transmit(apdu.to_vec()).map_err(|_| CardFail::Transport("lost".into()))
    }
}

pub(super) fn host(t: Arc<dyn CardTransport>) -> impl Transport {
    Host(t)
}

/// A card failure as the typed error the host tells apart (wrong PIN with tries left, blocked, last try, lost).
pub(super) fn card_error(e: CardFail) -> Error {
    use crate::error::CardErrorKind as K;
    let msg = e.text();
    let (kind, tries_left) = match e {
        CardFail::WrongPin { left } => (K::WrongPin, left),
        CardFail::Blocked => (K::Blocked, Some(0)),
        CardFail::LastTry => (K::LastTry, Some(1)),
        CardFail::Transport(_) => (K::Lost, None),
        CardFail::NotThisCard | CardFail::NotOpenPgp => (K::NotThisCard, None),
        CardFail::Unsupported(_) => (K::Unsupported, None),
        CardFail::Status(_) | CardFail::Bad => (K::Other, None),
    };
    Error::Card { kind, tries_left, msg }
}

/// Replaces the process's S/MIME trust anchors (DER certificates; on Android the system and user CAs).
/// Returns how many were taken.
#[uniffi::export]
pub fn set_smime_trust_anchors(anchors: Vec<Vec<u8>>) -> u32 {
    crate::crypto::chain::set_anchors(anchors) as u32
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CardSummary {
    pub ident: String,
    pub sign_fingerprint: Option<String>,
    pub decrypt_fingerprint: Option<String>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

#[uniffi::export]
impl Core {
    /// Asks the authority whether the signer's certificate of an opened S/MIME message was revoked. Only on the
    /// user's tap; the answer is kept in memory until its next update (at most a day), never stored.
    pub fn crypto_check_revocation(&self, message_id: String) -> Result<Revocation> {
        self.account_id()?;
        let (leaf, issuer) = self.crypto.chain(&message_id).ok_or_else(|| {
            Error::invalid("Open the message again: only a certificate from an authority can be checked.")
        })?;
        let fp = crate::crypto::smime::cert_info(&leaf).map_err(Error::invalid)?.fingerprint;
        let at = now();
        if let Some(r) = self.crypto.revocation(&fp, at) {
            return Ok(r);
        }
        let r = self.rt.block_on(revocation::check(&leaf, &issuer, at));
        if r.status != revocation::RevocationStatus::NotChecked {
            let until = r.valid_until.unwrap_or(at + 3600).min(at + 86_400);
            self.crypto.set_revocation(&fp, r.clone(), until);
        }
        Ok(r)
    }

    /// Reads a security key's public data (no PIN).
    pub fn crypto_card_read(&self, transport: Arc<dyn CardTransport>) -> Result<CardSummary> {
        let info = card::read_info(&Host(transport)).map_err(card_error)?;
        Ok(CardSummary {
            ident: info.ident,
            sign_fingerprint: info.sign_fpr.map(|f| hex(&f)),
            decrypt_fingerprint: info.decrypt_fpr.map(|f| hex(&f)),
        })
    }

    /// Links the keyring's OpenPGP key whose components the card holds: it becomes the user's own key, with
    /// its private part on the card. The public key must be in the keyring first.
    pub fn crypto_card_link(&self, transport: Arc<dyn CardTransport>) -> Result<Vec<KeyEntry>> {
        let account_id = self.account_id()?;
        let info = card::read_info(&Host(transport)).map_err(card_error)?;
        let wanted: Vec<String> = [info.sign_fpr, info.decrypt_fpr].iter().flatten().map(|f| hex(f)).collect();
        if wanted.is_empty() {
            return Err(Error::invalid("This security key holds no OpenPGP keys."));
        }
        let mut linked = Vec::new();
        for mut key in self.store.crypto_keys(&account_id)? {
            if key.entry.kind != crate::crypto::types::KeyKind::Pgp {
                continue;
            }
            let Ok(parsed) = crate::crypto::openpgp::parse_public(&key.material) else { continue };
            let Some(public) = parsed.first() else { continue };
            let holds = wanted.iter().any(|w| {
                let mut f = [0u8; 20];
                (0..20).all(|i| u8::from_str_radix(&w[i * 2..i * 2 + 2], 16).map(|b| f[i] = b).is_ok())
                    && card::pgp::component(std::slice::from_ref(public), &f).is_some()
            });
            if !holds {
                continue;
            }
            if key.entry.has_secret && self.store.kv_get(&account_id, &card_kv(&key.entry.id))?.is_none() {
                return Err(Error::invalid("This key's private part is already on this phone."));
            }
            key.entry.has_secret = true;
            key.entry.needs_passphrase = false;
            // The link first, then the key: if the second write fails, the link is taken back.
            self.store.kv_set(&account_id, &card_kv(&key.entry.id), &info.ident)?;
            if let Err(e) = self.store.put_crypto_key(&account_id, &key) {
                let _ = self.store.kv_delete(&account_id, &card_kv(&key.entry.id));
                return Err(e);
            }
            key.entry.on_card = Some(info.ident.clone());
            linked.push(key.entry);
        }
        if linked.is_empty() {
            return Err(Error::invalid(
                "Import the public key of this security key first (from a file or a key directory), then link it.",
            ));
        }
        Ok(linked)
    }

    /// Unlinks a key from its security key: it is somebody's public key again.
    pub fn crypto_card_unlink(&self, key_id: String) -> Result<()> {
        let account_id = self.account_id()?;
        if self.store.kv_get(&account_id, &card_kv(&key_id))?.is_none() {
            return Ok(());
        }
        // A private part imported on this phone stays: only the link goes. Without one the key is a public key again.
        let has_own = self.secrets.get(super::crypto::secret_name(&key_id)).ok().flatten().is_some();
        if !has_own {
            if let Some(mut key) = self.store.crypto_key(&account_id, &key_id)? {
                key.entry.has_secret = false;
                key.entry.needs_passphrase = false;
                self.store.put_crypto_key(&account_id, &key)?;
            }
        }
        self.store.kv_delete(&account_id, &card_kv(&key_id))
    }

    /// Opens an encrypted message whose key is on a security key. The PIN is used once and wiped, and a wrong one is
    /// never sent again in the same call. With one try left nothing is sent unless `confirm_last_try` is set.
    pub fn crypto_open_with_card(
        &self,
        message_id: String,
        pin: String,
        confirm_last_try: bool,
        transport: Arc<dyn CardTransport>,
    ) -> Result<CryptoView> {
        let account_id = self.account_id()?;
        let host = Host(transport);
        let session = Session::open(&host, zeroize::Zeroizing::new(pin), confirm_last_try).map_err(card_error)?;
        // Only a security key this account linked gets the PIN.
        if !self.card_links(&account_id).iter().any(|(_, ident)| *ident == session.info.ident) {
            return Err(card_error(CardFail::NotThisCard));
        }
        let keys = SessionKeys { session: &session, failure: Default::default() };
        let outcome = self.analyse(&message_id, None, Some(&keys))?;
        if let Some(why) = card::CardKeys::failed(&keys) {
            return Err(card_error(why));
        }
        self.crypto.set_held(&message_id, outcome.held);
        self.crypto.set_chain(&message_id, outcome.chain);
        Ok(outcome.view)
    }
}

impl Core {
    /// The keys linked to a card: `(key id, card ident)`.
    pub(super) fn card_links(&self, account_id: &str) -> Vec<(String, String)> {
        let keys = self.store.kv_keys_with_prefix(account_id, CARD_KV_PREFIX).unwrap_or_default();
        keys.into_iter()
            .filter_map(|k| {
                let ident = self.store.kv_get(account_id, &k).ok().flatten()?;
                Some((k.trim_start_matches(CARD_KV_PREFIX).to_string(), ident))
            })
            .collect()
    }
}
