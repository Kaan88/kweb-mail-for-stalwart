//! Writing and sending: identities, the server copy of a draft, the submission, uploads and the
//! quotas.
//!
//! jmap-client has no methods for most of this (and none for `Quota`), so these
//! are plain JMAP requests, built and read by small pure functions that are tested here. Each
//! request goes through [`Connection::call`], which keeps the kinds of failure apart as the
//! rest of the core needs them: a 401 is recognisable with `is_unauthorized`, a refusal the
//! server will repeat is `Error::Invalid` (the message is shown to the user), anything else
//! is `Error::Temporary`.

use std::time::Duration;

use serde_json::{json, Map, Value};

use super::{
    errors::{from_jmap, unauthorized},
    send_later::{Held, Refused},
    Connection, MAIL_CAPABILITY,
};
use crate::{
    model::{Address, Attachment, Draft, DraftQuote, Identity, Quota},
    Error, Result,
};

const CORE_CAPABILITY: &str = "urn:ietf:params:jmap:core";
const SUBMISSION_CAPABILITY: &str = "urn:ietf:params:jmap:submission";
const QUOTA_CAPABILITY: &str = "urn:ietf:params:jmap:quota";

/// The id a request gives the one object it creates.
pub(super) const CREATE_ID: &str = "new";

/// A draft's copy on the server as it was made: its id, and the quote the copy carries (the
/// pictures of the original the server still had).
pub struct SavedCopy {
    pub id: String,
    pub quote: Option<DraftQuote>,
    /// The copy it replaces was destroyed by the same request (the server said so).
    pub replaced: bool,
}

/// What the server says about the copy of a message it holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CopyState {
    /// The server has no such message.
    Gone,
    /// It is still a draft: it has not been sent.
    Draft,
    /// It is no longer marked as a draft: the submission went through.
    Sent,
}

/// The Message-ID headers of a message (without angle brackets).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HeaderIds {
    pub message_id: Option<String>,
    pub in_reply_to: Vec<String>,
    pub references: Vec<String>,
}

/// A submission that failed (see [`Connection::submit_told`]).
#[derive(Debug)]
pub struct SubmitFailure {
    pub error: Error,
    /// The request that creates the submission is over: the server answered it (what it did is
    /// known, and asking it tells), or no connection could be made for it. False when it may still
    /// be carried out.
    pub done: bool,
}

/// A message the server took to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Submitted {
    /// The submission's id.
    pub id: String,
    /// The recipients the server refused while taking it (the others were accepted).
    pub refused: Vec<Refused>,
}

/// A file the server now holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Uploaded {
    pub blob_id: String,
    pub size: u64,
}

impl Connection {
    /// The largest file the server takes (bytes); 0 when the session does not say.
    pub fn max_upload(&self) -> u64 {
        self.client.session().core_capabilities().map_or(0, |c| c.max_size_upload() as u64)
    }

    /// The account that holds what `capability` is about; the mail account when the session
    /// names none.
    pub(super) fn account_for(&self, capability: &str) -> String {
        let session = self.client.session();
        let named = session.primary_accounts().find(|(c, _)| c.as_str() == capability);
        named.map_or_else(|| self.account_id.clone(), |(_, account)| account.clone())
    }

    /// One request with these method calls. Returns every response in order, `(method, arguments)`:
    /// a method such as `EmailSubmission/set` may add responses of its own (`Email/set`). A
    /// method that failed as a whole is an error here.
    pub(super) async fn call(&self, capabilities: &[&str], calls: &[(&str, Value)]) -> Result<Vec<(String, Value)>> {
        self.send_calls(capabilities, calls, false).await
    }

    /// Like [`Connection::call`], but a method that failed is not an error here: its answer is
    /// among the responses, under the name `error`, for a caller that has a use for the kind.
    pub(super) async fn call_keeping_errors(
        &self,
        capabilities: &[&str],
        calls: &[(&str, Value)],
    ) -> Result<Vec<(String, Value)>> {
        self.send_calls(capabilities, calls, true).await
    }

    async fn send_calls(
        &self,
        capabilities: &[&str],
        calls: &[(&str, Value)],
        keep_errors: bool,
    ) -> Result<Vec<(String, Value)>> {
        self.send_calls_told(capabilities, calls, keep_errors).await.map_err(|(e, _)| e)
    }

