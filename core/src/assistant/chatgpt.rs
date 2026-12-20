//! Sign in with ChatGPT (M14): OpenAI's OAuth for open-source apps that run on the user's own
//! device, so that the assistant can use the user's ChatGPT plan without an API key.
//!
//! The first sign-in registers the app on the fly (`dynamic_agent_client` with a name hint and a
//! stable opaque host id); OpenAI returns the client id it issued with the code, and later
//! sign-ins reuse it. The browser comes back to a one-time listener on `127.0.0.1`, which answers
//! with a redirect to the app's own link, and the code is exchanged with PKCE. Requests then go to
//! the Responses API with the access token ([`super::provider`]); it is refreshed shortly before it
//! ends, one refresh at a time, since the refresh token rotates.
//!
//! The grant is kept as the service's key in the secret store, so every way a key is removed
//! (service removed, reset, sign-out) removes it too. It goes only to OpenAI's sign-in server and
//! its API; nothing here puts a token, a code or OpenAI's own words into an error or a log.

use std::{
    fmt,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::Notify,
    time::Instant,
};

use crate::{secrets::SecretStore, store::Store, Error, Result};

/// OpenAI's sign-in server; its endpoints are read from its discovery document.
pub const ISSUER: &str = "https://auth.openai.com";
/// Where requests go once signed in, and the resource every token is asked for.
pub const API: &str = "https://api.openai.com/v1";
/// The scope that lets the app use the user's ChatGPT plan.
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const SCOPES: &str = "openid profile email offline_access chatgpt.tokens.use.direct";
/// The client id of a first sign-in: OpenAI issues the app's own in the callback.
pub const DYNAMIC: &str = "dynamic_agent_client";
/// The name OpenAI shows for the app on its consent page and in ChatGPT's Settings › Usage.
const AGENT_NAME: &str = "kweb mail";
/// Where the user sees and manages the apps that use the plan.
pub const USAGE_PAGE: &str = "https://chatgpt.com/settings/usage";
/// The path the browser comes back to on the loopback listener.
const CALLBACK_PATH: &str = "/auth/callback";
/// Where the loopback page sends the browser next: the app's own link, which brings it to the front.
pub const RETURN_URL: &str = "ovh.kweb.mail:/oauth/chatgpt";
/// A token this close to its end is refreshed first: a chat run with several tool rounds fits in it.
const EARLY: i64 = 15 * 60;
const HTTP_LIMIT: Duration = Duration::from_secs(30);
/// The most that is read of a token answer.
const MAX_ANSWER: usize = 64 * 1024;
/// The account's key/value table keeps the app's host id under this key (not a secret: OpenAI says
/// it is "not an authentication credential").
pub const HOST_KEY: &str = "ai_chatgpt_host";
/// And the client id OpenAI issued, so that a later sign-in reuses the registration.
pub const CLIENT_KEY: &str = "ai_chatgpt_client";
/// How long a sign-in waits for the browser.
pub const WAIT: Duration = Duration::from_secs(15 * 60);

/// The sign-in server's endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub revoke: Option<String>,
}

/// What a sign-in gives: the client id OpenAI issued, the tokens and when the access token ends.
#[derive(Clone, PartialEq, Eq)]
pub struct Grant {
    pub client_id: String,
    pub access: String,
    pub refresh: String,
    pub id_token: Option<String>,
    /// Unix seconds.
    pub expires_at: i64,
    pub scope: String,
    /// The account's email from the ID token, to show which account is signed in.
    pub email: Option<String>,
    /// The token endpoint the grant came from, for refreshes (always OpenAI's, checked).
    pub token_url: String,
    pub revoke_url: Option<String>,
}

impl fmt::Debug for Grant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Grant").field("expires_at", &self.expires_at).finish_non_exhaustive()
    }
}

