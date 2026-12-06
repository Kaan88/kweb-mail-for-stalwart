//! The encryption feature (M9) as the host sees it: a switch, a keyring and the status of one message.
//!
//! The rules kept here:
//! - Off by default, and off costs nothing: no function but the switch and the keyring does any
//!   work while it is off, and sync never looks at a message for it.
//! - A message is only fetched whole after its structure said it is signed or encrypted.
//! - Nothing of a signed or encrypted message (its text, the signer's mail, a passphrase) goes
//!   into an error, a log or the database. The keyring holds public material only.

use std::time::{SystemTime, UNIX_EPOCH};

use super::Core;
use crate::{
    crypto::{
        analyze::{self, KeyRow},
        openpgp, smime,
        types::{CryptoKind, CryptoView, KeyEntry, KeyKind, KeyOffer, KeyOrigin, PrivateFile},
    },
    jmap::MAX_RAW_BYTES,
    store::StoredKey,
    Error, Result,
};

/// The key in the account's key/value table that says the feature is on.
const ENABLED_KEY: &str = "crypto_enabled";
/// The most a key file or pasted key may be.
const MAX_KEY_BYTES: usize = 1 << 20;

pub(super) fn secret_name(id: &str) -> String {
    format!("crypto.secret.{}", id.replace(':', "."))
}

pub(super) fn pass_name(id: &str) -> String {
    format!("crypto.pass.{}", id.replace(':', "."))
}

/// A PKCS#12 file is a DER sequence that starts with a version number 3.
fn looks_like_pkcs12(data: &[u8]) -> bool {
    data.first() == Some(&0x30) && data.windows(3).take(16).any(|w| w == [0x02, 0x01, 0x03])
}

pub(super) fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub(super) fn entry_of_pgp(key: &pgp::composed::SignedPublicKey, origin: KeyOrigin, detail: &str) -> Result<StoredKey> {
    let info = openpgp::info(key);
    let material = openpgp::public_bytes(key).map_err(Error::invalid)?;
    Ok(StoredKey {
        entry: KeyEntry {
            id: format!("pgp:{}", info.fingerprint),
            kind: KeyKind::Pgp,
            label: info.user_ids.first().cloned().unwrap_or_else(|| info.fingerprint.clone()),
            emails: info.emails,
            fingerprint: info.fingerprint,
            origin,
            origin_detail: detail.to_string(),
            added_at: now(),
            has_secret: false,
            needs_passphrase: false,
            unlocked: false,
            expires_at: info.expires,
            verified: false,
            changed_for: Vec::new(),
            on_card: None,
        },
        material,
    })
}

fn entry_of_cert(der: &[u8], origin: KeyOrigin, detail: &str) -> Result<StoredKey> {
    let info = smime::cert_info(der).map_err(Error::invalid)?;
    Ok(StoredKey {
        entry: KeyEntry {
            id: format!("x509:{}", info.fingerprint),
            kind: KeyKind::Smime,
            label: info.subject,
            emails: info.emails,
            fingerprint: info.fingerprint,
            origin,
            origin_detail: detail.to_string(),
            added_at: now(),
            has_secret: false,
            needs_passphrase: false,
            unlocked: false,
            expires_at: Some(info.not_after),
            verified: false,
            changed_for: Vec::new(),
            on_card: None,
        },
        material: der.to_vec(),
    })
}

/// Keeps `key`, but never lets a public import weaken a key that has a private part: the entry
/// that exists keeps its origin, its date and its private part, and only gets the new public material.
fn merge(existing: Option<StoredKey>, mut new: StoredKey) -> StoredKey {
    if let Some(old) = existing {
        // A key the user imports by hand is a stronger source than one only learned from mail or a directory.
        let learned = matches!(old.entry.origin, KeyOrigin::Autocrypt | KeyOrigin::Wkd);
        let by_hand = matches!(new.entry.origin, KeyOrigin::File | KeyOrigin::Pasted | KeyOrigin::Mail);
        if !(learned && by_hand) {
            new.entry.origin = old.entry.origin;
            new.entry.origin_detail = old.entry.origin_detail;
        }
        new.entry.verified = old.entry.verified;
        new.entry.added_at = old.entry.added_at;
        new.entry.has_secret = old.entry.has_secret;
        new.entry.needs_passphrase = old.entry.needs_passphrase;
    }
    new
}

#[uniffi::export]
impl Core {
    /// Whether reading signed and encrypted mail is switched on for this account (default: off).
    pub fn crypto_enabled(&self) -> Result<bool> {
        Ok(self.store.kv_get(&self.account_id()?, ENABLED_KEY)?.as_deref() == Some("1"))
    }

