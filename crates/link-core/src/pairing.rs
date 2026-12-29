use std::collections::HashMap;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, Rng, RngCore};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use subtle::ConstantTimeEq;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    error::{LinkError, Result},
    identity::{decode_spki_hex, encode_spki_hex},
    protocol::{LinkRole, PeerKind, PeerRecord},
};

type HmacSha256 = Hmac<Sha256>;

pub const MAX_PEERS: usize = 8;
pub const PAIRING_TTL_MS: i64 = 3 * 60 * 1000;
pub const BROWSER_APPROVAL_TTL_MS: i64 = 2 * 60 * 1000;
pub const MAX_PAIRING_ATTEMPTS: u8 = 5;
/// Tries at the 6-digit browser code from one address, so no one device spends the whole budget.
pub const MAX_SHORT_CODE_ATTEMPTS_PER_IP: u8 = 3;

pub const SPAKE2_PROTOCOL_VERSION: &[u8] = b"sandcastle-link-spake2-v1";
const SPAKE2_ID_CLIENT: &[u8] = b"sandcastle-link-client-v1";
const SPAKE2_ID_HOST: &[u8] = b"sandcastle-link-host-v1";
const MAC_LABEL_HOST: &[u8] = b"host-mac";
const MAC_LABEL_CLIENT: &[u8] = b"client-mac";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingPurpose {
    AppQr,
    ManualSpake2,
    BrowserBootstrap,
}

/// Public snapshot of an active pairing session for host UI / QR generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingSessionInfo {
    pub pairing_id: String,
    pub app_qr_code: String,
    pub manual_spake2_code: String,
    pub browser_bootstrap_code: String,
    pub browser_code: String,
    pub role: LinkRole,
    pub attempts_remaining: u8,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

/// Browser pairing request awaiting explicit local approval on the host UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingHostBrowserApproval {
    pub request_id: String,
    pub client_name: String,
    pub user_agent: String,
    pub remote_ip: String,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
}

/// Input metadata for Path 3 (`BrowserBootstrap`). Without `pairing_id` (a camera-less
/// browser typing the short code) only the 6-digit `browser_code` is accepted.
#[derive(Debug, Clone, Copy)]
pub struct BrowserBootstrapInput<'a> {
    pub pairing_id: Option<&'a str>,
    pub code: &'a str,
    pub client_name: Option<&'a str>,
    pub user_agent: &'a str,
    pub remote_ip: &'a str,
}

/// Newly minted credentials for an App peer (raw `link_token` is returned once; `peer` holds only SHA-256 hash).
pub struct MintedAppPeer {
    pub peer: PeerRecord,
    pub link_token: Zeroizing<String>,
}

/// Newly minted credentials for a Browser peer (role is strictly capped at `LinkRole::Chat`).
pub struct MintedBrowserPeer {
    pub peer: PeerRecord,
    pub cookie_token: Zeroizing<String>,
    pub csrf_token: Zeroizing<String>,
}

/// Output of SPAKE2 server Round 1 (`POST /link/v1/pair/start`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spake2ServerRound1Output {
    pub attempt_id: String,
    pub server_spake_msg: Vec<u8>,
    pub host_mac: [u8; 32],
    pub role: LinkRole,
}

/// Client-side state machine for 2-round SPAKE2 pairing with TLS SPKI channel binding.
pub struct Spake2ClientRound1 {
    state: Spake2<Ed25519Group>,
    client_msg: Vec<u8>,
    observed_spki: [u8; 32],
}

impl Spake2ClientRound1 {
    /// Starts SPAKE2 Round 1 on the client using the 6-digit manual code and the server SPKI
    /// observed on the probing TLS 1.3 connection.
    pub fn start(code: &str, observed_spki: [u8; 32]) -> (Self, Vec<u8>) {
        let (state, client_msg) = Spake2::<Ed25519Group>::start_a(
            &Password::new(code.trim().as_bytes()),
            &Identity::new(SPAKE2_ID_CLIENT),
            &Identity::new(SPAKE2_ID_HOST),
        );
        let msg_out = client_msg.clone();
        (
            Self {
                state,
                client_msg,
                observed_spki,
            },
            msg_out,
        )
    }

    pub fn observed_spki(&self) -> [u8; 32] {
        self.observed_spki
    }

    /// Completes SPAKE2 key agreement, verifies the host's channel-bound `host_mac` against
    /// `self.observed_spki` in constant time, and returns `client_mac` for Round 2.
    pub fn finish_and_verify(
        self,
        server_msg: &[u8],
        host_mac: &[u8; 32],
        pairing_id: &str,
        attempt_id: &str,
        role: LinkRole,
    ) -> Result<[u8; 32]> {
        let shared_key = Zeroizing::new(
            self.state
                .finish(server_msg)
                .map_err(|_| LinkError::Spake2VerificationFailed)?,
        );
        let expected_host_mac = compute_spake2_mac(
            &shared_key,
            MAC_LABEL_HOST,
            role,
            pairing_id,
            attempt_id,
            &self.client_msg,
            server_msg,
            &self.observed_spki,
        )?;
        if !bool::from(expected_host_mac.ct_eq(host_mac)) {
            return Err(LinkError::Spake2VerificationFailed);
        }

        compute_spake2_mac(
            &shared_key,
            MAC_LABEL_CLIENT,
            role,
            pairing_id,
            attempt_id,
            &self.client_msg,
            server_msg,
            &self.observed_spki,
        )
    }
}

struct PendingSpake2Attempt {
    expected_client_mac: Zeroizing<[u8; 32]>,
    client_name: String,
    role: LinkRole,
}