impl Grant {
    /// The grant as kept in the secret store.
    pub fn to_json(&self) -> String {
        json!({"kind": "chatgpt", "clientId": self.client_id, "access": self.access, "refresh": self.refresh,
               "idToken": self.id_token, "expiresAt": self.expires_at, "scope": self.scope, "email": self.email,
               "tokenUrl": self.token_url, "revokeUrl": self.revoke_url})
        .to_string()
    }

    pub fn from_json(text: &str) -> Option<Grant> {
        let v: Value = serde_json::from_str(text).ok()?;
        if v["kind"] != "chatgpt" {
            return None;
        }
        let s = |k: &str| v[k].as_str().map(str::to_owned);
        let grant = Grant {
            client_id: s("clientId")?,
            access: s("access")?,
            refresh: s("refresh")?,
            id_token: s("idToken"),
            expires_at: v["expiresAt"].as_i64()?,
            scope: s("scope").unwrap_or_default(),
            email: s("email"),
            token_url: s("tokenUrl")?,
            revoke_url: s("revokeUrl"),
        };
        // A grant goes nowhere but OpenAI's own sign-in server, whatever the store says.
        is_openai(&grant.token_url).then_some(grant)
    }

    /// Whether the user let the app use their plan.
    pub fn uses_plan(&self) -> bool {
        self.scope.split_whitespace().any(|s| s == PLAN_SCOPE)
    }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Whether `url` is https on OpenAI's sign-in host.
fn is_openai(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host_str() == Some("auth.openai.com"))
}

fn client() -> Result<reqwest::Client> {
    super::provider::client(HTTP_LIMIT, Some(HTTP_LIMIT))
}

fn unreachable() -> Error {
    Error::temporary("OpenAI's sign-in could not be reached; check the connection and try again")
}

/// Reads the sign-in server's endpoints from its discovery document. Only https addresses on
/// OpenAI's own sign-in host are taken.
pub async fn discover() -> Result<Endpoints> {
    let url = format!("{ISSUER}/.well-known/openid-configuration");
    let response = client()?.get(&url).send().await.map_err(|_| unreachable())?;
    if !response.status().is_success() {
        return Err(Error::temporary(format!("OpenAI's sign-in answered {}", response.status().as_u16())));
    }
    let body = super::provider::read_capped(response, MAX_ANSWER, HTTP_LIMIT).await.map_err(|_| unreachable())?;
    let v: Value = serde_json::from_slice(&body)
        .map_err(|_| Error::temporary("OpenAI's sign-in answered something unreadable"))?;
    let s = |k: &str| v[k].as_str().filter(|u| is_openai(u)).map(str::to_owned);
    Ok(Endpoints {
        authorize: s("authorization_endpoint")
            .ok_or_else(|| Error::temporary("OpenAI's sign-in names no authorization address"))?,
        token: s("token_endpoint").ok_or_else(|| Error::temporary("OpenAI's sign-in names no token address"))?,
        revoke: s("revocation_endpoint"),
    })
}

fn random(bytes: usize) -> Result<String> {
    crate::auth::random_url_safe(bytes)
}

/// A new opaque id for this app's sign-ins: never an email or a user id.
pub fn new_host_id() -> Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| Error::temporary(format!("random numbers: {e}")))?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!("urn:uuid:{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32]))
}

/// The account's host id, made and kept the first time.
pub fn host_id(store: &Store, account_id: &str) -> Result<String> {
    if let Some(id) = store.kv_get(account_id, HOST_KEY)?.filter(|id| id.starts_with("urn:uuid:")) {
        return Ok(id);
    }
    let id = new_host_id()?;
    store.kv_set(account_id, HOST_KEY, &id)?;
    Ok(id)
}

/// A sign-in waiting for the browser to come back.
pub struct Pending {
    url: String,
    listener: std::net::TcpListener,
    redirect: String,
    state: String,
    nonce: String,
    verifier: String,
    client_id: String,
    endpoints: Endpoints,
}

