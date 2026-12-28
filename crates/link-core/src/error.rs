use thiserror::Error;

pub type Result<T> = std::result::Result<T, LinkError>;

#[derive(Debug, Error)]
pub enum LinkError {
    #[error("secret store key must be a valid UUID")]
    InvalidSecretKey,

    #[error("secret store error: {0}")]
    SecretStore(String),

    #[error("cryptographic error: {0}")]
    Crypto(String),

    #[error("certificate error: {0}")]
    Certificate(String),

    #[error("TLS configuration error: {0}")]
    TlsConfig(String),

    #[error("HTTP client configuration error: {0}")]
    HttpClient(String),

    #[error("no active pairing session")]
    NoActivePairingSession,

    #[error("pairing session expired")]
    PairingExpired,

    #[error("pairing attempt budget exhausted")]
    PairingAttemptsExhausted,

    #[error("pairing credential purpose mismatch")]
    PairingPurposeMismatch,

    #[error("invalid pairing credential")]
    InvalidPairingCredential,

    #[error("invalid or expired SPAKE2 attempt")]
    InvalidSpake2State,

    #[error("SPAKE2 channel binding or MAC verification failed")]
    Spake2VerificationFailed,

    #[error("maximum peer limit reached ({max})")]
    PeerLimitReached { max: usize },

    #[error("pending browser approval request not found")]
    PendingApprovalNotFound,

    #[error("pending browser approval request expired")]
    PendingApprovalExpired,

    #[error("command forbidden for peer role: {command}")]
    Forbidden { command: String },

    #[error("invalid input: {0}")]
    InvalidInput(String),
}

impl LinkError {
    pub fn error_code(&self) -> &'static str {
        match self {
            Self::InvalidSecretKey => "LINK_INVALID_SECRET_KEY",
            Self::SecretStore(_) => "LINK_SECRET_STORE_ERROR",
            Self::Crypto(_) => "LINK_CRYPTO_ERROR",
            Self::Certificate(_) => "LINK_CERTIFICATE_ERROR",
            Self::TlsConfig(_) => "LINK_TLS_CONFIG_ERROR",
            Self::HttpClient(_) => "LINK_HTTP_CLIENT_ERROR",
            Self::NoActivePairingSession => "LINK_NO_ACTIVE_PAIRING",
            Self::PairingExpired => "LINK_PAIRING_EXPIRED",
            Self::PairingAttemptsExhausted => "LINK_PAIRING_ATTEMPTS_EXHAUSTED",
            Self::PairingPurposeMismatch => "LINK_PAIRING_PURPOSE_MISMATCH",
            Self::InvalidPairingCredential => "LINK_INVALID_PAIRING_CREDENTIAL",
            Self::InvalidSpake2State => "LINK_INVALID_SPAKE2_STATE",
            Self::Spake2VerificationFailed => "LINK_SPAKE2_VERIFICATION_FAILED",
            Self::PeerLimitReached { .. } => "LINK_PEER_LIMIT_REACHED",
            Self::PendingApprovalNotFound => "LINK_APPROVAL_NOT_FOUND",
            Self::PendingApprovalExpired => "LINK_APPROVAL_EXPIRED",
            Self::Forbidden { .. } => "LINK_FORBIDDEN",
            Self::InvalidInput(_) => "LINK_INVALID_INPUT",
        }
    }

    pub fn http_status(&self) -> u16 {
        match self {
            Self::NoActivePairingSession | Self::PendingApprovalNotFound => 404,
            Self::PairingExpired | Self::PendingApprovalExpired => 410,
            Self::PairingAttemptsExhausted => 429,
            Self::PairingPurposeMismatch | Self::Forbidden { .. } => 403,
            Self::InvalidPairingCredential
            | Self::InvalidSpake2State
            | Self::Spake2VerificationFailed => 401,
            Self::PeerLimitReached { .. } => 409,
            Self::InvalidSecretKey | Self::InvalidInput(_) => 400,
            Self::SecretStore(_)
            | Self::Crypto(_)
            | Self::Certificate(_)
            | Self::TlsConfig(_)
            | Self::HttpClient(_) => 500,
        }
    }
}
