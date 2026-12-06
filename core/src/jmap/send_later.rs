//! Messages the server holds back, and the sender identities' own requests.
//!
//! A held message is an `EmailSubmission` whose envelope carries `HOLDFOR` or `HOLDUNTIL` (the
//! values are strings; Stalwart takes at most seven days). While it is `pending` it can be
//! cancelled; destroying the submission does not stop it. What Stalwart does at the moment of
//! the submission, not at the release, is the move out of Drafts that rides on it, so a
//! cancelled message has to be put back by the client (`restore_draft`).

use chrono::DateTime;
use serde_json::{json, Map, Value};

use super::{
    send::{created_id, destroyed, response, set_error, updated},
    Connection, MAIL_CAPABILITY,
};
use crate::{compose::rules::iso_utc, Error, Result};

const SUBMISSION_CAPABILITY: &str = "urn:ietf:params:jmap:submission";

/// The most the server holds a message back: seven days, in seconds.
pub const MAX_HOLD_SECS: u32 = 604_800;

/// When the server lets a message go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hold {
    /// This many seconds from now.
    For(u32),
    /// At this time (Unix seconds).
    Until(i64),
    /// Not held: the envelope is spelled out and the server sends at once.
    Immediate,
}

/// A submission with an envelope of its own, which is how the hold is asked for. The server
/// needs the sender and every recipient spelled out there.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    pub from: String,
    pub to: Vec<String>,
    pub hold: Hold,
}

impl Held {
    pub(super) fn envelope(&self) -> Value {
        let parameter = match self.hold {
            Hold::For(secs) => json!({ "HOLDFOR": secs.to_string() }),
            Hold::Until(at) => json!({ "HOLDUNTIL": iso_utc(at) }),
            Hold::Immediate => Value::Null,
        };
        let recipients: Vec<Value> = self.to.iter().map(|email| json!({ "email": email })).collect();
        json!({ "mailFrom": { "email": self.from, "parameters": parameter }, "rcptTo": recipients })
    }
}

/// Where a submission stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Undo {
    /// Held back: it can still be cancelled.
    Pending,
    /// Out of the server's hands (sent, or failed: the delivery status says which).
    Final,
    /// Taken back: it will never be sent.
    Canceled,
}

/// What the server says about one submission.
#[derive(Debug, Clone, PartialEq)]
pub struct SubmissionInfo {
    pub id: String,
    pub email_id: String,
    pub identity_id: String,
    pub undo: Undo,
    /// When it is or was released, Unix seconds.
    pub send_at: i64,
    /// What the server did with the recipients: a `final` record none of whose recipients was
    /// accepted is a message that was not sent.
    pub delivery: Delivery,
}

/// A recipient the server refused while it took a message (RCPT TO), with its own reply.
#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    pub address: String,
    /// The server's SMTP reply, such as "550 5.1.1 Mailbox does not exist." Not a secret.
    pub reply: String,
}

/// What the server says it did with the recipients of a submission (`deliveryStatus`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Delivery {
    pub refused: Vec<Refused>,
    /// How many were not refused (accepted, queued or delivered).
    pub accepted: usize,
}

impl Delivery {
    /// Reads the `deliveryStatus` map. A recipient is refused when the server says `delivered:
    /// "no"` or its reply is a 5xx; a server that says nothing has refused nothing.
    pub fn from_status(status: &Value) -> Delivery {
        let mut out = Delivery::default();
        for (address, one) in status.as_object().into_iter().flatten() {
            let reply = one["smtpReply"].as_str().unwrap_or_default().trim();
            if one["delivered"] == "no" || reply.starts_with('5') {
                out.refused.push(Refused { address: address.clone(), reply: reply.to_string() });
            } else {
                out.accepted += 1;
            }
        }
        out
    }

    /// Every recipient was refused: nothing is queued, and the message is not sent.
    pub fn none_accepted(&self) -> bool {
        self.accepted == 0 && !self.refused.is_empty()
    }

    /// The reason the user reads: the server's own words per address.
    pub fn reason(&self) -> String {
        let each: Vec<String> = self
            .refused
            .iter()
            .map(|r| if r.reply.is_empty() { r.address.clone() } else { format!("{}: {}", r.address, r.reply) })
            .collect();
        let who = if each.len() == 1 { "the recipient" } else { "any recipient" };
        format!("the server did not accept {who}, so nothing was sent: {}", each.join("; "))
    }
}