impl fmt::Debug for Pending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pending").field("redirect", &self.redirect).finish_non_exhaustive()
    }
}

/// Starts a sign-in: a listener on `127.0.0.1` and the address to open in the browser. A first
/// sign-in (`client_id` none) registers the app for `host_id`.
pub fn begin(endpoints: &Endpoints, client_id: Option<&str>, host_id: &str) -> Result<Pending> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|_| Error::temporary("the sign-in could not start (no local port)"))?;
    let port = listener.local_addr().map_err(|_| Error::temporary("the sign-in could not start"))?.port();
    let redirect = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
    let (state, nonce, verifier) = (random(24)?, random(24)?, random(48)?);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url =
        url::Url::parse(&endpoints.authorize).map_err(|_| Error::temporary("OpenAI's sign-in address is not valid"))?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("response_type", "code")
            .append_pair("client_id", client_id.unwrap_or(DYNAMIC))
            .append_pair("redirect_uri", &redirect)
            .append_pair("scope", SCOPES)
            .append_pair("resource", API)
            .append_pair("state", &state)
            .append_pair("nonce", &nonce)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("ext_agent_host_id", host_id);
        if client_id.is_none() {
            q.append_pair("agent_name_hint", AGENT_NAME);
        }
    }
    Ok(Pending {
        url: url.into(),
        listener,
        redirect,
        state,
        nonce,
        verifier,
        client_id: client_id.unwrap_or(DYNAMIC).to_owned(),
        endpoints: endpoints.clone(),
    })
}

/// A query's values, decoded.
fn query(target: &str) -> Vec<(String, String)> {
    let q = target.split_once('?').map_or("", |(_, q)| q);
    url::form_urlencoded::parse(q.as_bytes()).into_owned().collect()
}

/// What the browser is told: a redirect to the app's own link, with a page that says the same for
/// a browser that does not follow it. Nothing of the request goes into it.
async fn answer_browser(stream: &mut TcpStream, ok: bool) {
    let words = if ok {
        "Signed in. Go back to kweb mail."
    } else {
        "The sign-in did not finish. Go back to kweb mail and try again."
    };
    let html = format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><title>kweb mail</title><p>{words}</p><p><a href=\"{RETURN_URL}\">Open kweb mail</a></p>"
    );
    let head = format!(
        "HTTP/1.1 302 Found\r\nLocation: {RETURN_URL}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        html.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(html.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// The request line's target of one connection, read with a limit; `None` when it is not a GET.
async fn read_target(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    let read = async {
        loop {
            let n = stream.read(&mut chunk).await.ok()?;
            if n == 0 {
                return None;
            }
            buf.extend_from_slice(&chunk[..n]);
            if buf.windows(2).any(|w| w == b"\r\n") || buf.len() > 16 * 1024 {
                break;
            }
        }
        let line = String::from_utf8_lossy(&buf);
        let line = line.lines().next()?.to_string();
        let mut parts = line.split_whitespace();
        (parts.next()? == "GET").then(|| parts.next().map(str::to_owned)).flatten()
    };
    tokio::time::timeout(Duration::from_secs(3), read).await.ok().flatten()
}

/// What came back from the browser: the code and the client id to exchange it with.
pub struct Returned {
    code: String,
    client_id: String,
}

impl fmt::Debug for Returned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Returned").finish_non_exhaustive()
    }
}