struct ActivePairingSession {
    pairing_id: String,
    app_qr_code: Zeroizing<String>,
    manual_spake2_code: Zeroizing<String>,
    browser_bootstrap_code: Zeroizing<String>,
    browser_code: Zeroizing<String>,
    role: LinkRole,
    attempts_remaining: u8,
    /// The 6-digit browser code typed without the pairing link has its own five tries,
    /// so guessing it never ends the session for the app QR or a SPAKE2 exchange under way.
    short_attempts_remaining: u8,
    short_attempts_by_ip: HashMap<String, u8>,
    created_at_ms: i64,
    expires_at_ms: i64,
    spake2_attempts: HashMap<String, PendingSpake2Attempt>,
}

impl ActivePairingSession {
    fn info(&self) -> PairingSessionInfo {
        PairingSessionInfo {
            pairing_id: self.pairing_id.clone(),
            app_qr_code: (*self.app_qr_code).clone(),
            manual_spake2_code: (*self.manual_spake2_code).clone(),
            browser_bootstrap_code: (*self.browser_bootstrap_code).clone(),
            browser_code: (*self.browser_code).clone(),
            role: self.role,
            attempts_remaining: self.attempts_remaining,
            created_at_ms: self.created_at_ms,
            expires_at_ms: self.expires_at_ms,
        }
    }
}

/// Manages single active pairing session, atomic 5-attempt budget, purpose separation,
/// 2-round SPAKE2 channel binding, and browser approval handoff.
#[derive(Default)]
pub struct PairingManager {
    active: Option<ActivePairingSession>,
    pending_browser_approval: Option<PendingHostBrowserApproval>,
}