/// What one held message looks like to the user.
#[derive(Debug, Clone, PartialEq)]
pub struct EmailSummary {
    pub id: String,
    pub subject: String,
    /// To, then Cc, then Bcc.
    pub recipients: Vec<String>,
}

/// An identity with everything the server says about it.
#[derive(Debug, Clone, PartialEq)]
pub struct IdentityFull {
    pub id: String,
    pub name: String,
    pub email: String,
    /// The Reply-To addresses, joined with ", ".
    pub reply_to: String,
    pub signature: String,
    /// The signature as HTML, as the server holds it (never written by the app).
    pub html_signature: String,
    pub may_delete: bool,
}

const SUBMISSION_PROPERTIES: [&str; 6] = ["emailId", "identityId", "undoStatus", "sendAt", "id", "deliveryStatus"];

impl Connection {
    /// The submissions that match `filter`, with their state. A message that was submitted
    /// more than once (cancelled and sent again) has one entry for each.
    async fn submissions_where(&self, filter: Value) -> Result<Vec<SubmissionInfo>> {
        let account = self.account_for(SUBMISSION_CAPABILITY);
        let query = json!({ "accountId": account, "filter": filter });
        let get = json!({
            "accountId": account,
            "#ids": { "resultOf": "c0", "name": "EmailSubmission/query", "path": "/ids" },
            "properties": SUBMISSION_PROPERTIES,
        });
        let calls = [("EmailSubmission/query", query), ("EmailSubmission/get", get)];
        let responses = self.call(&[MAIL_CAPABILITY, SUBMISSION_CAPABILITY], &calls).await?;
        Ok(submissions_from(response(&responses, "EmailSubmission/get")?))
    }

    /// What the server did with the recipients of one submission. A submission the server no
    /// longer has says nothing (no refusals).
    pub async fn delivery_of(&self, submission_id: &str) -> Result<Delivery> {
        let args = json!({
            "accountId": self.account_for(SUBMISSION_CAPABILITY),
            "ids": [submission_id],
            "properties": ["deliveryStatus"],
        });
        let responses = self.call(&[MAIL_CAPABILITY, SUBMISSION_CAPABILITY], &[("EmailSubmission/get", args)]).await?;
        let get = response(&responses, "EmailSubmission/get")?;
        Ok(Delivery::from_status(&get["list"][0]["deliveryStatus"]))
    }

    /// Destroys submission records (the ones that can no longer be cancelled: destroying a
    /// pending one does not stop the message). Records that are gone already do not matter.
    pub async fn destroy_submissions(&self, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let args = json!({ "accountId": self.account_for(SUBMISSION_CAPABILITY), "destroy": ids });
        let responses = self.call(&[MAIL_CAPABILITY, SUBMISSION_CAPABILITY], &[("EmailSubmission/set", args)]).await?;
        response(&responses, "EmailSubmission/set").map(drop)
    }

    /// Removes the finished records (sent or cancelled) of one message, which the app has no
    /// more use for once it has seen the message through. Best effort for the caller.
    pub async fn destroy_finished_submissions_of(&self, email_id: &str) -> Result<()> {
        let finished: Vec<String> = self
            .submissions_of(email_id)
            .await?
            .into_iter()
            .filter(|s| s.undo != Undo::Pending)
            .map(|s| s.id)
            .collect();
        self.destroy_submissions(&finished).await
    }

