//! One error type for the whole core. The variants are what a caller has to tell apart.

#[derive(Debug, Clone, PartialEq, thiserror::Error, uniffi::Error)]
pub enum Error {
    /// Not signed in, or the server no longer accepts the grant: the user has to sign in again.
    #[error("sign-in needed: {msg}")]
    SignInNeeded { msg: String },
    /// Server unreachable or answered oddly: trying again later may work.
    #[error("{msg}")]
    Temporary { msg: String },
    /// The local cache could not be read or written.
    #[error("local store: {msg}")]
    Store { msg: String },
    /// The caller passed something that can never work (bad URL, unknown id).
    #[error("{msg}")]
    Invalid { msg: String },
    /// The model of the assistant's service takes no tools (function calling), which the chat needs.
    /// Only the fact: nothing of the service's answer is kept.
    #[error("the model does not support tools")]
    ToolsUnsupported,
    /// A security key (OpenPGP card) failed; `kind` says how, so the host can ask the right thing next. The
    /// text is plain and holds nothing of the card or the PIN.
    #[error("{msg}")]
    Card { kind: CardErrorKind, tries_left: Option<u8>, msg: String },
}

/// How a security key failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CardErrorKind {
    /// The PIN was wrong; `tries_left` says how many remain when the card says.
    WrongPin,
    /// The PIN has no tries left: nothing more can be tried on this phone.
    Blocked,
    /// Only one try is left: the call was not made; ask the user to confirm and call again with the confirmation.
    LastTry,
    /// The key was taken away or the connection failed.
    Lost,
    /// This is not the security key the key was linked to, or it does not hold the key needed.
    NotThisCard,
    /// The key works in a way this app does not support (a PIN derivation, a curve).
    Unsupported,
    Other,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn sign_in_needed(msg: impl Into<String>) -> Self {
        Error::SignInNeeded { msg: msg.into() }
    }
    pub fn temporary(msg: impl Into<String>) -> Self {
        Error::Temporary { msg: msg.into() }
    }
    pub fn store(msg: impl Into<String>) -> Self {
        Error::Store { msg: msg.into() }
    }
    pub fn invalid(msg: impl Into<String>) -> Self {
        Error::Invalid { msg: msg.into() }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::store(e.to_string())
    }
}