impl Pending {
    /// The address to open in the browser.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits until `limit` for the browser to come back, or until `cancel` is notified.
    pub async fn wait(&self, limit: Duration, cancel: &Notify) -> Result<Returned> {
        let listener = self.listener.try_clone().map_err(|_| Error::temporary("the sign-in could not wait"))?;
        listener.set_nonblocking(true).map_err(|_| Error::temporary("the sign-in could not wait"))?;
        let listener =
            tokio::net::TcpListener::from_std(listener).map_err(|_| Error::temporary("the sign-in could not wait"))?;
        let deadline = Instant::now() + limit;
        loop {
            let accepted = tokio::select! {
                biased;
                () = cancel.notified() => return Err(Error::invalid("cancelled")),
                () = tokio::time::sleep_until(deadline) => {
                    return Err(Error::temporary("the sign-in was not finished in the browser in time"))
                }
                accepted = listener.accept() => accepted,
            };
            let Ok((mut stream, _)) = accepted else { continue };
            let Some(target) = read_target(&mut stream).await else { continue };
            if target.split('?').next() != Some(CALLBACK_PATH) {
                let _ =
                    stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                continue;
            }
            let q = query(&target);
            let get = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
            // Another page's request (or a stale tab) cannot finish this sign-in.
            if get("state").as_deref() != Some(self.state.as_str()) {
                answer_browser(&mut stream, false).await;
                continue;
            }
            if let Some(error) = get("error") {
                answer_browser(&mut stream, false).await;
                return Err(match error.as_str() {
                    "access_denied" => Error::invalid("the sign-in was declined at ChatGPT"),
                    "invalid_client" | "unauthorized_client" => Error::invalid(NOT_REGISTERED),
                    _ => Error::temporary("ChatGPT did not finish the sign-in; try again"),
                });
            }
            let Some(code) = get("code").filter(|c| !c.is_empty()) else {
                answer_browser(&mut stream, false).await;
                return Err(Error::temporary("ChatGPT sent no sign-in code; try again"));
            };
            let client_id = get("client_id").filter(|c| !c.is_empty()).unwrap_or_else(|| self.client_id.clone());
            if client_id == DYNAMIC {
                answer_browser(&mut stream, false).await;
                return Err(Error::invalid(NOT_REGISTERED));
            }
            answer_browser(&mut stream, true).await;
            return Ok(Returned { code, client_id });
        }
    }

    /// Exchanges what came back for tokens, and checks that the answer is for this sign-in.
    pub async fn exchange(&self, returned: Returned) -> Result<Grant> {
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", returned.client_id.as_str()),
            ("code", returned.code.as_str()),
            ("code_verifier", self.verifier.as_str()),
            ("redirect_uri", self.redirect.as_str()),
            ("resource", API),
        ];
        let grant = token_request(&self.endpoints, &form, &returned.client_id, None).await?;
        match &grant.id_token {
            Some(id) if claims(id)["nonce"].as_str() != Some(self.nonce.as_str()) => {
                Err(Error::temporary("ChatGPT's answer was not for this sign-in; try again"))
            }
            _ => Ok(grant),
        }
    }
}