    /// Removes finished records (sent, refused or cancelled; never a pending one) to make room under the
    /// server's `maxSubmissions`, oldest first, except those of the messages in `protect` (copies
    /// of messages the app is still settling: the record is the proof that one was sent). Takes at
    /// most 200 at a time. Returns how many were removed.
    pub async fn prune_submissions(&self, protect: &[String]) -> Result<usize> {
        let account = self.account_for(SUBMISSION_CAPABILITY);
        // Every record is read (page by page), so the oldest really go first. A pending one is a
        // message still to leave and is never removed; a cancelled one only when its message is
        // not protected (then nothing here relies on it to stop the message going again).
        const PAGE: usize = 500;
        let mut seen: Vec<SubmissionInfo> = Vec::new();
        for page in 0..20 {
            let calls = [
                (
                    "EmailSubmission/query",
                    json!({ "accountId": account, "filter": {}, "position": page * PAGE, "limit": PAGE }),
                ),
                (
                    "EmailSubmission/get",
                    json!({
                        "accountId": account,
                        "#ids": { "resultOf": "c0", "name": "EmailSubmission/query", "path": "/ids" },
                        "properties": ["id", "emailId", "undoStatus", "sendAt"],
                    }),
                ),
            ];
            let responses = self.call(&[MAIL_CAPABILITY, SUBMISSION_CAPABILITY], &calls).await?;
            let list = submissions_from(response(&responses, "EmailSubmission/get")?);
            let count = list.len();
            let before = seen.len();
            for s in list {
                if !seen.iter().any(|known| known.id == s.id) {
                    seen.push(s);
                }
            }
            if count < PAGE || seen.len() == before {
                break;
            }
        }
        let mut found: Vec<(i64, String)> = seen
            .into_iter()
            .filter(|s| s.undo != Undo::Pending && !s.email_id.is_empty() && !protect.contains(&s.email_id))
            .map(|s| (s.send_at, s.id))
            .collect();
        // The server cannot sort by time: the oldest go first.
        found.sort();
        let ids: Vec<String> = found.into_iter().take(200).map(|(_, id)| id).collect();
        self.destroy_submissions(&ids).await?;
        Ok(ids.len())
    }

    /// Every submission of this message, held, sent or cancelled: how a send whose answer was
    /// lost is settled.
    pub async fn submissions_of(&self, email_id: &str) -> Result<Vec<SubmissionInfo>> {
        self.submissions_where(json!({ "emailIds": [email_id] })).await
    }

    /// The submissions the server holds back now (not sorted: the server cannot sort by time).
    pub async fn pending_submissions(&self) -> Result<Vec<SubmissionInfo>> {
        self.submissions_where(json!({ "undoStatus": "pending" })).await
    }

    /// The pending submissions made as one identity.
    pub async fn pending_submissions_of_identity(&self, identity_id: &str) -> Result<Vec<SubmissionInfo>> {
        self.submissions_where(json!({ "undoStatus": "pending", "identityIds": [identity_id] })).await
    }

    /// One submission; `None` when the server has none with this id.
    pub async fn submission(&self, id: &str) -> Result<Option<SubmissionInfo>> {
        let args = json!({
            "accountId": self.account_for(SUBMISSION_CAPABILITY),
            "ids": [id],
            "properties": SUBMISSION_PROPERTIES,
        });
        let responses = self.call(&[MAIL_CAPABILITY, SUBMISSION_CAPABILITY], &[("EmailSubmission/get", args)]).await?;
        Ok(submissions_from(response(&responses, "EmailSubmission/get")?).into_iter().next())
    }

    /// Takes a held message back: it will not be sent. One that has left already is
    /// `Error::Invalid`. Destroying the submission would not do this: the message would still go.
    pub async fn cancel_submission(&self, id: &str) -> Result<()> {
        let args = json!({
            "accountId": self.account_for(SUBMISSION_CAPABILITY),
            "update": { id: { "undoStatus": "canceled" } },
        });
        let responses = self.call(&[MAIL_CAPABILITY, SUBMISSION_CAPABILITY], &[("EmailSubmission/set", args)]).await?;
        let set = response(&responses, "EmailSubmission/set")?;
        if let Some(e) = set["notUpdated"].get(id) {
            return Err(match e["type"].as_str() {
                Some("cannotUnsend") => Error::invalid("too late: the server has already sent it"),
                Some("notFound") => Error::invalid("the server holds no such message"),
                _ => set_error(e),
            });
        }
        match set["updated"].get(id) {
            Some(_) => Ok(()),
            None => Err(Error::temporary("the server's answer does not say whether it was cancelled")),
        }
    }