impl PairingManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts (or replaces) the single active pairing session with a 3-minute TTL and 5-attempt budget.
    pub fn start_session(
        &mut self,
        role: LinkRole,
        current_peer_count: usize,
        now_ms: i64,
    ) -> Result<PairingSessionInfo> {
        if current_peer_count >= MAX_PEERS {
            return Err(LinkError::PeerLimitReached { max: MAX_PEERS });
        }

        let manual_spake2_code = generate_six_digit_code();
        let browser_code = loop {
            let code = generate_six_digit_code();
            if *code != *manual_spake2_code {
                break code;
            }
        };
        let session = ActivePairingSession {
            pairing_id: Uuid::new_v4().to_string(),
            app_qr_code: generate_random_token(),
            manual_spake2_code,
            browser_bootstrap_code: generate_random_token(),
            browser_code,
            role,
            attempts_remaining: MAX_PAIRING_ATTEMPTS,
            short_attempts_remaining: MAX_PAIRING_ATTEMPTS,
            short_attempts_by_ip: HashMap::new(),
            created_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(PAIRING_TTL_MS),
            spake2_attempts: HashMap::new(),
        };
        let info = session.info();
        self.active = Some(session);
        Ok(info)
    }

    pub fn cancel_session(&mut self) {
        self.active = None;
    }

    /// Returns the active session info if present and not expired; clears expired sessions.
    pub fn active_session(&mut self, now_ms: i64) -> Option<PairingSessionInfo> {
        if self
            .active
            .as_ref()
            .is_some_and(|s| now_ms >= s.expires_at_ms)
        {
            self.active = None;
        }
        self.active.as_ref().map(ActivePairingSession::info)
    }

    /// Returns the pending browser approval request if present and not expired.
    pub fn pending_browser_approval(&mut self, now_ms: i64) -> Option<PendingHostBrowserApproval> {
        if self
            .pending_browser_approval
            .as_ref()
            .is_some_and(|p| now_ms >= p.expires_at_ms)
        {
            self.pending_browser_approval = None;
        }
        self.pending_browser_approval.clone()
    }

    /// Path 1 (`AppQr`): verifies `pairing_id` + constant-time `app_qr_code`, consumes the session,
    /// and mints a 32-byte CSPRNG `link_token` + SHA-256 `PeerRecord`.
    pub fn redeem_app_qr(
        &mut self,
        pairing_id: &str,
        submitted_code: &str,
        client_name: &str,
        current_peer_count: usize,
        now_ms: i64,
    ) -> Result<MintedAppPeer> {
        self.ensure_peer_capacity(current_peer_count)?;
        self.reserve_attempt(pairing_id, now_ms)?;

        let (matched_qr, role) = {
            let Some(session) = self.active.as_ref() else {
                return Err(LinkError::NoActivePairingSession);
            };
            (
                ct_str_eq(submitted_code, &session.app_qr_code),
                session.role,
            )
        };

        if !matched_qr {
            self.invalidate_if_exhausted();
            return Err(LinkError::InvalidPairingCredential);
        }

        // Consume session atomically BEFORE minting credentials.
        self.active = None;
        Ok(mint_app_peer(client_name, role, now_ms))
    }

    /// Path 2 (`ManualSpake2`, Round 1): atomically reserves 1 attempt before verifying,
    /// runs `spake2::start_b` + `finish`, and returns `{ attempt_id, server_spake_msg, host_mac }`.
    pub fn start_spake2(
        &mut self,
        pairing_id: &str,
        client_name: &str,
        client_spake_msg: &[u8],
        host_spki_sha256: &[u8; 32],
        current_peer_count: usize,
        now_ms: i64,
    ) -> Result<Spake2ServerRound1Output> {
        self.ensure_peer_capacity(current_peer_count)?;
        self.reserve_attempt(pairing_id, now_ms)?;

        let (manual_code, role) = {
            let Some(session) = self.active.as_ref() else {
                return Err(LinkError::NoActivePairingSession);
            };
            (session.manual_spake2_code.clone(), session.role)
        };

        let (state, server_spake_msg) = Spake2::<Ed25519Group>::start_b(
            &Password::new(manual_code.as_bytes()),
            &Identity::new(SPAKE2_ID_CLIENT),
            &Identity::new(SPAKE2_ID_HOST),
        );
        let shared_key = match state.finish(client_spake_msg) {
            Ok(k) => Zeroizing::new(k),
            Err(_) => {
                self.invalidate_if_exhausted();
                return Err(LinkError::Spake2VerificationFailed);
            }
        };

        let attempt_id = Uuid::new_v4().to_string();
        let host_mac = compute_spake2_mac(
            &shared_key,
            MAC_LABEL_HOST,
            role,
            pairing_id,
            &attempt_id,
            client_spake_msg,
            &server_spake_msg,
            host_spki_sha256,
        )?;
        let expected_client_mac = Zeroizing::new(compute_spake2_mac(
            &shared_key,
            MAC_LABEL_CLIENT,
            role,
            pairing_id,
            &attempt_id,
            client_spake_msg,
            &server_spake_msg,
            host_spki_sha256,
        )?);

        if let Some(session) = self.active.as_mut() {
            session.spake2_attempts.insert(
                attempt_id.clone(),
                PendingSpake2Attempt {
                    expected_client_mac,
                    client_name: sanitize_client_name(client_name, "Sandcastle App"),
                    role,
                },
            );
        }

        Ok(Spake2ServerRound1Output {
            attempt_id,
            server_spake_msg,
            host_mac,
            role,
        })
    }

    /// Path 2 (`ManualSpake2`, Round 2): verifies `client_mac` in constant time and atomically
    /// consumes the pairing session BEFORE minting the `link_token`.
    pub fn finish_spake2(
        &mut self,
        pairing_id: &str,
        attempt_id: &str,
        client_mac: &[u8; 32],
        current_peer_count: usize,
        now_ms: i64,
    ) -> Result<MintedAppPeer> {
        self.ensure_peer_capacity(current_peer_count)?;
        self.validate_session_active(pairing_id, now_ms)?;

        let attempt = {
            let Some(session) = self.active.as_mut() else {
                return Err(LinkError::NoActivePairingSession);
            };
            session
                .spake2_attempts
                .remove(attempt_id)
                .ok_or(LinkError::InvalidSpake2State)?
        };

        if !bool::from(attempt.expected_client_mac.ct_eq(client_mac)) {
            self.invalidate_if_exhausted();
            return Err(LinkError::Spake2VerificationFailed);
        }

        // Consume session atomically BEFORE minting credentials.
        self.active = None;
        Ok(mint_app_peer(&attempt.client_name, attempt.role, now_ms))
    }

    /// Path 3 (`BrowserBootstrap`): verifies the browser credential and transitions to a
    /// pending host-local approval request (carrying User-Agent and remote IP for the host modal).
    /// With `pairing_id` (the `#p=` QR link) the bootstrap token or the 6-digit browser code is
    /// accepted; without it only the 6-digit browser code of the single active session is.
    pub fn start_browser_bootstrap(
        &mut self,
        input: BrowserBootstrapInput<'_>,
        current_peer_count: usize,
        now_ms: i64,
    ) -> Result<PendingHostBrowserApproval> {
        self.ensure_peer_capacity(current_peer_count)?;
        let code = input.code.trim();
        let pairing_id = input.pairing_id.map(str::trim).filter(|id| !id.is_empty());
        let short =
            pairing_id.is_none() || (code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
        let matched = if short {
            // Every try at the 6-digit code draws on one budget, with or without the QR link.
            let pairing_id = match pairing_id {
                Some(id) => id.to_owned(),
                None => self
                    .active
                    .as_ref()
                    .map(|s| s.pairing_id.clone())
                    .ok_or(LinkError::NoActivePairingSession)?,
            };
            self.validate_session_active(&pairing_id, now_ms)?;
            let Some(session) = self.active.as_mut() else {
                return Err(LinkError::NoActivePairingSession);
            };
            let tries = session
                .short_attempts_by_ip
                .entry(input.remote_ip.trim().to_owned())
                .or_default();
            if session.short_attempts_remaining == 0 || *tries >= MAX_SHORT_CODE_ATTEMPTS_PER_IP {
                return Err(LinkError::PairingAttemptsExhausted);
            }
            *tries += 1;
            session.short_attempts_remaining -= 1;
            ct_str_eq(code, &session.browser_code)
        } else {
            let pairing_id = pairing_id.ok_or(LinkError::NoActivePairingSession)?;
            self.reserve_attempt(pairing_id, now_ms)?;
            let Some(session) = self.active.as_ref() else {
                return Err(LinkError::NoActivePairingSession);
            };
            ct_str_eq(code, &session.browser_bootstrap_code)
        };

        if !matched {
            self.invalidate_if_exhausted();
            return Err(LinkError::InvalidPairingCredential);
        }

        // Consume pairing session before transitioning to pending host approval.
        self.active = None;
        let pending = PendingHostBrowserApproval {
            request_id: Uuid::new_v4().to_string(),
            client_name: sanitize_client_name(input.client_name.unwrap_or(""), "Browser"),
            user_agent: input.user_agent.trim().to_owned(),
            remote_ip: input.remote_ip.trim().to_owned(),
            created_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(BROWSER_APPROVAL_TTL_MS),
        };
        self.pending_browser_approval = Some(pending.clone());
        Ok(pending)
    }

    /// Host local approval of a pending browser pairing request.
    /// Emits a cookie token + separate CSRF token and strictly caps the role at `LinkRole::Chat`.
    pub fn approve_browser_pairing(
        &mut self,
        request_id: &str,
        current_peer_count: usize,
        now_ms: i64,
    ) -> Result<MintedBrowserPeer> {
        self.ensure_peer_capacity(current_peer_count)?;

        let Some(pending) = self.pending_browser_approval.as_ref() else {
            return Err(LinkError::PendingApprovalNotFound);
        };
        if !ct_str_eq(request_id, &pending.request_id) {
            return Err(LinkError::PendingApprovalNotFound);
        }
        if now_ms >= pending.expires_at_ms {
            self.pending_browser_approval = None;
            return Err(LinkError::PendingApprovalExpired);
        }

        let Some(approved) = self.pending_browser_approval.take() else {
            return Err(LinkError::PendingApprovalNotFound);
        };

        let cookie_token = generate_random_token();
        let csrf_token = generate_random_token();
        let token_sha256_hex = sha256_token_hex(&cookie_token);

        let peer = PeerRecord {
            peer_id: Uuid::new_v4().to_string(),
            name: approved.client_name,
            kind: PeerKind::Browser,
            role: LinkRole::Chat, // Strictly capped at Chat for browsers
            token_sha256_hex,
            created_at_ms: now_ms,
            last_seen_at_ms: now_ms,
            user_agent: (!approved.user_agent.is_empty()).then_some(approved.user_agent),
            remote_ip: (!approved.remote_ip.is_empty()).then_some(approved.remote_ip),
        };

        Ok(MintedBrowserPeer {
            peer,
            cookie_token,
            csrf_token,
        })
    }

    pub fn reject_browser_pairing(&mut self, request_id: &str) -> Result<()> {
        let Some(pending) = self.pending_browser_approval.as_ref() else {
            return Err(LinkError::PendingApprovalNotFound);
        };
        if !ct_str_eq(request_id, &pending.request_id) {
            return Err(LinkError::PendingApprovalNotFound);
        }
        self.pending_browser_approval = None;
        Ok(())
    }

    fn ensure_peer_capacity(&self, current_peer_count: usize) -> Result<()> {
        if current_peer_count >= MAX_PEERS {
            return Err(LinkError::PeerLimitReached { max: MAX_PEERS });
        }
        Ok(())
    }

    fn validate_session_active(&mut self, pairing_id: &str, now_ms: i64) -> Result<()> {
        let Some(session) = self.active.as_ref() else {
            return Err(LinkError::NoActivePairingSession);
        };
        if now_ms >= session.expires_at_ms {
            self.active = None;
            return Err(LinkError::PairingExpired);
        }
        if !ct_str_eq(pairing_id, &session.pairing_id) {
            return Err(LinkError::NoActivePairingSession);
        }
        Ok(())
    }

    /// Atomically reserves 1 attempt from the session's 5-attempt budget BEFORE verifying.
    /// If budget is already 0, invalidates the session immediately and returns `PairingAttemptsExhausted`.
    fn reserve_attempt(&mut self, pairing_id: &str, now_ms: i64) -> Result<()> {
        self.validate_session_active(pairing_id, now_ms)?;
        let Some(session) = self.active.as_mut() else {
            return Err(LinkError::NoActivePairingSession);
        };
        if session.attempts_remaining == 0 {
            self.invalidate_if_exhausted();
            return Err(LinkError::PairingAttemptsExhausted);
        }
        session.attempts_remaining -= 1;
        Ok(())
    }

    /// A SPAKE2 exchange already past its first round may still finish.
    fn invalidate_if_exhausted(&mut self) {
        if self
            .active
            .as_ref()
            .is_some_and(|s| s.attempts_remaining == 0 && s.spake2_attempts.is_empty())
        {
            self.active = None;
        }
    }
}