    /// Switches the feature on or off. Off leaves the keys where they are; [`Core::crypto_forget_all`]
    /// removes them.
    pub fn set_crypto_enabled(&self, on: bool) -> Result<()> {
        let account_id = self.account_id()?;
        if on {
            self.store.kv_set(&account_id, ENABLED_KEY, "1")?;
        } else {
            self.store.kv_delete(&account_id, ENABLED_KEY)?;
        }
        self.crypto.forget();
        Ok(())
    }

    /// Every key and certificate of the keyring: the user's own first.
    pub fn crypto_keys(&self) -> Result<Vec<KeyEntry>> {
        let account_id = self.account_id()?;
        let mut keys: Vec<KeyEntry> = self.store.crypto_keys(&account_id)?.into_iter().map(|k| k.entry).collect();
        let cards = self.card_links(&account_id);
        for key in keys.iter_mut() {
            key.on_card = cards.iter().find(|(id, _)| *id == key.id).map(|(_, ident)| ident.clone());
        }
        for key in keys.iter_mut().filter(|k| !k.has_secret) {
            for address in &key.emails {
                let first = self.store.crypto_first_seen(&account_id, address).ok().flatten();
                if first.is_some_and(|f| !f.eq_ignore_ascii_case(&key.fingerprint)) {
                    key.changed_for.push(address.to_ascii_lowercase());
                }
            }
        }
        for key in keys.iter_mut().filter(|k| k.has_secret && k.needs_passphrase) {
            key.unlocked = self.secrets.get(pass_name(&key.id)).ok().flatten().is_some_and(|p| !p.is_empty());
        }
        Ok(keys)
    }

    /// Adds the public keys or certificates in `data`: an armored or binary OpenPGP key, or one
    /// or more PEM or DER certificates. Nothing is trusted by being added except that signatures
    /// made by it are checked against it. Returns what was added.
    pub fn crypto_import(&self, data: Vec<u8>, origin: KeyOrigin) -> Result<Vec<KeyEntry>> {
        let account_id = self.account_id()?;
        if data.len() > MAX_KEY_BYTES {
            return Err(Error::invalid("That file is too large to be a key."));
        }
        let mut found: Vec<StoredKey> = Vec::new();
        if let Ok(keys) = openpgp::parse_public(&data) {
            for key in &keys {
                found.push(entry_of_pgp(key, origin, "")?);
            }
        } else {
            for der in smime::parse_certificates(&data) {
                found.push(entry_of_cert(&der, origin, "")?);
            }
        }
        if found.is_empty() {
            return Err(Error::invalid("That is not an OpenPGP key or an S/MIME certificate."));
        }
        let mut added = Vec::new();
        for key in found {
            let key = merge(self.store.crypto_key(&account_id, &key.entry.id)?, key);
            self.store.put_crypto_key(&account_id, &key)?;
            added.push(key.entry);
        }
        Ok(added)
    }

    /// The user says they compared this key's fingerprint by hand (or takes that back). Only this call sets it.
    pub fn crypto_set_verified(&self, id: String, verified: bool) -> Result<()> {
        let account_id = self.account_id()?;
        if !self.store.set_crypto_verified(&account_id, &id, verified)? {
            return Err(Error::invalid("That key is no longer in the keyring."));
        }
        Ok(())
    }

    /// Removes a key or certificate, and what was remembered about its fingerprint.
    pub fn crypto_remove_key(&self, id: String) -> Result<()> {
        let account_id = self.account_id()?;
        self.wipe_secret(&id);
        self.store.kv_delete(&account_id, &super::crypto_card::card_kv(&id))?;
        self.store.delete_crypto_key(&account_id, &id)?;
        self.crypto.forget();
        Ok(())
    }

    /// Removes every key and certificate and what was remembered, and switches the feature off.
    pub fn crypto_forget_all(&self) -> Result<()> {
        let account_id = self.account_id()?;
        self.crypto_wipe_secrets(&account_id);
        for key in self.store.kv_keys_with_prefix(&account_id, super::crypto_card::CARD_KV_PREFIX)? {
            self.store.kv_delete(&account_id, &key)?;
        }
        self.store.clear_crypto(&account_id)?;
        self.set_crypto_enabled(false)
    }