    /// Makes a message that was handed over a draft again: back in Drafts and marked `$draft`
    /// (and so out of Sent, where the submission put it). A message the server no longer has is
    /// `Error::Invalid`.
    pub async fn restore_draft(&self, email_id: &str, drafts_id: &str) -> Result<()> {
        let patch = json!({ "mailboxIds": { drafts_id: true }, "keywords/$draft": true });
        let args = json!({ "accountId": self.account_id, "update": { email_id: patch } });
        let responses = self.call(&[MAIL_CAPABILITY], &[("Email/set", args)]).await?;
        updated(response(&responses, "Email/set")?, email_id, "the message is gone from the server")
    }

    /// The subject and the recipients of messages, for the list of what is held back.
    pub async fn email_summaries(&self, ids: &[String]) -> Result<Vec<EmailSummary>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let args = json!({ "accountId": self.account_id, "ids": ids, "properties": ["subject", "to", "cc", "bcc"] });
        let responses = self.call(&[MAIL_CAPABILITY], &[("Email/get", args)]).await?;
        let get = response(&responses, "Email/get")?;
        let addresses = |email: &Value, key: &str| -> Vec<String> {
            let list = email[key].as_array().into_iter().flatten();
            list.filter_map(|a| a["email"].as_str().map(str::to_string)).collect()
        };
        Ok(get["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|email| {
                Some(EmailSummary {
                    id: email["id"].as_str()?.to_string(),
                    subject: email["subject"].as_str().unwrap_or_default().to_string(),
                    recipients: ["to", "cc", "bcc"].iter().flat_map(|key| addresses(email, key)).collect(),
                })
            })
            .collect())
    }

    // ---- identities ----

    /// The identities with all that can be changed, in the server's order.
    pub async fn identities_full(&self) -> Result<Vec<IdentityFull>> {
        let args = json!({
            "accountId": self.account_for(SUBMISSION_CAPABILITY),
            "properties": ["name", "email", "replyTo", "textSignature", "htmlSignature", "mayDelete"],
        });
        let responses = self.call(&[SUBMISSION_CAPABILITY], &[("Identity/get", args)]).await?;
        Ok(identities_full_from(response(&responses, "Identity/get")?))
    }

    /// Makes an identity. Only these fields are sent: the HTML signature stays what it is.
    pub async fn identity_create(
        &self,
        name: &str,
        email: &str,
        reply_to: &[String],
        signature: &str,
    ) -> Result<String> {
        let mut identity = json!({ "name": name, "email": email, "textSignature": signature });
        if !reply_to.is_empty() {
            identity["replyTo"] = reply_to_json(reply_to);
        }
        let args = json!({
            "accountId": self.account_for(SUBMISSION_CAPABILITY),
            "create": { super::send::CREATE_ID: identity },
        });
        let responses = self.call(&[SUBMISSION_CAPABILITY], &[("Identity/set", args)]).await?;
        created_id(response(&responses, "Identity/set")?)
    }

    /// Changes an identity: `patch` holds only `name`, `replyTo` and `textSignature` (the server
    /// refuses the address and `mayDelete`, and the HTML signature is not ours).
    pub async fn identity_update(&self, id: &str, patch: Map<String, Value>) -> Result<()> {
        let args = json!({
            "accountId": self.account_for(SUBMISSION_CAPABILITY),
            "update": { id: Value::Object(patch) },
        });
        let responses = self.call(&[SUBMISSION_CAPABILITY], &[("Identity/set", args)]).await?;
        updated(response(&responses, "Identity/set")?, id, "this sender no longer exists")
    }

    pub async fn identity_destroy(&self, id: &str) -> Result<()> {
        let args = json!({ "accountId": self.account_for(SUBMISSION_CAPABILITY), "destroy": [id] });
        let responses = self.call(&[SUBMISSION_CAPABILITY], &[("Identity/set", args)]).await?;
        destroyed(response(&responses, "Identity/set")?, id)
    }
}

/// `replyTo` as the server takes it: a list of addresses.
pub fn reply_to_json(addresses: &[String]) -> Value {
    addresses.iter().map(|email| json!({ "email": email })).collect()
}