/// The claims of a JWT, unchecked: used only for the nonce and the email shown.
fn claims(jwt: &str) -> Value {
    jwt.split('.')
        .nth(1)
        .and_then(|p| URL_SAFE_NO_PAD.decode(p.trim_end_matches('=')).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
}

fn form(pairs: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(pairs).finish()
}

/// Why a token request failed, as far as the app acts on it.
fn token_error(status: u16, body: &Value) -> Error {
    // Only the error code is looked at, never put into the message: the body could hold a token.
    match body["error"].as_str().unwrap_or_default() {
        "invalid_grant" | "refresh_token_reused" | "refresh_token_expired" | "refresh_token_invalidated" => {
            Error::invalid(SIGN_IN_AGAIN)
        }
        "invalid_client" | "unauthorized_client" => Error::invalid(NOT_REGISTERED),
        _ => Error::temporary(format!("OpenAI's sign-in answered {status}; try again later")),
    }
}

/// ChatGPT does not know (or no longer knows) the app's registration: the next sign-in registers
/// it again (the stored client id is dropped).
pub const NOT_REGISTERED: &str = "ChatGPT no longer knows this app's registration; sign in to ChatGPT again";

/// The grant can no longer be refreshed.
pub const SIGN_IN_AGAIN: &str = "the ChatGPT sign-in has ended; sign in to ChatGPT again in the assistant settings";

/// A form POST to the token endpoint; its answer as a grant. `before` keeps what a refresh does
/// not send again (the refresh token when none comes, the ID token, the email).
async fn token_request(
    endpoints: &Endpoints,
    pairs: &[(&str, &str)],
    client_id: &str,
    before: Option<&Grant>,
) -> Result<Grant> {
    if !is_openai(&endpoints.token) {
        return Err(Error::invalid("the ChatGPT sign-in names an address that is not OpenAI's"));
    }
    let response = client()?
        .post(&endpoints.token)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("accept", "application/json")
        .body(form(pairs))
        .send()
        .await
        .map_err(|_| unreachable())?;
    let status = response.status().as_u16();
    let body = super::provider::read_capped(response, MAX_ANSWER, HTTP_LIMIT).await.map_err(|_| unreachable())?;
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        return Err(token_error(status, &v));
    }
    let access = v["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| Error::temporary("ChatGPT sent no access token"))?;
    let refresh = v["refresh_token"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| before.map(|b| b.refresh.clone()))
        .ok_or_else(|| Error::temporary("ChatGPT sent no refresh token"))?;
    let id_token = v["id_token"].as_str().map(str::to_owned).or_else(|| before.and_then(|b| b.id_token.clone()));
    // A token answer may leave `scope` out when it is what was asked for (RFC 6749, 5.1).
    let scope = v["scope"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| before.map(|b| b.scope.clone()))
        .unwrap_or_else(|| SCOPES.to_owned());
    let email = id_token
        .as_deref()
        .and_then(|t| claims(t)["email"].as_str().map(str::to_owned))
        .or_else(|| before.and_then(|b| b.email.clone()));
    Ok(Grant {
        client_id: client_id.to_owned(),
        access: access.to_owned(),
        refresh,
        id_token,
        expires_at: now() + v["expires_in"].as_i64().unwrap_or(3600).clamp(60, 30 * 86_400),
        scope,
        email,
        token_url: endpoints.token.clone(),
        revoke_url: endpoints.revoke.clone(),
    })
}

/// A new access token for `grant`; the refresh token may rotate.
pub async fn refresh(grant: &Grant) -> Result<Grant> {
    let endpoints =
        Endpoints { authorize: String::new(), token: grant.token_url.clone(), revoke: grant.revoke_url.clone() };
    let form = [
        ("grant_type", "refresh_token"),
        ("client_id", grant.client_id.as_str()),
        ("refresh_token", grant.refresh.as_str()),
        ("resource", API),
    ];
    token_request(&endpoints, &form, &grant.client_id, Some(grant)).await
}

/// Ends the sign-in at OpenAI: the refresh token stops working. Best effort: the caller removes
/// the grant whatever this says.
pub async fn revoke(grant: &Grant) -> Result<()> {
    let Some(url) = grant.revoke_url.as_deref().filter(|u| is_openai(u)) else { return Ok(()) };
    let pairs = [
        ("token", grant.refresh.as_str()),
        ("token_type_hint", "refresh_token"),
        ("client_id", grant.client_id.as_str()),
    ];
    let response = client()?
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form(&pairs))
        .send()
        .await
        .map_err(|_| unreachable())?;
    match response.status().is_success() {
        true => Ok(()),
        false => Err(Error::temporary(format!("OpenAI answered {}", response.status().as_u16()))),
    }
}

/// Held across every read, refresh and write of a grant, so that two requests never refresh the
/// same rotating token at once.
static REFRESH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn store_error() -> Error {
    Error::temporary("the secret store could not be used just now")
}

/// Waits until no refresh runs, so that a removal (of a service, a reset, a sign-out) does not
/// meet a refresh that would store a new grant after it. Hold the guard across the removal.
pub async fn quiet() -> tokio::sync::MutexGuard<'static, ()> {
    REFRESH.lock().await
}