    /// Whether the message is signed or encrypted, judged from its structure alone (network, one
    /// small request, and only while the feature is on). `None` for nearly all mail. The answer is
    /// kept for the session, so asking again costs nothing.
    pub fn crypto_probe(&self, message_id: String) -> Result<CryptoKind> {
        if !self.crypto_enabled()? {
            return Ok(CryptoKind::None);
        }
        if let Some(kind) = self.crypto.kind(&message_id) {
            return Ok(kind);
        }
        let id = &message_id;
        let structure = self.with_connection(|conn| async move { conn.message_structure(id).await })?;
        if let Some(s) = &structure {
            self.learn_autocrypt(&self.account_id()?, s);
        }
        let mut kind = structure.as_ref().map_or(CryptoKind::None, |s| analyze::kind_from_types(&s.tree));
        if kind == CryptoKind::None && structure.is_some() {
            // Armored text in the body: look at the text the app has anyway.
            let body = self.message_body(message_id.clone())?;
            if body.text.as_deref().is_some_and(|t| t.contains("-----BEGIN PGP")) {
                kind = analyze::inline_kind(body.text.as_deref().unwrap_or_default()).unwrap_or(CryptoKind::None);
            }
        }
        self.crypto.set_kind(&message_id, kind);
        Ok(kind)
    }

    /// Fetches the message whole, checks its signature and says what it covers (network). The
    /// text of the answer is never stored.
    pub fn crypto_open(&self, message_id: String) -> Result<CryptoView> {
        self.crypto_open_with(message_id, None, false)
    }
    /// What a file chosen as a private key is, so the host knows whether to ask for a passphrase first.
    pub fn crypto_inspect_private(&self, data: Vec<u8>) -> PrivateFile {
        if data.len() > MAX_KEY_BYTES {
            return PrivateFile::Unknown;
        }
        if openpgp::parse_secret(&data).is_ok() {
            PrivateFile::OpenPgp
        } else if looks_like_pkcs12(&data) {
            PrivateFile::Pkcs12
        } else {
            PrivateFile::Unknown
        }
    }

    /// Adds a private key: an OpenPGP secret key (armored or binary; its own passphrase is asked for when a message
    /// needs it) or a PKCS#12 file (`passphrase` opens the file now and is not kept; the key is kept without it).
    /// The private part goes into the host's secret store and nowhere else; the keyring gets the public part.
    pub fn crypto_import_private(&self, data: Vec<u8>, passphrase: Option<String>) -> Result<Vec<KeyEntry>> {
        let account_id = self.account_id()?;
        if data.len() > MAX_KEY_BYTES {
            return Err(Error::invalid("That file is too large to be a key."));
        }
        let mut added = Vec::new();
        if let Ok(keys) = openpgp::parse_secret(&data) {
            for key in &keys {
                key.verify_bindings().map_err(|_| Error::invalid("The key's own signatures do not check out."))?;
                let public = openpgp::public_of(key);
                let mut stored = entry_of_pgp(&public, KeyOrigin::Own, "")?;
                stored.entry.has_secret = true;
                stored.entry.needs_passphrase = openpgp::is_locked(key);
                let secret = openpgp::secret_bytes(key).map_err(Error::invalid)?;
                added.push(self.keep_private(&account_id, stored, &secret)?);
            }
        } else if looks_like_pkcs12(&data) {
            let pass = zeroize::Zeroizing::new(passphrase.unwrap_or_default());
            let (cert, pkcs8) = smime::import_pkcs12(&data, &pass).map_err(|e| match e {
                smime::P12Error::WrongPassphrase => Error::invalid("That passphrase does not open the file."),
                smime::P12Error::NoKey => Error::invalid("There is no private key in that file."),
                smime::P12Error::NotRsa => Error::invalid("Only RSA keys can open encrypted S/MIME mail here."),
            })?;
            let mut stored = entry_of_cert(&cert, KeyOrigin::Own, "")?;
            stored.entry.has_secret = true;
            added.push(self.keep_private(&account_id, stored, &pkcs8)?);
        } else {
            return Err(Error::invalid("That is not an OpenPGP secret key or a PKCS#12 file."));
        }
        Ok(added)
    }