fn submissions_from(get: &Value) -> Vec<SubmissionInfo> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let one = |s: &Value| {
        let id = s["id"].as_str().filter(|id| !id.is_empty())?;
        let undo = match s["undoStatus"].as_str() {
            Some("pending") => Undo::Pending,
            Some("canceled") => Undo::Canceled,
            _ => Undo::Final,
        };
        let send_at =
            s["sendAt"].as_str().and_then(|t| DateTime::parse_from_rfc3339(t).ok()).map_or(0, |t| t.timestamp());
        Some(SubmissionInfo {
            id: id.to_string(),
            email_id: text(&s["emailId"]),
            identity_id: text(&s["identityId"]),
            undo,
            send_at,
            delivery: Delivery::from_status(&s["deliveryStatus"]),
        })
    };
    get["list"].as_array().into_iter().flatten().filter_map(one).collect()
}

fn identities_full_from(get: &Value) -> Vec<IdentityFull> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let one = |i: &Value| {
        let (id, email) = (text(&i["id"]), text(&i["email"]));
        if id.is_empty() || email.is_empty() {
            return None;
        }
        let reply_to: Vec<String> = i["replyTo"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a["email"].as_str().map(str::to_string))
            .collect();
        Some(IdentityFull {
            id,
            name: text(&i["name"]),
            email,
            reply_to: reply_to.join(", "),
            signature: text(&i["textSignature"]),
            html_signature: text(&i["htmlSignature"]),
            // A server that does not say lets the user try: it refuses by itself.
            may_delete: i["mayDelete"].as_bool().unwrap_or(true),
        })
    };
    get["list"].as_array().into_iter().flatten().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_is_asked_for_in_the_envelope_as_strings() {
        let held = Held { from: "me@x.org".into(), to: vec!["a@x.org".into(), "b@x.org".into()], hold: Hold::For(10) };
        assert_eq!(
            held.envelope(),
            json!({
                "mailFrom": { "email": "me@x.org", "parameters": { "HOLDFOR": "10" } },
                "rcptTo": [{ "email": "a@x.org" }, { "email": "b@x.org" }],
            })
        );
        let at = Held { hold: Hold::Until(1_767_323_045), ..held };
        assert_eq!(at.envelope()["mailFrom"]["parameters"], json!({ "HOLDUNTIL": "2026-01-02T03:04:05Z" }));
    }

    #[test]
    fn submissions_are_read_with_their_state_and_time() {
        let get = json!({ "list": [
            { "id": "s1", "emailId": "e1", "identityId": "i1", "undoStatus": "pending", "sendAt": "2026-01-02T03:04:05Z" },
            { "id": "s2", "emailId": "e1", "undoStatus": "canceled", "sendAt": "2026-01-02T04:00:00+01:00" },
            { "id": "s3", "emailId": "e2", "undoStatus": "final" },
            { "emailId": "nameless" },
        ]});
        let got = submissions_from(&get);
        assert_eq!(got.len(), 3);
        assert_eq!((got[0].undo, got[0].send_at, got[0].identity_id.as_str()), (Undo::Pending, 1_767_323_045, "i1"));
        assert_eq!((got[1].undo, got[1].send_at), (Undo::Canceled, 1_767_322_800));
        assert_eq!((got[2].undo, got[2].send_at), (Undo::Final, 0));
    }

    #[test]
    fn identities_carry_their_reply_to_and_whether_they_can_go() {
        let get = json!({ "list": [
            { "id": "i1", "name": "Me", "email": "me@x.org", "textSignature": "Bye",
              "htmlSignature": "<b>Bye</b>", "mayDelete": false,
              "replyTo": [{ "name": "Desk", "email": "desk@x.org" }, { "email": "b@x.org" }] },
            { "id": "i2", "email": "alias@x.org" },
            { "id": "i3", "name": "No address" },
        ]});
        let got = identities_full_from(&get);
        assert_eq!(got.len(), 2);
        assert_eq!(
            (got[0].reply_to.as_str(), got[0].signature.as_str(), got[0].may_delete),
            ("desk@x.org, b@x.org", "Bye", false)
        );
        assert_eq!((got[0].html_signature.as_str(), got[1].html_signature.as_str()), ("<b>Bye</b>", ""));
        assert_eq!((got[1].reply_to.as_str(), got[1].may_delete), ("", true));
        assert_eq!(reply_to_json(&["a@x.org".into()]), json!([{ "email": "a@x.org" }]));
    }
}