    /// [`Connection::send_calls`]; a failure also says whether the request never left (no
    /// connection could be made for it).
    async fn send_calls_told(
        &self,
        capabilities: &[&str],
        calls: &[(&str, Value)],
        keep_errors: bool,
    ) -> std::result::Result<Vec<(String, Value)>, (Error, bool)> {
        let what = calls.first().map_or("request", |(name, _)| name);
        let mut using = vec![CORE_CAPABILITY];
        using.extend_from_slice(capabilities);
        let method_calls: Vec<Value> =
            calls.iter().enumerate().map(|(i, (name, args))| json!([name, args, format!("c{i}")])).collect();
        let body = json!({ "using": using, "methodCalls": method_calls });
        let response = self
            .http
            .post(self.client.session().api_url())
            .headers(self.client.headers().clone())
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| (Error::temporary(format!("{what}: {e}")), e.is_connect()))?;
        let status = response.status().as_u16();
        let bytes = response.bytes().await.map_err(|e| (Error::temporary(format!("{what}: {e}")), false))?;
        read_responses(what, status, &bytes, keep_errors).map_err(|e| (e, false))
    }

    /// The sender identities, in the server's order, except that the user's own address (the
    /// login name) comes first: a server may list a group's identity before the member's own,
    /// and "the first" is the default sender.
    pub async fn identities(&self) -> Result<Vec<Identity>> {
        let args = json!({
            "accountId": self.account_for(SUBMISSION_CAPABILITY),
            "properties": ["name", "email", "textSignature", "htmlSignature"],
        });
        let responses = self.call(&[SUBMISSION_CAPABILITY], &[("Identity/get", args)]).await?;
        let mut list = identities_from(response(&responses, "Identity/get")?);
        own_address_first(&mut list, self.client.session().username());
        Ok(list)
    }

    /// The account's limits and what is used. No quota capability, no limits: an empty list.
    pub async fn quotas(&self) -> Result<Vec<Quota>> {
        if !self.has_capability(QUOTA_CAPABILITY) {
            return Ok(Vec::new());
        }
        let args = json!({ "accountId": self.account_for(QUOTA_CAPABILITY) });
        let responses = self.call(&[QUOTA_CAPABILITY], &[("Quota/get", args)]).await?;
        Ok(quotas_from(response(&responses, "Quota/get")?))
    }

    /// Puts a file on the server. A big file on a slow line takes as long as it takes, see
    /// `upload_http`. A file the server finds too large is `Error::Invalid`.
    pub async fn upload(&self, bytes: Vec<u8>, mime_type: &str) -> Result<Uploaded> {
        let limit = super::upload_limit(bytes.len() as u64);
        self.upload_within(bytes, mime_type, limit).await
    }

    /// [`Connection::upload`], given up after `limit`.
    pub(super) async fn upload_within(&self, bytes: Vec<u8>, mime_type: &str, limit: Duration) -> Result<Uploaded> {
        let failed = |e: &dyn std::fmt::Display| Error::temporary(format!("upload: {e}"));
        let mut headers = self.client.headers().clone();
        let content_type = reqwest::header::HeaderValue::from_str(mime_type)
            .unwrap_or_else(|_| reqwest::header::HeaderValue::from_static("application/octet-stream"));
        headers.insert(reqwest::header::CONTENT_TYPE, content_type);
        let request = self.uploads.post(self.upload_url()).headers(headers).timeout(limit).body(bytes);
        let response = request.send().await.map_err(|e| failed(&e))?;
        let status = response.status().as_u16();
        match status {
            200..=299 => {}
            401 => return Err(unauthorized("upload")),
            413 => return Err(Error::invalid("the server does not take a file this large")),
            _ => return Err(failed(&format!("the server answered {status}"))),
        }
        let answer: Value = serde_json::from_slice(&response.bytes().await.map_err(|e| failed(&e))?)
            .map_err(|e| failed(&format!("the answer is not JSON: {e}")))?;
        match (answer["blobId"].as_str(), answer["size"].as_u64()) {
            (Some(blob_id), Some(size)) => Ok(Uploaded { blob_id: blob_id.to_string(), size }),
            _ => Err(failed(&"the answer names no blob")),
        }
    }

    /// The session's upload URL with the account filled in.
    fn upload_url(&self) -> String {
        self.upload_url_for(&self.account_id)
    }

    /// The session's upload URL for the account `account`.
    pub(super) fn upload_url_for(&self, account: &str) -> String {
        use jmap_client::{blob::URLParameter, core::session::URLPart};
        let mut url = String::new();
        for part in self.client.upload_url() {
            match part {
                URLPart::Value(text) => url.push_str(text),
                URLPart::Parameter(URLParameter::AccountId) => url.push_str(account),
                URLPart::Parameter(_) => {}
            }
        }
        url
    }

    /// Makes the server's copy of a draft in the Drafts mailbox and, in the same request,
    /// destroys the copy it replaces. `in_reply_to` and `references` are the Message-IDs of a
    /// message that answers another. `quote` is what its HTML version quotes of the original (see
    /// [`DraftQuote`]). Returns the copy as it was made: when a picture the quote shows is gone
    /// from the server (the original was emptied from Trash), the quote is made once more without
    /// its pictures rather than the draft being refused; a file that is gone is refused as before.
    pub async fn save_draft_copy(
        &self,
        draft: &Draft,
        quote: Option<&DraftQuote>,
        from: Option<&Identity>,
        (in_reply_to, references): (&[String], &[String]),
        drafts_id: &str,
        replaces: Option<&str>,
    ) -> Result<SavedCopy> {
        let mut quote = quote.cloned();
        // At most two: the copy as asked for, then the same without the pictures.
        for _ in 0..2 {
            let email = draft_json(draft, quote.as_ref(), from, (in_reply_to, references), drafts_id);
            let mut args = json!({ "accountId": self.account_id, "create": { CREATE_ID: email } });
            if let Some(old) = replaces {
                args["destroy"] = json!([old]);
            }
            let responses = self.call(&[MAIL_CAPABILITY], &[("Email/set", args)]).await?;
            let set = response(&responses, "Email/set")?;
            if let Some(id) = set["created"][CREATE_ID]["id"].as_str() {
                let replaced = replaces.is_some_and(|old| {
                    set["destroyed"].as_array().is_some_and(|gone| gone.iter().any(|g| g.as_str() == Some(old)))
                });
                return Ok(SavedCopy { id: id.to_string(), quote, replaced });
            }
            let picture_gone =
                not_created_kind(set) == Some("blobNotFound") && quote.as_ref().is_some_and(|q| !q.inline.is_empty());
            match quote.as_mut().filter(|_| picture_gone) {
                Some(q) => {
                    *q = DraftQuote {
                        html: crate::compose::clean::clean(&q.html, &[]),
                        inline: Vec::new(),
                        ..q.clone()
                    };
                }
                None => {
                    return Err(match set["notCreated"].get(CREATE_ID) {
                        Some(e) => set_error(e),
                        None => Error::temporary("the server's answer does not say whether it was created"),
                    })
                }
            }
        }
        unreachable!("the second try has no pictures to lose")
    }

    /// Removes a message for good. One the server no longer has is as good as removed.
    pub async fn destroy_email(&self, id: &str) -> Result<()> {
        let args = json!({ "accountId": self.account_id, "destroy": [id] });
        let responses = self.call(&[MAIL_CAPABILITY], &[("Email/set", args)]).await?;
        let set = response(&responses, "Email/set")?;
        match set["notDestroyed"].get(id) {
            Some(e) if e["type"] != "notFound" => Err(set_error(e)),
            _ => Ok(()),
        }
    }

    /// Sends the message the server holds as `email_id`, as `identity_id`. When the server
    /// accepts it, it moves from Drafts to Sent and stops being a draft: the server does that
    /// in the same step, so a send that went through is never still a draft. A refusal the
    /// server will repeat (a bad recipient, too large, not allowed) is `Error::Invalid`.
    pub async fn submit(
        &self,
        identity_id: &str,
        email_id: &str,
        drafts_id: &str,
        sent_id: Option<&str>,
    ) -> Result<()> {
        self.submit_with(identity_id, email_id, drafts_id, sent_id, None, &[]).await.map(drop)
    }

    /// Like [`Connection::submit`]; with `held` the server keeps the message back until the
    /// time it names. Returns the id of the submission and the recipients the server refused.
    ///
    /// Stalwart checks every recipient (RCPT TO) while it takes the submission, and a refusal does
    /// not fail the call: the record is created (final when no recipient was accepted, so nothing
    /// is queued) and the message moves to Sent all the same. So the answer is read back
    /// (`deliveryStatus`): when no recipient was accepted the message is put back in Drafts, the
    /// record is dropped and the reason (the server's SMTP reply) is an `Error::Invalid`; when only
    /// some were refused the send stands and they are returned.
    ///
    /// The server counts every record against `maxSubmissions` (500 by default). A full account
    /// is `overQuota`: the finished records (not the ones of `protect`, the copies of messages
    /// still being settled) are removed and the submission tried once more, and when that does not
    /// free room the draft stays with the reason instead of being tried for ever.
    pub async fn submit_with(
        &self,
        identity_id: &str,
        email_id: &str,
        drafts_id: &str,
        sent_id: Option<&str>,
        held: Option<&Held>,
        protect: &[String],
    ) -> Result<Submitted> {
        self.submit_told(identity_id, email_id, drafts_id, sent_id, held, protect, &|| {}).await.map_err(|f| f.error)
    }

    /// [`Connection::submit_with`], saying of a failure whether the request that creates the
    /// submission may still be carried out by the server: not when the server answered it, nor
    /// when no connection could be made for it. Without an answer (a timeout, a gateway's 5xx, or a
    /// caller that gave up) it may: see `compose::flush::send_one`. `asking` is called right before
    /// each such request goes out (there can be a second one, after old records were cleared).
    #[allow(clippy::too_many_arguments)]
    pub async fn submit_told(
        &self,
        identity_id: &str,
        email_id: &str,
        drafts_id: &str,
        sent_id: Option<&str>,
        held: Option<&Held>,
        protect: &[String],
        asking: &(dyn Fn() + Sync),
    ) -> std::result::Result<Submitted, SubmitFailure> {
        let answered = |error| SubmitFailure { error, done: true };
        let mut args =
            submission_args(&self.account_for(SUBMISSION_CAPABILITY), identity_id, email_id, drafts_id, sent_id);
        if let Some(held) = held {
            args["create"][CREATE_ID]["envelope"] = held.envelope();
        }
        let capabilities = [MAIL_CAPABILITY, SUBMISSION_CAPABILITY];
        asking();
        let mut responses = self.call_told(&capabilities, &[("EmailSubmission/set", args.clone())]).await?;
        if not_created_kind(response(&responses, "EmailSubmission/set").map_err(answered)?) == Some("overQuota") {
            let freed = self.prune_submissions(protect).await.unwrap_or(0);
            if freed == 0 {
                return Err(answered(Error::invalid(
                    "the server keeps a record of every message sent and its limit is reached; none could be cleared. Ask the administrator to raise the limit (maxSubmissions) or to clear old records",
                )));
            }
            asking();
            responses = self.call_told(&capabilities, &[("EmailSubmission/set", args)]).await?;
        }
        let set = response(&responses, "EmailSubmission/set").map_err(answered)?;
        let submission = match created_id(set) {
            Ok(id) => id,
            // The server answered, and the answer is no: the message was not sent. Whatever
            // the reason is called, the user has to see it and get the draft back; only a
            // rate limit is worth waiting out. A full list of records is not cured by waiting.
            Err(e) => {
                return Err(answered(match (not_created_kind(set), e) {
                    (Some("overQuota"), _) => Error::invalid(
                        "the server keeps a record of every message sent and its limit is still reached: ask the administrator to raise it (maxSubmissions)",
                    ),
                    (Some(kind), Error::Temporary { msg }) if kind != "rateLimit" => Error::invalid(msg),
                    (_, e) => e,
                }))
            }
        };
        // What the server did with the recipients, asked in a request of its own. When that
        // fails it is not known whether anything was sent: a temporary error, so the row stays
        // `submitting` and the next pass reads the record back (with its `deliveryStatus`).
        let delivery = match self.delivery_of(&submission).await {
            Ok(delivery) => delivery,
            Err(Error::Invalid { .. }) => {
                return Err(answered(Error::temporary(
                    "the server took the message but did not say what it did with the recipients",
                )))
            }
            Err(e) => return Err(answered(e)),
        };
        if delivery.none_accepted() {
            // Nothing was queued, yet the message was moved to Sent: put it back, drop the record.
            let _ = self.restore_draft(email_id, drafts_id).await;
            let _ = self.destroy_submissions(&[submission]).await;
            return Err(answered(Error::invalid(delivery.reason())));
        }
        // The move to Sent rides on the submission and can fail on its own. The message is
        // sent either way; a copy left marked as a draft is put right, as far as that goes.
        let moved = responses.iter().any(|(name, args)| name == "Email/set" && args["updated"].get(email_id).is_some());
        if !moved {
            let _ = self.unmark_draft(email_id).await;
        }
        Ok(Submitted { id: submission, refused: delivery.refused })
    }

    /// [`Connection::call`] for a request whose answer decides whether something happened on the
    /// server: a failure says whether the request may still be carried out. A method's error and a
    /// 401 are answers (nothing was done), and a request no connection could be made for never left;
    /// a timeout, a 5xx or an answer that is not JMAP say nothing.
    async fn call_told(
        &self,
        capabilities: &[&str],
        calls: &[(&str, Value)],
    ) -> std::result::Result<Vec<(String, Value)>, SubmitFailure> {
        let what = calls.first().map_or("request", |(name, _)| name);
        match self.send_calls_told(capabilities, calls, true).await {
            Ok(responses) => match responses.iter().find(|(name, _)| name == "error") {
                Some((_, args)) => Err(SubmitFailure { error: method_error(what, args), done: true }),
                None => Ok(responses),
            },
            Err((e, never_left)) => Err(SubmitFailure { done: never_left || super::is_unauthorized(&e), error: e }),
        }
    }

    /// Takes the draft mark off a message that was sent.
    pub(crate) async fn unmark_draft(&self, email_id: &str) -> Result<()> {
        let args = json!({ "accountId": self.account_id, "update": { email_id: { "keywords/$draft": null } } });
        self.call(&[MAIL_CAPABILITY], &[("Email/set", args)]).await.map(drop)
    }

    /// Whether a message the server holds is still a draft: how a send whose answer was lost
    /// is told from one that never arrived.
    pub async fn copy_state(&self, email_id: &str) -> Result<CopyState> {
        let args = json!({ "accountId": self.account_id, "ids": [email_id], "properties": ["keywords"] });
        let responses = self.call(&[MAIL_CAPABILITY], &[("Email/get", args)]).await?;
        let get = response(&responses, "Email/get")?;
        Ok(match get["list"].get(0) {
            None => CopyState::Gone,
            Some(email) if email["keywords"]["$draft"] == true => CopyState::Draft,
            Some(_) => CopyState::Sent,
        })
    }

    /// The Message-ID, In-Reply-To and References of a message; `None` when the server does
    /// not have it.
    pub async fn header_ids(&self, email_id: &str) -> Result<Option<HeaderIds>> {
        self.header_ids_in(&self.account_id, email_id).await
    }

    /// Like [`Connection::header_ids`], for a message of the account `account`.
    pub(super) async fn header_ids_in(&self, account: &str, email_id: &str) -> Result<Option<HeaderIds>> {
        let args = json!({
            "accountId": account,
            "ids": [email_id],
            "properties": ["messageId", "inReplyTo", "references"],
        });
        let responses = self.call(&[MAIL_CAPABILITY], &[("Email/get", args)]).await?;
        let get = response(&responses, "Email/get")?;
        Ok(get["list"].get(0).map(|email| HeaderIds {
            message_id: strings(&email["messageId"]).into_iter().next(),
            in_reply_to: strings(&email["inReplyTo"]),
            references: strings(&email["references"]),
        }))
    }

    /// The addresses in the delivery headers of a message (`Delivered-To`, then `X-Original-To`,
    /// then `Envelope-To`; each header newest first, as the server stores them), as the address
    /// the server's own delivery wrote there. Empty when the server has no such header or no
    /// such message. One small `Email/get`, made only when a reply or forward is started and
    /// the mail's To and Cc did not say which identity answers.
    pub async fn delivery_addresses(&self, email_id: &str) -> Result<Vec<String>> {
        Ok(self.delivery_addresses_strict(email_id).await?.unwrap_or_default())
    }

    /// Like [`Connection::delivery_addresses`], returning `None` when the server has no such
    /// message (so callers that must not fall back on a missing message can tell it apart from a
    /// message that simply carried no delivery header).
    pub async fn delivery_addresses_strict(&self, email_id: &str) -> Result<Option<Vec<String>>> {
        const HEADERS: [&str; 3] = ["Delivered-To", "X-Original-To", "Envelope-To"];
        let property = |name: &str| format!("header:{name}:asText:all");
        let args = json!({
            "accountId": self.account_id,
            "ids": [email_id],
            "properties": HEADERS.map(property),
        });
        let responses = self.call(&[MAIL_CAPABILITY], &[("Email/get", args)]).await?;
        let get = response(&responses, "Email/get")?;
        let Some(email) = get["list"].get(0) else { return Ok(None) };
        let texts: Vec<String> = HEADERS.iter().flat_map(|name| strings(&email[property(name)])).collect();
        Ok(Some(crate::compose::rules::delivery_addresses(&texts)))
    }

    /// The `To` and `Cc` recipients and the delivery-header addresses of `email_id`, in one small
    /// `Email/get`. `None` when the server has no such message. Used for unsubscribe-by-mail when
    /// the message is not in the local cache, so an uncached message can still be matched to the
    /// right identity without falling back blindly.
    pub async fn delivery_recipients(&self, email_id: &str) -> Result<Option<(Vec<Address>, Vec<String>)>> {
        const HEADERS: [&str; 3] = ["Delivered-To", "X-Original-To", "Envelope-To"];
        let property = |name: &str| format!("header:{name}:asText:all");
        let mut properties = vec!["to".to_string(), "cc".to_string()];
        properties.extend(HEADERS.map(property));
        let args = json!({
            "accountId": self.account_id,
            "ids": [email_id],
            "properties": properties,
        });
        let responses = self.call(&[MAIL_CAPABILITY], &[("Email/get", args)]).await?;
        let get = response(&responses, "Email/get")?;
        let Some(email) = get["list"].get(0) else { return Ok(None) };
        let mut recipients = Vec::new();
        for field in ["to", "cc"] {
            recipients.extend(email[field].as_array().into_iter().flatten().filter_map(|a| {
                let address = a["email"].as_str()?.to_string();
                Some(Address { name: a["name"].as_str().unwrap_or_default().to_string(), email: address })
            }));
        }
        let texts: Vec<String> = HEADERS.iter().flat_map(|name| strings(&email[property(name)])).collect();
        Ok(Some((recipients, crate::compose::rules::delivery_addresses(&texts))))
    }

    /// For each of these messages the other addresses it was sent to: its Cc and the addresses of its
    /// `Delivered-To` and `X-Original-To` headers (where the server writes the mailbox a Bcc or a list
    /// mail was delivered to). Only these properties are asked for, by id, in batches. A message the
    /// server no longer has is left out; one with none of them has an empty list. Used to tell which of
    /// the user's addresses a mail came to, so the headers of a cached window are fetched once.
    pub async fn receivers(&self, ids: &[String]) -> Result<Vec<(String, Vec<Address>)>> {
        const HEADERS: [&str; 2] = ["Delivered-To", "X-Original-To"];
        let property = |name: &str| format!("header:{name}:asText:all");
        let mut out = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(self.get_batch()) {
            let mut properties = vec!["id".to_string(), "cc".to_string()];
            properties.extend(HEADERS.map(property));
            let args = json!({ "accountId": self.account_id, "ids": chunk, "properties": properties });
            let responses = self.call(&[MAIL_CAPABILITY], &[("Email/get", args)]).await?;
            let get = response(&responses, "Email/get")?;
            for email in get["list"].as_array().into_iter().flatten() {
                let Some(id) = email["id"].as_str() else { continue };
                let mut found: Vec<Address> = email["cc"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| {
                        let address = a["email"].as_str()?.to_string();
                        Some(Address { name: a["name"].as_str().unwrap_or_default().to_string(), email: address })
                    })
                    .collect();
                let texts: Vec<String> = HEADERS.iter().flat_map(|name| strings(&email[property(name)])).collect();
                found.extend(
                    crate::compose::rules::delivery_addresses(&texts)
                        .into_iter()
                        .map(|email| Address { name: String::new(), email }),
                );
                out.push((id.to_string(), found));
            }
        }
        Ok(out)
    }

    /// For each of these messages whether its top content type says it is encrypted (`multipart/encrypted`,
    /// `application/pkcs7-mime`). Its own request, so that a server that refuses the header cannot disturb
    /// [`Connection::receivers`]. A message the server no longer has is left out.
    pub async fn encrypted_flags(&self, ids: &[String]) -> Result<Vec<(String, bool)>> {
        let property = "header:Content-Type:asText:all";
        let mut out = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(self.get_batch()) {
            let args = json!({ "accountId": self.account_id, "ids": chunk, "properties": ["id", property] });
            let responses = self.call(&[MAIL_CAPABILITY], &[("Email/get", args)]).await?;
            let get = response(&responses, "Email/get")?;
            for email in get["list"].as_array().into_iter().flatten() {
                let Some(id) = email["id"].as_str() else { continue };
                let content_type = strings(&email[property]).into_iter().next().unwrap_or_default();
                out.push((id.to_string(), crate::crypto::content_type_is_encrypted(&content_type)));
            }
        }
        Ok(out)
    }

    /// Marks the message a reply or forward was made from as answered or forwarded.
    pub async fn mark_source(&self, email_id: &str, forwarded: bool) -> Result<()> {
        let keyword = if forwarded { "$forwarded" } else { "$answered" };
        self.client.email_set_keyword(email_id, keyword, true).await.map(drop).map_err(from_jmap)
    }
}