    /// Like [`Core::crypto_open`], with a passphrase the user just typed. With `keep_unlocked` the passphrase of the key
    /// it opened is kept in the host's secret store (and only there) so that mail opens without asking.
    pub fn crypto_open_with(
        &self,
        message_id: String,
        passphrase: Option<String>,
        keep_unlocked: bool,
    ) -> Result<CryptoView> {
        let account_id = self.account_id()?;
        let typed = passphrase.map(zeroize::Zeroizing::new);
        let outcome = self.analyse(&message_id, typed.as_deref().map(String::as_str), None)?;
        if let (true, Some(key_id), Some(pass)) = (keep_unlocked, &outcome.unlocked_with, &typed) {
            self.secrets
                .set(pass_name(key_id), pass.to_string())
                .map_err(|_| Error::store("the phone's protected storage did not keep the passphrase"))?;
        }
        let _ = account_id;
        self.crypto.set_held(&message_id, outcome.held);
        self.crypto.set_chain(&message_id, outcome.chain);
        Ok(outcome.view)
    }

    /// The passphrase kept for a key is deleted: it is asked for again.
    pub fn crypto_forget_passphrase(&self, key_id: String) -> Result<()> {
        self.account_id()?;
        self.secrets
            .delete(pass_name(&key_id))
            .map_err(|_| Error::store("the phone's protected storage could not be changed"))
    }

    /// Writes one file of a decrypted message (the `index` of a [`CryptoAttachment`](crate::crypto::types::CryptoAttachment))
    /// to `dest_path`. The file comes from memory; the host removes it again when it is done with it.
    pub fn crypto_save_attachment(&self, message_id: String, index: u32, dest_path: String) -> Result<()> {
        self.account_id()?;
        let written = self
            .crypto
            .with_part(&message_id, index as usize, |part| std::fs::write(&dest_path, part.bytes.as_slice()));
        match written {
            Some(Ok(())) => Ok(()),
            Some(Err(e)) => Err(Error::store(format!("saving the file: {e}"))),
            None => Err(Error::invalid("Open the message again to get its files.")),
        }
    }

    /// Adds a key found in a message (an `offer` of [`Core::crypto_open`]) to the keyring.
    pub fn crypto_import_offer(&self, message_id: String, offer_id: String) -> Result<KeyEntry> {
        let account_id = self.account_id()?;
        let outcome = self.analyse(&message_id, None, None)?;
        let (offer, material): &(KeyOffer, Vec<u8>) = outcome
            .offered
            .iter()
            .find(|(o, _)| o.id == offer_id)
            .ok_or_else(|| Error::invalid("That key is no longer in the message."))?;
        let from = outcome.view.from.clone();
        let stored = match offer.kind {
            KeyKind::Pgp => {
                let key = openpgp::parse_public(material).map_err(Error::invalid)?.remove(0);
                entry_of_pgp(&key, KeyOrigin::Mail, &from)?
            }
            KeyKind::Smime => entry_of_cert(material, KeyOrigin::Mail, &from)?,
        };
        let stored = merge(self.store.crypto_key(&account_id, &stored.entry.id)?, stored);
        self.store.put_crypto_key(&account_id, &stored)?;
        Ok(stored.entry)
    }
}

impl Core {
    /// Fetches and analyses a message. Records the first fingerprint seen for the sender.
    pub(super) fn analyse(
        &self,
        message_id: &str,
        passphrase: Option<&str>,
        card: Option<&dyn crate::crypto::card::CardKeys>,
    ) -> Result<analyze::Outcome> {
        let account_id = self.account_id()?;
        if !self.crypto_enabled()? {
            return Err(Error::invalid("Encryption is switched off."));
        }
        let id = message_id;
        let raw = self.with_connection(|conn| async move {
            let structure =
                conn.message_structure(id).await?.ok_or_else(|| Error::invalid("the server has no such message"))?;
            if structure.size > MAX_RAW_BYTES {
                return Err(Error::invalid("the message is too large to check"));
            }
            conn.raw_message(&structure.blob_id, MAX_RAW_BYTES).await
        });
        let raw = match raw {
            Ok(raw) => raw,
            Err(Error::Invalid { msg }) if msg.contains("too large") => {
                let mut view = CryptoView::plain(CryptoKind::None);
                view.signature = crate::crypto::types::SignatureState::Unreadable;
                view.detail = Some(msg);
                return Ok(analyze::Outcome {
                    view,
                    record_first_seen: None,
                    held: Vec::new(),
                    unlocked_with: None,
                    offered: Vec::new(),
                    chain: None,
                });
            }
            Err(e) => return Err(e),
        };
        let keys = self.key_rows(&account_id)?;
        let store = &self.store;
        let seen = |address: &str| store.crypto_first_seen(&account_id, address).ok().flatten();
        let secrets = self.secret_keys(&account_id)?;
        let anchors = crate::crypto::chain::anchors();
        let outcome = analyze::analyze(
            &raw,
            &analyze::Context {
                now: now(),
                keys: &keys,
                first_seen: &seen,
                secrets: &secrets,
                passphrase,
                anchors: &anchors,
                card,
            },
        );
        let mut outcome = outcome;
        // A revocation the user asked about this session overrules a valid chain (M9 stage 5).
        if let Some((leaf, _)) = &outcome.chain {
            let fp = smime::cert_info(leaf).map(|c| c.fingerprint).unwrap_or_default();
            if self
                .crypto
                .revocation(&fp, now())
                .is_some_and(|r| r.status == crate::crypto::revocation::RevocationStatus::Revoked)
            {
                outcome.view.signature = crate::crypto::types::SignatureState::KeyRevoked;
                outcome.view.issued_by = None;
            }
        }
        if let Some((address, fingerprint)) = &outcome.record_first_seen {
            self.store.put_crypto_first_seen(&account_id, address, fingerprint, now())?;
        }
        self.crypto.set_kind(message_id, outcome.view.kind);
        Ok(outcome)
    }