/// Generates a 32-byte CSPRNG token encoded as base64url (no-pad).
pub fn generate_random_token() -> Zeroizing<String> {
    let mut raw = Zeroizing::new([0u8; 32]);
    OsRng.fill_bytes(&mut raw[..]);
    Zeroizing::new(URL_SAFE_NO_PAD.encode(&raw[..]))
}

/// Generates a uniform random 6-digit numeric pairing code (`000000`..=`999999`).
pub fn generate_six_digit_code() -> Zeroizing<String> {
    let code: u32 = OsRng.gen_range(0..1_000_000);
    Zeroizing::new(format!("{code:06}"))
}

/// Computes SHA-256 of a raw link or cookie token.
pub fn sha256_token(token: &str) -> [u8; 32] {
    let digest = Sha256::digest(token.as_bytes());
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// Computes lowercase hex SHA-256 of a raw link or cookie token.
pub fn sha256_token_hex(token: &str) -> String {
    encode_spki_hex(&sha256_token(token))
}

/// Constant-time verification of a candidate token against a stored 32-byte SHA-256 hash.
pub fn verify_token_hash_bytes(candidate_token: &str, expected_sha256: &[u8; 32]) -> bool {
    let observed = sha256_token(candidate_token);
    bool::from(observed.ct_eq(expected_sha256))
}

/// Constant-time verification of a candidate token against a stored hex-encoded SHA-256 hash.
pub fn verify_token_hash(candidate_token: &str, expected_sha256_hex: &str) -> bool {
    let Ok(expected) = decode_spki_hex(expected_sha256_hex) else {
        return false;
    };
    verify_token_hash_bytes(candidate_token, &expected)
}

fn mint_app_peer(client_name: &str, role: LinkRole, now_ms: i64) -> MintedAppPeer {
    let link_token = generate_random_token();
    let token_sha256_hex = sha256_token_hex(&link_token);
    let peer = PeerRecord {
        peer_id: Uuid::new_v4().to_string(),
        name: sanitize_client_name(client_name, "Sandcastle App"),
        kind: PeerKind::App,
        role,
        token_sha256_hex,
        created_at_ms: now_ms,
        last_seen_at_ms: now_ms,
        user_agent: None,
        remote_ip: None,
    };
    MintedAppPeer { peer, link_token }
}

fn sanitize_client_name(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.chars().take(64).collect()
    }
}

