//! Private metadata of the user's Inbox (`urn:ietf:params:jmap:metadata`), as far as the list of subscribed calendars
//! needs it. As on Stalwart 1.1.0 and 1.3.2: `privateMetadata/<namespace>` gives the one entry, an Inbox without it
//! answers `{}`. Off until a test sets something, as on a server that does not have it.

use std::time::Duration;

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{json, Value};

use super::{call_method, json_response, resolve_refs, state, MockServer, Shared, ACCOUNT_ID};

pub const CAPABILITY: &str = "urn:ietf:params:jmap:metadata";
const PROPERTY: &str = "privateMetadata/";
pub const FEED_MIRRORS: &str = "org.bulwarkmail.calendar.feed-mirrors";

/// How the request for the metadata is answered.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum MetadataAnswer {
    #[default]
    Given,
    /// The Inbox comes without the property.
    LeftOut,
    /// Status 500.
    Fails,
    /// `Mailbox/get` is refused by the server.
    Refused,
    /// Nothing for this long, then the answer.
    After(Duration),
}

#[derive(Default)]
pub struct Metadata {
    pub on: bool,
    /// The entry of [`FEED_MIRRORS`]; `None`: the Inbox has none.
    pub mirrors: Option<Value>,
    pub answer: MetadataAnswer,
}

impl MockServer {
    /// Another client fills these calendars from a subscription (none: it took its entry away).
    pub fn subscribe_calendars(&self, ids: &[&str]) {
        self.metadata(|m| m.mirrors = (!ids.is_empty()).then(|| json!({ "ids": ids })));
    }

    pub fn metadata(&self, f: impl FnOnce(&mut Metadata)) {
        let mut metadata = self.shared.metadata.lock().unwrap();
        metadata.on = true;
        f(&mut metadata);
    }

    /// Requests for the metadata since the counts were reset.
    pub fn metadata_requests(&self) -> usize {
        self.request_count("metadata")
    }
}

fn asks(call: &Value) -> bool {
    let properties = call[1]["properties"].as_array();
    call[0] == "Mailbox/get"
        && properties.into_iter().flatten().any(|p| p.as_str().is_some_and(|p| p.starts_with(PROPERTY)))
}

/// Answers a request that asks for metadata; `None` for any other. It must be a request of its own for the user's own
/// account: a server that refuses it then spoils nothing else.
pub(super) async fn jmap(s: &Shared, calls: &[Value]) -> Option<Response> {
    let written = calls.iter().any(|c| c[0] == "Mailbox/set" && c.to_string().contains("Metadata"));
    assert!(!written, "the metadata is never written");
    if !calls.iter().any(asks) {
        return None;
    }
    s.count("metadata");
    assert!(calls.iter().all(|c| c[0] == "Mailbox/query" || asks(c)), "metadata is asked for alone");
    assert!(calls.iter().all(|c| c[1]["accountId"] == ACCOUNT_ID), "only the user's own metadata");
    let (mirrors, answer) = {
        let metadata = s.metadata.lock().unwrap();
        assert!(metadata.on, "a server without the capability is not asked");
        (metadata.mirrors.clone(), metadata.answer)
    };
    match answer {
        MetadataAnswer::Fails => return Some(StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        MetadataAnswer::After(delay) => tokio::time::sleep(delay).await,
        _ => {}
    }
    let mut responses: Vec<(String, Value, String)> = Vec::new();
    for call in calls {
        let (name, id) = (call[0].as_str().unwrap_or_default(), call[2].as_str().unwrap_or_default());
        if asks(call) && answer == MetadataAnswer::Refused {
            responses.push(("error".into(), json!({ "type": "invalidArguments" }), id.into()));
            continue;
        }
        let mut args = resolve_refs(&call[1], &responses).unwrap_or_default();
        if let Some(properties) = args["properties"].as_array_mut() {
            properties.retain(|p| !p.as_str().is_some_and(|p| p.starts_with(PROPERTY)));
        }
        let mut list = call_method(s, name, &args).unwrap_or_default();
        if asks(call) && answer != MetadataAnswer::LeftOut {
            let entry = match &mirrors {
                Some(value) if call.to_string().contains(FEED_MIRRORS) => json!({ FEED_MIRRORS: value }),
                _ => json!({}),
            };
            for item in list.iter_mut().flat_map(|(_, v)| v["list"].as_array_mut().into_iter().flatten()) {
                item["privateMetadata"] = entry.clone();
            }
        }
        responses.extend(list.into_iter().map(|(n, v)| (n, v, id.to_string())));
    }
    let responses: Vec<Value> = responses.into_iter().map(|(n, v, id)| json!([n, v, id])).collect();
    Some(json_response(StatusCode::OK, json!({ "methodResponses": responses, "sessionState": state::SESSION_STATE })))
}