// ---- reading answers ----

/// The responses of a request, or the reason it failed.
fn read_responses(what: &str, status: u16, body: &[u8], keep_errors: bool) -> Result<Vec<(String, Value)>> {
    if status == 401 {
        return Err(unauthorized(format!("{what}: HTTP {status}")));
    }
    if !(200..300).contains(&status) {
        return Err(Error::temporary(format!("{what}: HTTP {status}")));
    }
    let value: Value =
        serde_json::from_slice(body).map_err(|e| Error::temporary(format!("{what}: the answer is not JSON: {e}")))?;
    let mut out = Vec::new();
    for call in value["methodResponses"].as_array().into_iter().flatten() {
        let (name, args) = (call[0].as_str().unwrap_or_default(), &call[1]);
        if name == "error" && !keep_errors {
            return Err(method_error(what, args));
        }
        out.push((name.to_string(), args.clone()));
    }
    Ok(out)
}

/// A method that failed as a whole. What no retry cures is `Invalid`.
fn method_error(what: &str, args: &Value) -> Error {
    let kind = args["type"].as_str().unwrap_or("unknown");
    let detail = args["description"].as_str().filter(|d| !d.is_empty()).unwrap_or(kind);
    match kind {
        "forbidden" | "invalidArguments" | "requestTooLarge" => Error::invalid(format!("{what}: {detail}")),
        "stateMismatch" => super::errors::state_mismatch(format!("{what}: {detail}")),
        "accountNotFound" | "accountNotSupportedByMethod" => super::errors::no_account(format!("{what}: {detail}")),
        _ => Error::temporary(format!("{what} failed: {detail}")),
    }
}