fn ct_str_eq(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    bool::from(a_bytes.ct_eq(b_bytes))
}

#[allow(clippy::too_many_arguments)]
fn compute_spake2_mac(
    shared_key: &[u8],
    direction_label: &[u8],
    role: LinkRole,
    pairing_id: &str,
    attempt_id: &str,
    client_msg: &[u8],
    server_msg: &[u8],
    host_spki: &[u8; 32],
) -> Result<[u8; 32]> {
    let mut mac = HmacSha256::new_from_slice(shared_key)
        .map_err(|e| LinkError::Crypto(format!("invalid HMAC key length: {e}")))?;

    let fields: [&[u8]; 8] = [
        SPAKE2_PROTOCOL_VERSION,
        direction_label,
        role.as_str().as_bytes(),
        pairing_id.as_bytes(),
        attempt_id.as_bytes(),
        client_msg,
        server_msg,
        host_spki,
    ];
    for field in fields {
        let len = u32::try_from(field.len())
            .map_err(|_| LinkError::Crypto("SPAKE2 transcript field too large".into()))?;
        mac.update(&len.to_be_bytes());
        mac.update(field);
    }

    let bytes = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: i64 = 1_700_000_000_000;
    const HOST_SPKI: [u8; 32] = [0x42; 32];
    const MITM_SPKI: [u8; 32] = [0x99; 32];

    #[test]
    fn no_active_session_returns_404_error() {
        let mut mgr = PairingManager::new();
        let err = mgr
            .redeem_app_qr("missing", "code", "Phone", 0, T0)
            .err()
            .unwrap();
        assert!(matches!(err, LinkError::NoActivePairingSession));
        assert_eq!(err.http_status(), 404);
    }

    #[test]
    fn app_qr_pairing_succeeds_and_consumes_session_once() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Manage, 0, T0).unwrap();

        let minted = mgr
            .redeem_app_qr(&session.pairing_id, &session.app_qr_code, "Pixel 9", 0, T0)
            .unwrap();
        assert_eq!(minted.peer.kind, PeerKind::App);
        assert_eq!(minted.peer.role, LinkRole::Manage);
        assert!(verify_token_hash(
            &minted.link_token,
            &minted.peer.token_sha256_hex
        ));
        assert!(!verify_token_hash(
            "wrong-token",
            &minted.peer.token_sha256_hex
        ));

        // Second use MUST fail (session already consumed).
        assert!(matches!(
            mgr.redeem_app_qr(&session.pairing_id, &session.app_qr_code, "Pixel 9", 1, T0),
            Err(LinkError::NoActivePairingSession)
        ));
    }

    #[test]
    fn spake2_two_round_succeeds_end_to_end() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();

        let (client_r1, client_msg) =
            Spake2ClientRound1::start(&session.manual_spake2_code, HOST_SPKI);
        let server_r1 = mgr
            .start_spake2(
                &session.pairing_id,
                "Android Tab",
                &client_msg,
                &HOST_SPKI,
                0,
                T0 + 1000,
            )
            .unwrap();

        let client_mac = client_r1
            .finish_and_verify(
                &server_r1.server_spake_msg,
                &server_r1.host_mac,
                &session.pairing_id,
                &server_r1.attempt_id,
                server_r1.role,
            )
            .unwrap();

        let minted = mgr
            .finish_spake2(
                &session.pairing_id,
                &server_r1.attempt_id,
                &client_mac,
                0,
                T0 + 2000,
            )
            .unwrap();

        assert_eq!(minted.peer.name, "Android Tab");
        assert_eq!(minted.peer.role, LinkRole::Chat);
        assert!(verify_token_hash(
            &minted.link_token,
            &minted.peer.token_sha256_hex
        ));
        assert!(mgr.active_session(T0 + 2000).is_none());
    }

    #[test]
    fn spake2_mitm_relay_with_different_spki_fails_channel_binding() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Manage, 0, T0).unwrap();

        // Client observes MITM's certificate SPKI, while MITM relays SPAKE2 messages to real host.
        let (client_r1, client_msg) =
            Spake2ClientRound1::start(&session.manual_spake2_code, MITM_SPKI);
        let server_r1 = mgr
            .start_spake2(
                &session.pairing_id,
                "Victim",
                &client_msg,
                &HOST_SPKI,
                0,
                T0 + 1000,
            )
            .unwrap();

        let err = client_r1
            .finish_and_verify(
                &server_r1.server_spake_msg,
                &server_r1.host_mac,
                &session.pairing_id,
                &server_r1.attempt_id,
                server_r1.role,
            )
            .unwrap_err();
        assert!(matches!(err, LinkError::Spake2VerificationFailed));
    }

    #[test]
    fn browser_bootstrap_code_rejected_on_app_qr_and_spake2() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Manage, 0, T0).unwrap();

        // 1. Browser bootstrap code presented to App QR endpoint -> same 401 as any wrong code
        let err = mgr
            .redeem_app_qr(
                &session.pairing_id,
                &session.browser_bootstrap_code,
                "MaliciousApp",
                0,
                T0,
            )
            .err()
            .unwrap();
        assert!(matches!(err, LinkError::InvalidPairingCredential));

        // 2. Browser bootstrap code used as SPAKE2 password -> MAC verification fails
        let (client_r1, client_msg) =
            Spake2ClientRound1::start(&session.browser_bootstrap_code, HOST_SPKI);
        let server_r1 = mgr
            .start_spake2(
                &session.pairing_id,
                "MaliciousApp",
                &client_msg,
                &HOST_SPKI,
                0,
                T0 + 100,
            )
            .unwrap();
        let err = client_r1
            .finish_and_verify(
                &server_r1.server_spake_msg,
                &server_r1.host_mac,
                &session.pairing_id,
                &server_r1.attempt_id,
                server_r1.role,
            )
            .unwrap_err();
        assert!(matches!(err, LinkError::Spake2VerificationFailed));

        // 3. App QR code presented to Browser Bootstrap endpoint -> same 401 as any wrong code
        let err = mgr
            .start_browser_bootstrap(
                BrowserBootstrapInput {
                    pairing_id: Some(&session.pairing_id),
                    code: &session.app_qr_code,
                    client_name: Some("Safari"),
                    user_agent: "Mozilla/5.0",
                    remote_ip: "192.168.1.50",
                },
                0,
                T0 + 200,
            )
            .unwrap_err();
        assert!(matches!(err, LinkError::InvalidPairingCredential));
    }

    #[test]
    fn browser_bootstrap_requires_host_approval_and_caps_role_at_chat() {
        let mut mgr = PairingManager::new();
        // Host started session with Manage role for apps, but browser MUST still be capped at Chat.
        let session = mgr.start_session(LinkRole::Manage, 0, T0).unwrap();

        let pending = mgr
            .start_browser_bootstrap(
                BrowserBootstrapInput {
                    pairing_id: Some(&session.pairing_id),
                    code: &session.browser_bootstrap_code,
                    client_name: Some("Mobile Chrome"),
                    user_agent: "Mozilla/5.0 Android",
                    remote_ip: "192.168.1.77",
                },
                0,
                T0 + 500,
            )
            .unwrap();
        assert_eq!(pending.remote_ip, "192.168.1.77");
        assert_eq!(pending.user_agent, "Mozilla/5.0 Android");
        assert!(mgr.active_session(T0 + 500).is_none());

        let minted = mgr
            .approve_browser_pairing(&pending.request_id, 0, T0 + 1000)
            .unwrap();
        assert_eq!(minted.peer.kind, PeerKind::Browser);
        assert_eq!(minted.peer.role, LinkRole::Chat);
        assert_ne!(&*minted.cookie_token, &*minted.csrf_token);
        assert!(verify_token_hash(
            &minted.cookie_token,
            &minted.peer.token_sha256_hex
        ));
    }

    fn short_code_input<'a>(code: &'a str) -> BrowserBootstrapInput<'a> {
        BrowserBootstrapInput {
            pairing_id: None,
            code,
            client_name: Some("Desktop Firefox"),
            user_agent: "Mozilla/5.0 Windows",
            remote_ip: "192.168.1.20",
        }
    }

    const SHORT_CODE_IPS: [&str; 5] = [
        "192.168.1.31",
        "192.168.1.32",
        "192.168.1.33",
        "192.168.1.34",
        "192.168.1.35",
    ];

    fn wrong_six_digits(session: &PairingSessionInfo) -> String {
        (0..10)
            .map(|d| format!("{d}{d}{d}{d}{d}{d}"))
            .find(|c| *c != session.browser_code && *c != session.manual_spake2_code)
            .unwrap()
    }

    #[test]
    fn browser_code_is_a_separate_six_digit_credential() {
        let mut mgr = PairingManager::new();
        for _ in 0..64 {
            let s = mgr.start_session(LinkRole::Manage, 0, T0).unwrap();
            assert_eq!(s.browser_code.len(), 6);
            assert!(s.browser_code.bytes().all(|b| b.is_ascii_digit()));
            assert_ne!(s.browser_code, s.manual_spake2_code);
        }
    }

    #[test]
    fn browser_code_without_pairing_id_needs_host_approval_and_caps_chat() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Manage, 0, T0).unwrap();

        let pending = mgr
            .start_browser_bootstrap(short_code_input(&session.browser_code), 0, T0 + 100)
            .unwrap();
        assert_eq!(pending.client_name, "Desktop Firefox");
        assert_eq!(pending.remote_ip, "192.168.1.20");
        assert!(mgr.active_session(T0 + 100).is_none());

        let minted = mgr
            .approve_browser_pairing(&pending.request_id, 0, T0 + 200)
            .unwrap();
        assert_eq!(minted.peer.kind, PeerKind::Browser);
        assert_eq!(minted.peer.role, LinkRole::Chat);
    }

    #[test]
    fn browser_code_also_accepted_with_matching_pairing_id() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();
        let mut input = short_code_input(&session.browser_code);
        input.pairing_id = Some(&session.pairing_id);
        assert!(mgr.start_browser_bootstrap(input, 0, T0 + 100).is_ok());
    }

    #[test]
    fn short_path_rejects_other_purpose_codes_without_revealing_them() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();
        for code in [
            session.manual_spake2_code.as_str(),
            session.browser_bootstrap_code.as_str(),
            session.app_qr_code.as_str(),
        ] {
            let err = mgr
                .start_browser_bootstrap(short_code_input(code), 0, T0 + 100)
                .unwrap_err();
            assert!(matches!(err, LinkError::InvalidPairingCredential));
        }
        assert_eq!(
            mgr.active_session(T0 + 100).unwrap().attempts_remaining,
            MAX_PAIRING_ATTEMPTS
        );
    }

    #[test]
    fn the_six_digit_code_has_one_budget_with_or_without_the_qr_link() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();
        let wrong = wrong_six_digits(&session);
        for i in 0..MAX_PAIRING_ATTEMPTS {
            let mut input = short_code_input(&wrong);
            input.remote_ip = SHORT_CODE_IPS[usize::from(i)];
            if i % 2 == 0 {
                input.pairing_id = Some(&session.pairing_id);
            }
            let err = mgr
                .start_browser_bootstrap(input, 0, T0 + i64::from(i))
                .unwrap_err();
            assert!(matches!(err, LinkError::InvalidPairingCredential));
        }
        for linked in [false, true] {
            let mut input = short_code_input(&session.browser_code);
            if linked {
                input.pairing_id = Some(&session.pairing_id);
            }
            let err = mgr.start_browser_bootstrap(input, 0, T0 + 20).unwrap_err();
            assert!(matches!(err, LinkError::PairingAttemptsExhausted));
        }
        assert_eq!(
            mgr.active_session(T0 + 20).unwrap().attempts_remaining,
            MAX_PAIRING_ATTEMPTS
        );
        let mut token = short_code_input(&session.browser_bootstrap_code);
        token.pairing_id = Some(&session.pairing_id);
        assert!(mgr.start_browser_bootstrap(token, 0, T0 + 30).is_ok());
    }

    #[test]
    fn one_address_runs_out_of_short_code_tries_before_the_session_does() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();
        let wrong = wrong_six_digits(&session);
        for i in 0..MAX_SHORT_CODE_ATTEMPTS_PER_IP {
            let err = mgr
                .start_browser_bootstrap(short_code_input(&wrong), 0, T0 + i64::from(i))
                .unwrap_err();
            assert!(matches!(err, LinkError::InvalidPairingCredential));
        }
        let err = mgr
            .start_browser_bootstrap(short_code_input(&session.browser_code), 0, T0 + 10)
            .unwrap_err();
        assert!(matches!(err, LinkError::PairingAttemptsExhausted));

        let mut other = short_code_input(&wrong);
        other.remote_ip = SHORT_CODE_IPS[0];
        let err = mgr.start_browser_bootstrap(other, 0, T0 + 11).unwrap_err();
        assert!(matches!(err, LinkError::InvalidPairingCredential));
        let mut other = short_code_input(&wrong);
        other.remote_ip = SHORT_CODE_IPS[1];
        let err = mgr.start_browser_bootstrap(other, 0, T0 + 12).unwrap_err();
        assert!(matches!(err, LinkError::InvalidPairingCredential));
        let mut last = short_code_input(&session.browser_code);
        last.remote_ip = SHORT_CODE_IPS[2];
        let err = mgr.start_browser_bootstrap(last, 0, T0 + 13).unwrap_err();
        assert!(matches!(err, LinkError::PairingAttemptsExhausted));
    }

    #[test]
    fn wrong_short_codes_lock_only_the_short_code() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();
        let wrong = wrong_six_digits(&session);
        let (client, msg) = Spake2ClientRound1::start(&session.manual_spake2_code, HOST_SPKI);
        let round1 = mgr
            .start_spake2(&session.pairing_id, "Phone", &msg, &HOST_SPKI, 0, T0)
            .unwrap();

        for i in 1..=MAX_PAIRING_ATTEMPTS {
            let mut input = short_code_input(&wrong);
            input.remote_ip = SHORT_CODE_IPS[usize::from(i - 1)];
            let err = mgr
                .start_browser_bootstrap(input, 0, T0 + i64::from(i))
                .unwrap_err();
            assert!(matches!(err, LinkError::InvalidPairingCredential));
        }
        let err = mgr
            .start_browser_bootstrap(short_code_input(&session.browser_code), 0, T0 + 10)
            .unwrap_err();
        assert!(matches!(err, LinkError::PairingAttemptsExhausted));
        assert_eq!(
            mgr.active_session(T0 + 10).unwrap().attempts_remaining,
            MAX_PAIRING_ATTEMPTS - 1
        );

        let mac = client
            .finish_and_verify(
                &round1.server_spake_msg,
                &round1.host_mac,
                &session.pairing_id,
                &round1.attempt_id,
                round1.role,
            )
            .unwrap();
        mgr.finish_spake2(&session.pairing_id, &round1.attempt_id, &mac, 0, T0 + 20)
            .unwrap();
    }

    #[test]
    fn exhausted_budget_keeps_a_spake2_exchange_under_way() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();
        for _ in 1..MAX_PAIRING_ATTEMPTS {
            assert!(mgr
                .redeem_app_qr(&session.pairing_id, "wrong", "App", 0, T0)
                .is_err());
        }
        let (client, msg) = Spake2ClientRound1::start(&session.manual_spake2_code, HOST_SPKI);
        let round1 = mgr
            .start_spake2(&session.pairing_id, "Phone", &msg, &HOST_SPKI, 0, T0)
            .unwrap();
        let err = mgr
            .redeem_app_qr(&session.pairing_id, "wrong", "App", 0, T0 + 1)
            .err()
            .unwrap();
        assert!(matches!(err, LinkError::PairingAttemptsExhausted));
        let mac = client
            .finish_and_verify(
                &round1.server_spake_msg,
                &round1.host_mac,
                &session.pairing_id,
                &round1.attempt_id,
                round1.role,
            )
            .unwrap();
        mgr.finish_spake2(&session.pairing_id, &round1.attempt_id, &mac, 0, T0 + 2)
            .unwrap();
        assert!(mgr.active_session(T0 + 2).is_none());
    }

    #[test]
    fn browser_code_without_session_or_after_expiry_fails() {
        let mut mgr = PairingManager::new();
        assert!(matches!(
            mgr.start_browser_bootstrap(short_code_input("123456"), 0, T0),
            Err(LinkError::NoActivePairingSession)
        ));
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();
        assert!(matches!(
            mgr.start_browser_bootstrap(
                short_code_input(&session.browser_code),
                0,
                T0 + PAIRING_TTL_MS
            ),
            Err(LinkError::PairingExpired)
        ));
    }

    #[test]
    fn browser_code_rejected_on_app_qr_and_spake2() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Manage, 0, T0).unwrap();

        let err = mgr
            .redeem_app_qr(&session.pairing_id, &session.browser_code, "App", 0, T0)
            .err()
            .unwrap();
        assert!(matches!(err, LinkError::InvalidPairingCredential));

        let (client_r1, client_msg) = Spake2ClientRound1::start(&session.browser_code, HOST_SPKI);
        let server_r1 = mgr
            .start_spake2(
                &session.pairing_id,
                "App",
                &client_msg,
                &HOST_SPKI,
                0,
                T0 + 100,
            )
            .unwrap();
        let err = client_r1
            .finish_and_verify(
                &server_r1.server_spake_msg,
                &server_r1.host_mac,
                &session.pairing_id,
                &server_r1.attempt_id,
                server_r1.role,
            )
            .unwrap_err();
        assert!(matches!(err, LinkError::Spake2VerificationFailed));
    }

    #[test]
    fn five_attempt_budget_counts_incomplete_spake2_and_invalidates_session() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();

        // 5 incomplete start_spake2 calls exhaust the entire 5-attempt budget.
        for i in 0..MAX_PAIRING_ATTEMPTS {
            let (_c, msg) = Spake2ClientRound1::start("000000", HOST_SPKI);
            let res = mgr.start_spake2(
                &session.pairing_id,
                "Attacker",
                &msg,
                &HOST_SPKI,
                0,
                T0 + i64::from(i) * 100,
            );
            assert!(res.is_ok(), "attempt {i} should consume budget");
        }

        // 6th call sees budget exhausted. Only the exchanges already under way may still finish.
        let (_c, msg) = Spake2ClientRound1::start(&session.manual_spake2_code, HOST_SPKI);
        let err = mgr
            .start_spake2(&session.pairing_id, "Legit", &msg, &HOST_SPKI, 0, T0 + 1000)
            .unwrap_err();
        assert!(matches!(err, LinkError::PairingAttemptsExhausted));
        assert_eq!(mgr.active_session(T0 + 1000).unwrap().attempts_remaining, 0);

        // Nothing new gets through.
        let err = mgr
            .redeem_app_qr(
                &session.pairing_id,
                &session.app_qr_code,
                "Legit",
                0,
                T0 + 1000,
            )
            .err()
            .unwrap();
        assert!(matches!(err, LinkError::PairingAttemptsExhausted));
    }

    #[test]
    fn expired_session_fails_and_clears() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();

        let err = mgr
            .redeem_app_qr(
                &session.pairing_id,
                &session.app_qr_code,
                "LateClient",
                0,
                T0 + PAIRING_TTL_MS,
            )
            .err()
            .unwrap();
        assert!(matches!(err, LinkError::PairingExpired));
        assert!(mgr.active_session(T0 + PAIRING_TTL_MS).is_none());
    }

    #[test]
    fn max_peers_limit_enforced() {
        let mut mgr = PairingManager::new();
        assert!(matches!(
            mgr.start_session(LinkRole::Chat, MAX_PEERS, T0),
            Err(LinkError::PeerLimitReached { max: MAX_PEERS })
        ));

        let session = mgr
            .start_session(LinkRole::Chat, MAX_PEERS - 1, T0)
            .unwrap();
        // If peer count reached MAX_PEERS before redemption completes, redemption is rejected.
        assert!(matches!(
            mgr.redeem_app_qr(
                &session.pairing_id,
                &session.app_qr_code,
                "NinthPeer",
                MAX_PEERS,
                T0 + 100,
            ),
            Err(LinkError::PeerLimitReached { max: MAX_PEERS })
        ));
    }

    #[test]
    fn spake2_finish_rejects_bad_client_mac_and_prevents_attempt_replay() {
        let mut mgr = PairingManager::new();
        let session = mgr.start_session(LinkRole::Chat, 0, T0).unwrap();

        let (_client_r1, client_msg) =
            Spake2ClientRound1::start(&session.manual_spake2_code, HOST_SPKI);
        let server_r1 = mgr
            .start_spake2(
                &session.pairing_id,
                "Client",
                &client_msg,
                &HOST_SPKI,
                0,
                T0 + 100,
            )
            .unwrap();

        let bad_mac = [0u8; 32];
        assert!(matches!(
            mgr.finish_spake2(
                &session.pairing_id,
                &server_r1.attempt_id,
                &bad_mac,
                0,
                T0 + 200,
            ),
            Err(LinkError::Spake2VerificationFailed)
        ));

        // Attempt ID is single-use and cannot be retried.
        assert!(matches!(
            mgr.finish_spake2(
                &session.pairing_id,
                &server_r1.attempt_id,
                &bad_mac,
                0,
                T0 + 300,
            ),
            Err(LinkError::InvalidSpake2State)
        ));
    }
}