    /// Stores the private part in the secret store, then the public part in the keyring; if the second fails the
    /// first is taken back. An own key keeps no origin but "own".
    fn keep_private(&self, account_id: &str, mut stored: StoredKey, secret: &[u8]) -> Result<KeyEntry> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let existing = self.store.crypto_key(account_id, &stored.entry.id)?;
        stored.entry.origin = KeyOrigin::Own;
        if let Some(old) = existing {
            stored.entry.added_at = old.entry.added_at;
        }
        let name = secret_name(&stored.entry.id);
        self.secrets
            .set(name.clone(), STANDARD.encode(secret))
            .map_err(|_| Error::store("the phone's protected storage did not take the key"))?;
        if let Err(e) = self.store.put_crypto_key(account_id, &stored) {
            let _ = self.secrets.delete(name);
            return Err(e);
        }
        Ok(stored.entry)
    }

    /// The user's private keys for one analysis: read from the secret store, wiped when dropped.
    pub(super) fn secret_keys(&self, account_id: &str) -> Result<Vec<analyze::SecretKey>> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let mut out = Vec::new();
        for key in self.store.crypto_keys(account_id)?.into_iter().filter(|k| k.entry.has_secret) {
            let stored = self
                .secrets
                .get(secret_name(&key.entry.id))
                .map_err(|_| Error::store("the phone's protected storage could not be read"))?;
            let Some(encoded) = stored else { continue };
            let Ok(material) = STANDARD.decode(encoded.as_bytes()) else { continue };
            let stored_passphrase = self
                .secrets
                .get(pass_name(&key.entry.id))
                .ok()
                .flatten()
                .filter(|p| !p.is_empty())
                .map(zeroize::Zeroizing::new);
            out.push(analyze::SecretKey {
                id: key.entry.id.clone(),
                kind: key.entry.kind,
                label: key.entry.label.clone(),
                fingerprint: key.entry.fingerprint.clone(),
                material: zeroize::Zeroizing::new(material),
                cert: if key.entry.kind == KeyKind::Smime { key.material.clone() } else { Vec::new() },
                stored_passphrase,
            });
        }
        Ok(out)
    }

    /// Deletes the private part and the kept passphrase of one key. Failures are not an error: the entry
    /// goes from the keyring anyway, and a leftover private part is unreachable without it.
    pub(super) fn wipe_secret(&self, key_id: &str) {
        let _ = self.secrets.delete(secret_name(key_id));
        let _ = self.secrets.delete(pass_name(key_id));
    }

    /// Deletes every private part and kept passphrase of the account's keys.
    pub(super) fn crypto_wipe_secrets(&self, account_id: &str) {
        if let Ok(keys) = self.store.crypto_keys(account_id) {
            for key in keys {
                self.wipe_secret(&key.entry.id);
            }
        }
        self.crypto.forget();
    }

    fn key_rows(&self, account_id: &str) -> Result<Vec<KeyRow>> {
        let cards = self.card_links(account_id);
        Ok(self
            .store
            .crypto_keys(account_id)?
            .into_iter()
            .map(|k| KeyRow {
                on_card: cards.iter().any(|(id, _)| *id == k.entry.id),
                id: k.entry.id,
                kind: k.entry.kind,
                label: k.entry.label,
                emails: k.entry.emails,
                fingerprint: k.entry.fingerprint,
                material: k.material,
                unchecked: matches!(k.entry.origin, KeyOrigin::Autocrypt | KeyOrigin::Wkd) && !k.entry.verified,
            })
            .collect())
    }
}