pub(super) fn response<'a>(responses: &'a [(String, Value)], name: &str) -> Result<&'a Value> {
    responses
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, args)| args)
        .ok_or_else(|| Error::temporary(format!("the server's answer has no {name}")))
}

/// Set errors that trying again cannot cure.
const REFUSED_FOR_GOOD: [&str; 12] = [
    "forbidden",
    "invalidProperties",
    "invalidEmail",
    "invalidPatch",
    "tooLarge",
    "noRecipients",
    "tooManyRecipients",
    "forbiddenFrom",
    "forbiddenToSend",
    "forbiddenMailFrom",
    "blobNotFound",
    "tooManyKeywords",
];

/// A SetError object. The text is the server's own words, for the user to read.
const REFUSED_PREFIX: &str = "the server refused it: ";

/// Whether the error is the server refusing one object of a `/set` for good (a SetError of a kind in
/// [`REFUSED_FOR_GOOD`]), and not a method-level error or one made on this side.
pub(in crate::jmap) fn refused_for_good(e: &Error) -> bool {
    matches!(e, Error::Invalid { msg } if msg.starts_with(REFUSED_PREFIX))
}

pub(super) fn set_error(e: &Value) -> Error {
    let kind = e["type"].as_str().unwrap_or("unknown");
    let detail = e["description"].as_str().filter(|d| !d.is_empty()).unwrap_or(kind);
    // The server's own limit on a held message (7 days by default), whichever clock it was reckoned by.
    if detail.contains("hold time exceeds") {
        return Error::invalid("the server holds a message for seven days at most: choose an earlier time");
    }
    if REFUSED_FOR_GOOD.contains(&kind) {
        Error::invalid(format!("{REFUSED_PREFIX}{detail}"))
    } else {
        Error::temporary(format!("the server could not do it now: {detail}"))
    }
}