/// The grant stored under `key_name`, if it is one.
pub fn stored(secrets: &dyn SecretStore, key_name: &str) -> Result<Option<Grant>> {
    Ok(secrets.get(key_name.into()).map_err(|_| store_error())?.as_deref().and_then(Grant::from_json))
}

/// The access token of the grant under `key_name`, refreshed first when it ends within five
/// minutes (the new grant is stored before it is used). A grant that can no longer be refreshed
/// is `Error::Invalid` asking for a new sign-in.
pub async fn access(secrets: &dyn SecretStore, key_name: &str) -> Result<String> {
    let _guard = REFRESH.lock().await;
    let grant = stored(secrets, key_name)?.ok_or_else(|| Error::invalid(SIGN_IN_AGAIN))?;
    if grant.expires_at - now() > EARLY {
        return Ok(grant.access);
    }
    let new = match refresh(&grant).await {
        Ok(new) => new,
        Err(e) => {
            // OpenAI's rule: a grant that can no longer be refreshed is dropped, and the user signs
            // in again (the screen then shows the service without a sign-in).
            if matches!(&e, Error::Invalid { msg } if msg == SIGN_IN_AGAIN || msg == NOT_REGISTERED) {
                let _ = secrets.delete(key_name.into());
            }
            return Err(e);
        }
    };
    // The service may have been removed meanwhile: then the new grant is not stored again.
    if stored(secrets, key_name)?.is_none() {
        return Err(Error::invalid(SIGN_IN_AGAIN));
    }
    secrets.set(key_name.into(), new.to_json()).map_err(|_| store_error())?;
    Ok(new.access)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant() -> Grant {
        Grant {
            client_id: "c".into(),
            access: "tok-access".into(),
            refresh: "tok-refresh".into(),
            id_token: None,
            expires_at: 5,
            scope: "openid chatgpt.tokens.use.direct".into(),
            email: Some("x@y".into()),
            token_url: "https://auth.openai.com/oauth/token".into(),
            revoke_url: None,
        }
    }

    #[test]
    fn a_grant_round_trips_and_says_whether_it_uses_the_plan() {
        let g = grant();
        assert_eq!(Grant::from_json(&g.to_json()), Some(g.clone()));
        assert!(g.uses_plan());
        assert!(!Grant { scope: "openid".into(), ..g.clone() }.uses_plan());
        assert!(!format!("{g:?}").contains("tok-"), "no token in Debug");
        // A plain API key is not a grant.
        assert_eq!(Grant::from_json("sk-123"), None);
    }

    #[test]
    fn a_grant_that_points_elsewhere_is_not_taken() {
        let g = Grant { token_url: "https://evil.example/token".into(), ..grant() };
        assert_eq!(Grant::from_json(&g.to_json()), None);
        let g = Grant { token_url: "http://auth.openai.com/token".into(), ..grant() };
        assert_eq!(Grant::from_json(&g.to_json()), None);
    }

    #[test]
    fn a_host_id_is_an_opaque_uuid_urn() {
        let id = new_host_id().unwrap();
        assert!(id.starts_with("urn:uuid:") && id.len() == 45, "{id}");
        assert_ne!(id, new_host_id().unwrap());
    }

    #[test]
    fn the_sign_in_address_asks_for_the_plan_with_pkce() {
        let ep = Endpoints {
            authorize: "https://auth.openai.com/oauth/authorize".into(),
            token: "https://auth.openai.com/oauth/token".into(),
            revoke: None,
        };
        let first = begin(&ep, None, "urn:uuid:x").unwrap();
        let url = url::Url::parse(first.url()).unwrap();
        let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], DYNAMIC);
        assert_eq!(q["agent_name_hint"], AGENT_NAME);
        assert_eq!(q["ext_agent_host_id"], "urn:uuid:x");
        assert!(q["scope"].split(' ').any(|s| s == PLAN_SCOPE));
        assert_eq!(q["resource"], API);
        assert_eq!(q["code_challenge_method"], "S256");
        assert!(q["redirect_uri"].starts_with("http://127.0.0.1:") && q["redirect_uri"].ends_with(CALLBACK_PATH));
        // A later sign-in reuses the issued client id and sends no name hint.
        let again = begin(&ep, Some("issued"), "urn:uuid:x").unwrap();
        let q: std::collections::HashMap<_, _> =
            url::Url::parse(again.url()).unwrap().query_pairs().into_owned().collect();
        assert_eq!(q["client_id"], "issued");
        assert!(!q.contains_key("agent_name_hint"));
    }

    #[tokio::test]
    async fn the_browser_comes_back_with_the_code_and_is_sent_to_the_app() {
        let ep = Endpoints {
            authorize: "https://auth.openai.com/oauth/authorize".into(),
            token: "https://auth.openai.com/oauth/token".into(),
            revoke: None,
        };
        let pending = begin(&ep, None, "urn:uuid:x").unwrap();
        let redirect = pending.redirect.clone();
        let state = pending.state.clone();
        let cancel = Notify::new();
        let browser = async {
            let addr = redirect.trim_start_matches("http://").split('/').next().unwrap().to_string();
            // A stray request first: another path, then the wrong state.
            let mut s = TcpStream::connect(&addr).await.unwrap();
            s.write_all(b"GET /favicon.ico HTTP/1.1\r\n\r\n").await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            assert!(out.starts_with("HTTP/1.1 404"));
            let mut s = TcpStream::connect(&addr).await.unwrap();
            s.write_all(b"GET /auth/callback?code=x&state=wrong HTTP/1.1\r\n\r\n").await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            assert!(out.contains(RETURN_URL));
            let mut s = TcpStream::connect(&addr).await.unwrap();
            let line =
                format!("GET /auth/callback?code=the-code&state={state}&client_id=issued HTTP/1.1\r\nHost: x\r\n\r\n");
            s.write_all(line.as_bytes()).await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            assert!(out.starts_with("HTTP/1.1 302") && out.contains(&format!("Location: {RETURN_URL}")));
            assert!(!out.contains("the-code"));
        };
        let (returned, ()) = tokio::join!(pending.wait(Duration::from_secs(20), &cancel), browser);
        let returned = returned.unwrap();
        assert_eq!((returned.code.as_str(), returned.client_id.as_str()), ("the-code", "issued"));
    }

    #[tokio::test]
    async fn a_declined_sign_in_says_so_and_a_cancel_stops_the_wait() {
        let ep = Endpoints {
            authorize: "https://auth.openai.com/a".into(),
            token: "https://auth.openai.com/t".into(),
            revoke: None,
        };
        let pending = begin(&ep, None, "urn:uuid:x").unwrap();
        let addr = pending.redirect.trim_start_matches("http://").split('/').next().unwrap().to_string();
        let state = pending.state.clone();
        let cancel = Notify::new();
        let browser = async {
            let mut s = TcpStream::connect(&addr).await.unwrap();
            s.write_all(format!("GET /auth/callback?error=access_denied&state={state} HTTP/1.1\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
        };
        let (result, ()) = tokio::join!(pending.wait(Duration::from_secs(20), &cancel), browser);
        assert!(matches!(result, Err(Error::Invalid { .. })));
        let cancel = Notify::new();
        cancel.notify_one();
        assert!(matches!(pending.wait(Duration::from_secs(20), &cancel).await, Err(Error::Invalid { .. })));
    }

    #[test]
    fn a_refresh_that_cannot_go_on_asks_for_a_new_sign_in() {
        let e = token_error(400, &json!({"error": "refresh_token_reused", "error_description": "tok-secret"}));
        assert!(matches!(&e, Error::Invalid { msg } if msg == SIGN_IN_AGAIN));
        let e = token_error(500, &json!({"error_description": "tok-secret"}));
        assert!(!e.to_string().contains("tok-secret"));
    }
}