/// The error type the server gave for not creating the one object of a `/set`.
fn not_created_kind(set: &Value) -> Option<&str> {
    set["notCreated"].get(CREATE_ID)?["type"].as_str()
}

/// The id of the one object a `/set` created, or why it did not.
pub(super) fn created_id(set: &Value) -> Result<String> {
    if let Some(id) = set["created"][CREATE_ID]["id"].as_str() {
        return Ok(id.to_string());
    }
    match set["notCreated"].get(CREATE_ID) {
        Some(e) => Err(set_error(e)),
        None => Err(Error::temporary("the server's answer does not say whether it was created")),
    }
}

/// Whether a `/set` changed the object, or why not. An object that is gone is `Invalid` with
/// the message `gone`.
pub(super) fn updated(set: &Value, id: &str, gone: &str) -> Result<()> {
    if let Some(e) = set["notUpdated"].get(id) {
        return Err(if e["type"] == "notFound" { Error::invalid(gone) } else { set_error(e) });
    }
    match set["updated"].get(id) {
        Some(_) => Ok(()),
        None => Err(Error::temporary("the server's answer does not say whether it changed")),
    }
}

/// Whether a `/set` destroyed the object. One that is already gone is as good as destroyed.
pub(super) fn destroyed(set: &Value, id: &str) -> Result<()> {
    match set["notDestroyed"].get(id) {
        Some(e) if e["type"] != "notFound" => Err(set_error(e)),
        Some(_) => Ok(()),
        None if set["destroyed"].as_array().is_some_and(|ids| ids.iter().any(|d| d == id)) => Ok(()),
        None => Err(Error::temporary("the server's answer does not say whether it was deleted")),
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

/// Puts the identity whose address is `own` first and leaves the others in their order. Nothing
/// moves when none is (the login name need not be an address).
fn own_address_first(list: &mut [Identity], own: &str) {
    if let Some(at) = list.iter().position(|i| i.email.eq_ignore_ascii_case(own.trim())) {
        list[..=at].rotate_right(1);
    }
}

/// A display name as the From header wants it. Stalwart may hand back `Name <addr>` where only
/// the name belongs; used as it is the header would carry the address twice and the server
/// refuses the submission.
fn plain_name(name: &str, email: &str) -> String {
    let name = name.trim();
    let Some(open) = name.rfind('<').filter(|_| name.ends_with('>')) else { return name.to_string() };
    let inside = name[open + 1..name.len() - 1].trim();
    if !inside.eq_ignore_ascii_case(email.trim()) && !inside.contains('@') {
        return name.to_string();
    }
    name[..open].trim().trim_matches('"').trim().to_string()
}

fn identities_from(get: &Value) -> Vec<Identity> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let one = |i: &Value| {
        let (id, email) = (text(&i["id"]), text(&i["email"]));
        (!id.is_empty() && !email.is_empty()).then(|| Identity {
            id,
            name: plain_name(&text(&i["name"]), &email),
            email,
            signature: text(&i["textSignature"]),
            html_signature: text(&i["htmlSignature"]),
        })
    };
    get["list"].as_array().into_iter().flatten().filter_map(one).collect()
}

fn quotas_from(get: &Value) -> Vec<Quota> {
    let one = |q: &Value| {
        let name = q["name"].as_str().or_else(|| q["id"].as_str())?;
        Some(Quota {
            name: name.to_string(),
            resource: q["resourceType"].as_str().unwrap_or_default().to_string(),
            used: q["used"].as_u64().unwrap_or(0),
            limit: q["hardLimit"].as_u64(),
        })
    };
    get["list"].as_array().into_iter().flatten().filter_map(one).collect()
}

// ---- building requests ----

fn address_json(a: &Address) -> Value {
    if a.name.trim().is_empty() {
        json!({ "email": a.email.trim() })
    } else {
        json!({ "name": a.name.trim(), "email": a.email.trim() })
    }
}

/// The `Email` object that makes the server's copy of a draft: in Drafts, marked `$draft` and
/// `$seen`, the text and its HTML alternative, the files by their blobs. The server writes the
/// headers. A protected message never comes here (its finished bytes are imported as they are).
fn draft_json(
    draft: &Draft,
    quote: Option<&DraftQuote>,
    from: Option<&Identity>,
    (in_reply_to, references): (&[String], &[String]),
    drafts_id: &str,
) -> Value {
    // The original's own HTML stands in the quote only while the plain quote is unchanged.
    let quote =
        quote.filter(|q| !q.html.trim().is_empty() && crate::compose::html::quote_stands(&draft.body, &q.plain));
    let pictures: &[Attachment] = quote.map_or(&[], |q| q.inline.as_slice());
    // An HTML signature is drawn only while it says the text's words; one too large or too deep
    // to look at is not used at all (the text signature is drawn instead).
    let signature = from.and_then(|i| {
        (!i.html_signature.trim().is_empty()
            && !i.signature.trim().is_empty()
            && crate::compose::clean::quotable(&i.html_signature))
        .then(|| crate::compose::html::Signature { plain: &i.signature, html: &i.html_signature })
    });
    let html = crate::compose::html::body_html_with(
        &draft.body,
        crate::compose::html::Extras {
            quote: quote.map(|q| crate::compose::html::Quote { plain: &q.plain, html: &q.html }),
            signature,
            formats: &draft.formats,
        },
    );
    // The plain part shows the address of a link the user put over other words; the draft's own
    // text is not changed by it.
    let text = crate::compose::html::plain_with_links(&draft.body, &draft.formats, quote.map(|q| q.plain.as_str()));
    let mut email = json!({
        "mailboxIds": { drafts_id: true },
        "keywords": { "$draft": true, "$seen": true },
        "subject": draft.subject,
        "bodyValues": { "text": { "value": text }, "html": { "value": html } },
    });
    if let Some(identity) = from {
        email["from"] = json!([address_json(&Address { name: identity.name.clone(), email: identity.email.clone() })]);
    }
    for (key, list) in [("to", &draft.to), ("cc", &draft.cc), ("bcc", &draft.bcc)] {
        if !list.is_empty() {
            email[key] = list.iter().map(address_json).collect();
        }
    }
    if !in_reply_to.is_empty() {
        email["inReplyTo"] = json!(in_reply_to);
    }
    if !references.is_empty() {
        email["references"] = json!(references);
    }
    // Gmail needs both versions to fold the quoted history behind its "..." button: the text,
    // and the HTML with the pictures it shows in a related part of its own.
    let text = json!({ "partId": "text", "type": "text/plain" });
    let html = json!({ "partId": "html", "type": "text/html" });
    let html = if pictures.is_empty() {
        html
    } else {
        let pictures = pictures.iter().map(|a| {
            let mut part = json!({ "blobId": a.blob_id, "type": a.mime_type, "disposition": "inline" });
            if let Some(cid) = &a.content_id {
                part["cid"] = json!(cid);
            }
            if !a.name.is_empty() {
                part["name"] = json!(a.name);
            }
            part
        });
        json!({ "type": "multipart/related", "subParts": std::iter::once(html).chain(pictures).collect::<Vec<_>>() })
    };
    let content = json!({ "type": "multipart/alternative", "subParts": [text, html] });
    email["bodyStructure"] = if draft.attachments.is_empty() {
        content
    } else {
        let files = draft.attachments.iter().map(|a| {
            let mut part = json!({ "blobId": a.blob_id, "type": a.mime_type, "disposition": "attachment" });
            if !a.name.is_empty() {
                part["name"] = json!(a.name);
            }
            part
        });
        json!({ "type": "multipart/mixed", "subParts": std::iter::once(content).chain(files).collect::<Vec<_>>() })
    };
    email
}

/// A JSON Pointer segment.
pub(super) fn pointer_segment(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}

/// The `EmailSubmission/set` that sends a message and, when it is accepted, takes it out of
/// Drafts (into Sent when there is one) and clears `$draft`.
pub(super) fn submission_args(
    account_id: &str,
    identity_id: &str,
    email_id: &str,
    drafts_id: &str,
    sent_id: Option<&str>,
) -> Value {
    let mut update = Map::new();
    update.insert("keywords/$draft".into(), Value::Null);
    if let Some(sent) = sent_id {
        update.insert(format!("mailboxIds/{}", pointer_segment(drafts_id)), Value::Null);
        update.insert(format!("mailboxIds/{}", pointer_segment(sent)), json!(true));
    }
    json!({
        "accountId": account_id,
        "create": { CREATE_ID: { "identityId": identity_id, "emailId": email_id } },
        "onSuccessUpdateEmail": { format!("#{CREATE_ID}"): update },
    })
}

#[cfg(test)]
mod hold_tests {
    use super::*;

    #[test]
    fn a_hold_the_server_finds_too_long_is_told_plainly() {
        let e = json!({"type": "forbiddenMailFrom", "description": "Server rejected MAIL-FROM: 501 5.5.4 Requested hold time exceeds maximum of 604800 seconds."});
        assert!(matches!(set_error(&e), Error::Invalid { msg } if msg.contains("seven days") && !msg.contains("501")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Attachment;

    fn draft() -> Draft {
        Draft {
            id: "d1".into(),
            identity_id: "i1".into(),
            to: vec![Address { name: "Bo".into(), email: "bo@x.org".into() }],
            cc: Vec::new(),
            bcc: vec![Address { name: String::new(), email: "hid@x.org".into() }],
            subject: "Hello".into(),
            body: "Text\n".into(),
            attachments: Vec::new(),
            source_message_id: None,
            is_forward: false,
            server_id: None,
            send_error: None,
            updated_at: 0,
            protection: Default::default(),
            formats: Vec::new(),
            edited: false,
        }
    }

    fn ident() -> Identity {
        Identity {
            id: "i1".into(),
            name: "Me".into(),
            email: "me@x.org".into(),
            signature: String::new(),
            html_signature: String::new(),
        }
    }

    #[test]
    fn a_draft_is_made_in_drafts_with_text_and_html() {
        let email = draft_json(&draft(), None, Some(&ident()), (&[], &[]), "mb4");
        assert_eq!(email["mailboxIds"], json!({ "mb4": true }));
        assert_eq!(email["keywords"], json!({ "$draft": true, "$seen": true }));
        assert_eq!(email["from"], json!([{ "name": "Me", "email": "me@x.org" }]));
        assert_eq!(email["to"], json!([{ "name": "Bo", "email": "bo@x.org" }]));
        assert_eq!(email["bcc"], json!([{ "email": "hid@x.org" }]));
        assert_eq!(email["subject"], "Hello");
        assert_eq!(email["bodyValues"]["text"]["value"], "Text\n");
        // Gmail's own markup, so its "..." folds the quoted history.
        assert_eq!(email["bodyValues"]["html"]["value"], "<div dir=\"ltr\">Text</div>");
        assert_eq!(
            email["bodyStructure"],
            json!({ "type": "multipart/alternative", "subParts": [
                { "partId": "text", "type": "text/plain" },
                { "partId": "html", "type": "text/html" },
            ]})
        );
        // Nothing that is empty is sent.
        for key in ["cc", "inReplyTo", "references"] {
            assert!(email.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn files_go_in_by_blob_and_an_answer_carries_the_ids() {
        let mut d = draft();
        d.attachments = vec![
            Attachment {
                blob_id: "b1".into(),
                name: "a.pdf".into(),
                mime_type: "application/pdf".into(),
                size: 3,
                content_id: None,
                is_inline: false,
            },
            Attachment {
                blob_id: "b2".into(),
                name: String::new(),
                mime_type: "image/png".into(),
                size: 3,
                content_id: Some("c".into()),
                is_inline: true,
            },
        ];
        let (in_reply_to, references) = (vec!["m1@x".to_string()], vec!["m0@x".to_string(), "m1@x".to_string()]);
        let email = draft_json(&d, None, None, (&in_reply_to, &references), "mb4");
        assert!(email.get("from").is_none());
        assert_eq!(email["inReplyTo"], json!(["m1@x"]));
        assert_eq!(email["references"], json!(["m0@x", "m1@x"]));
        assert_eq!(email["bodyValues"]["text"]["value"], "Text\n");
        assert_eq!(email["bodyValues"]["html"]["value"], "<div dir=\"ltr\">Text</div>");
        assert_eq!(
            email["bodyStructure"],
            json!({ "type": "multipart/mixed", "subParts": [
                { "type": "multipart/alternative", "subParts": [
                    { "partId": "text", "type": "text/plain" },
                    { "partId": "html", "type": "text/html" },
                ]},
                { "blobId": "b1", "type": "application/pdf", "disposition": "attachment", "name": "a.pdf" },
                { "blobId": "b2", "type": "image/png", "disposition": "attachment" },
            ]})
        );
    }

    #[test]
    fn an_html_signature_too_deep_or_too_large_is_drawn_as_text() {
        let mut who = ident();
        who.signature = "Me\nAcme".into();
        who.html_signature = "<div>".repeat(100_000);
        let d = Draft { body: "Hi\n\n-- \nMe\nAcme".into(), ..draft() };
        let start = std::time::Instant::now();
        let email = draft_json(&d, None, Some(&who), (&[], &[]), "mb4");
        assert!(start.elapsed() < std::time::Duration::from_secs(1), "{:?}", start.elapsed());
        let html = email["bodyValues"]["html"]["value"].as_str().unwrap_or_default().to_string();
        assert!(!html.contains("<div><div>"), "{html:.120}");
        assert!(html.contains("Me<br>Acme"), "{html}");
        // A small one is used as it is.
        let mut who = ident();
        who.signature = "Me\nAcme".into();
        who.html_signature = "<b>Me</b><br>Acme".into();
        let email = draft_json(&d, None, Some(&who), (&[], &[]), "mb4");
        let html = email["bodyValues"]["html"]["value"].as_str().unwrap_or_default().to_string();
        assert!(html.contains("<b>Me</b><br>Acme"), "{html}");
    }

    #[test]
    fn the_pictures_of_a_quote_sit_in_a_related_part_around_the_html_as_gmail_writes_them() {
        let mut d = draft();
        let quote = DraftQuote {
            html: "<p>Hi</p><img src=\"cid:c\">".into(),
            plain: "\n\nOn Fri, Jan 2, 2026 at 3:03 AM Ann <ann@x.org> wrote:\n> Hi".into(),
            inline: vec![Attachment {
                blob_id: "p1".into(),
                name: "logo.png".into(),
                mime_type: "image/png".into(),
                size: 3,
                content_id: Some("c".into()),
                is_inline: true,
            }],
        };
        d.body = format!("Thanks{}", quote.plain);
        d.attachments = vec![Attachment {
            blob_id: "b1".into(),
            name: "a.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 3,
            content_id: None,
            is_inline: false,
        }];
        let email = draft_json(&d, Some(&quote), Some(&ident()), (&[], &[]), "mb4");
        assert_eq!(
            email["bodyStructure"],
            json!({ "type": "multipart/mixed", "subParts": [
                { "type": "multipart/alternative", "subParts": [
                    { "partId": "text", "type": "text/plain" },
                    { "type": "multipart/related", "subParts": [
                        { "partId": "html", "type": "text/html" },
                        { "blobId": "p1", "type": "image/png", "disposition": "inline", "cid": "c", "name": "logo.png" },
                    ]},
                ]},
                { "blobId": "b1", "type": "application/pdf", "disposition": "attachment", "name": "a.pdf" },
            ]})
        );
        // The pictures travel only while the plain quote they were made against still stands.
        let changed = Draft { body: format!("Mine{}> my words", quote.plain.trim_end_matches("> Hi")), ..d.clone() };
        let email = draft_json(&changed, Some(&quote), Some(&ident()), (&[], &[]), "mb4");
        assert_eq!(
            email["bodyStructure"]["subParts"][0]["subParts"][1],
            json!({ "partId": "html", "type": "text/html" })
        );
    }

    #[test]
    fn the_submission_moves_the_message_to_sent_and_clears_the_draft_flag() {
        let args = submission_args("a1", "i1", "e9", "mb4", Some("mb5"));
        assert_eq!(args["create"]["new"], json!({ "identityId": "i1", "emailId": "e9" }));
        assert_eq!(
            args["onSuccessUpdateEmail"]["#new"],
            json!({ "keywords/$draft": null, "mailboxIds/mb4": null, "mailboxIds/mb5": true })
        );
        // Without a Sent mailbox the message stays where it is, but is no longer a draft.
        let args = submission_args("a1", "i1", "e9", "mb4", None);
        assert_eq!(args["onSuccessUpdateEmail"]["#new"], json!({ "keywords/$draft": null }));
        // An id with a slash cannot break the pointer.
        let args = submission_args("a1", "i1", "e9", "a/b", Some("c~d"));
        assert!(args["onSuccessUpdateEmail"]["#new"].get("mailboxIds/a~1b").is_some());
        assert!(args["onSuccessUpdateEmail"]["#new"].get("mailboxIds/c~0d").is_some());
    }

    #[test]
    fn a_created_object_gives_its_id_and_a_refusal_its_kind() {
        let ok = json!({ "created": { "new": { "id": "e5" } } });
        assert_eq!(created_id(&ok).unwrap(), "e5");
        for kind in ["invalidEmail", "tooLarge", "forbiddenFrom", "noRecipients", "blobNotFound"] {
            let e = created_id(&json!({ "notCreated": { "new": { "type": kind, "description": "why" } } }));
            assert!(matches!(&e, Err(Error::Invalid { msg }) if msg.contains("why")), "{kind}: {e:?}");
        }
        for kind in ["overQuota", "rateLimit", "serverFail"] {
            let e = created_id(&json!({ "notCreated": { "new": { "type": kind } } }));
            assert!(matches!(&e, Err(Error::Temporary { msg }) if msg.contains(kind)), "{kind}: {e:?}");
        }
        assert!(matches!(created_id(&json!({})), Err(Error::Temporary { .. })));
    }

    #[test]
    fn answers_keep_their_kind_of_failure() {
        use super::super::is_unauthorized;
        assert!(is_unauthorized(&read_responses("x", 401, b"", false).unwrap_err()));
        let e = read_responses("x", 503, b"", false).unwrap_err();
        assert!(matches!(e, Error::Temporary { .. }) && !is_unauthorized(&e));
        assert!(matches!(read_responses("x", 200, b"<html>", false), Err(Error::Temporary { .. })));
        let method = |kind: &str| json!({ "methodResponses": [["error", { "type": kind }, "c0"]] }).to_string();
        assert!(matches!(read_responses("x", 200, method("forbidden").as_bytes(), false), Err(Error::Invalid { .. })));
        assert!(matches!(
            read_responses("x", 200, method("serverFail").as_bytes(), false),
            Err(Error::Temporary { .. })
        ));
        let two = json!({ "methodResponses": [["A/set", { "n": 1 }, "c0"], ["B/set", { "n": 2 }, "c0"]] });
        let got = read_responses("x", 200, two.to_string().as_bytes(), false).unwrap();
        assert_eq!(response(&got, "B/set").unwrap()["n"], 2);
        assert!(response(&got, "C/set").is_err());
    }

    #[test]
    fn identities_need_an_id_and_an_address() {
        let get = json!({ "list": [
            { "id": "i1", "name": "Me", "email": "me@x.org", "textSignature": "Bye", "htmlSignature": "<b>Bye</b>" },
            { "id": "i2", "email": "alias@x.org" },
            { "id": "i3", "name": "No address" },
        ]});
        let got = identities_from(&get);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].signature.as_str(), got[1].name.as_str()), ("Bye", ""));
        assert_eq!((got[0].html_signature.as_str(), got[1].html_signature.as_str()), ("<b>Bye</b>", ""));
    }

    #[test]
    fn a_name_that_carries_its_address_is_cut_back_to_the_name() {
        assert_eq!(plain_name("Ann Lee <ann@x.org>", "ann@x.org"), "Ann Lee");
        assert_eq!(plain_name("\"Lee, Ann\" <ann@x.org>", "ann@x.org"), "Lee, Ann");
        assert_eq!(plain_name("<ann@x.org>", "ann@x.org"), "");
        assert_eq!(plain_name("Ann (work)", "ann@x.org"), "Ann (work)");
        assert_eq!(plain_name("  Ann  ", "ann@x.org"), "Ann");
    }

    #[test]
    fn the_users_own_identity_comes_first_and_the_rest_keep_their_order() {
        let id = |n: &str, e: &str| Identity {
            id: n.into(),
            name: String::new(),
            email: e.into(),
            signature: String::new(),
            html_signature: String::new(),
        };
        let mut list = vec![id("g", "team@x.org"), id("a", "alias@x.org"), id("m", "Me@x.org")];
        own_address_first(&mut list, "me@x.org");
        assert_eq!(list.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["m", "g", "a"]);
        own_address_first(&mut list, "someone-else");
        assert_eq!(list[0].id, "m");
    }

    #[test]
    fn an_update_is_told_from_a_refusal_and_a_vanished_object() {
        assert!(updated(&json!({"updated": {"e1": null}}), "e1", "gone").is_ok());
        assert!(updated(&json!({"updated": {"e1": {"sequence": 2}}}), "e1", "gone").is_ok());
        let gone = updated(&json!({"notUpdated": {"e1": {"type": "notFound"}}}), "e1", "it is gone").unwrap_err();
        assert_eq!(gone, Error::invalid("it is gone"));
        let refused = updated(&json!({"notUpdated": {"e1": {"type": "invalidPatch", "description": "no"}}}), "e1", "g");
        assert!(matches!(refused, Err(Error::Invalid { .. })));
        assert!(matches!(updated(&json!({}), "e1", "g"), Err(Error::Temporary { .. })));
    }

    #[test]
    fn a_delete_of_an_object_that_is_gone_is_done() {
        assert!(destroyed(&json!({"destroyed": ["e1"]}), "e1").is_ok());
        assert!(destroyed(&json!({"notDestroyed": {"e1": {"type": "notFound"}}}), "e1").is_ok());
        let refused = destroyed(&json!({"notDestroyed": {"e1": {"type": "forbidden"}}}), "e1");
        assert!(matches!(refused, Err(Error::Invalid { .. })));
        assert!(matches!(destroyed(&json!({}), "e1"), Err(Error::Temporary { .. })));
    }

    #[test]
    fn quotas_name_what_is_counted() {
        let get = json!({ "list": [
            { "id": "q1", "name": "Storage", "resourceType": "octets", "used": 5, "hardLimit": 100 },
            { "id": "q2", "resourceType": "count", "used": 2 },
        ]});
        let got = quotas_from(&get);
        assert_eq!(got[0], Quota { name: "Storage".into(), resource: "octets".into(), used: 5, limit: Some(100) });
        assert_eq!(got[1], Quota { name: "q2".into(), resource: "count".into(), used: 2, limit: None });
    }
}
