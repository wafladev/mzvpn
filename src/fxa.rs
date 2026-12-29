use crate::net::{Http, RemoteConfig};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

const FIREFOX_CLIENT_ID: &str = "5882386c6d801776";
const OAUTH_SCOPE: &str = "profile https://identity.mozilla.com/apps/vpn";
const PROTOCOL_VERSION: &str = "identity.mozilla.com/picl/v1/";
const FXA_SERVER: &str = "https://api.accounts.firefox.com/v1";
const PBKDF2_ROUNDS: u32 = 1000;
const DEFAULT_TOKEN_TTL: i64 = 24 * 60 * 60;

#[derive(Debug, Clone)]
pub struct FxaError {
    pub status: u16,
    pub errno: i64,
    pub message: String,
    pub body: String,
}

impl std::fmt::Display for FxaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.message.is_empty() {
            write!(f, "{}", self.message)
        } else {
            write!(f, "Firefox Accounts error (HTTP {})", self.status)
        }
    }
}

impl std::error::Error for FxaError {}

impl FxaError {
    fn from_response(status: u16, body: &[u8]) -> Self {
        #[derive(Deserialize)]
        struct Body {
            #[serde(default)]
            errno: i64,
            #[serde(default)]
            error: String,
            #[serde(default)]
            message: String,
        }
        let parsed: Body = serde_json::from_slice(body).unwrap_or(Body {
            errno: 0,
            error: String::new(),
            message: String::new(),
        });
        let message = if !parsed.message.is_empty() {
            parsed.message
        } else if !parsed.error.is_empty() {
            parsed.error
        } else {
            format!("Firefox Accounts rejected the request (HTTP {status})")
        };
        Self {
            status,
            errno: parsed.errno,
            message,
            body: String::from_utf8_lossy(body).into_owned(),
        }
    }

    fn permanent(&self) -> bool {
        self.errno == 108
            || (self.status == 400
                && (self.body.contains("invalid_grant") || self.body.contains("invalid token")))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredAuth {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
    pub uid: String,
    pub email: String,
}

impl StoredAuth {
    pub fn valid(&self) -> bool {
        !self.access_token.is_empty()
            && self.expires_at > 0
            && self.expires_at - now_secs() > 60
    }
}

#[derive(Debug, Clone)]
pub struct PendingLogin {
    pub session_token: String,
    pub email: String,
    pub created_at: i64,
}

#[derive(Default)]
struct AuthState {
    stored: Option<StoredAuth>,
    pending: Option<PendingLogin>,
}

pub struct AuthManager {
    dir: PathBuf,
    http: Arc<Http>,
    config: Arc<RwLock<RemoteConfig>>,
    state: Mutex<AuthState>,
}

#[derive(Debug, Clone)]
pub struct LoginOutcome {
    pub need_confirm: bool,
    pub confirmation_kind: String,
    pub email: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginResponse {
    #[serde(default)]
    session_token: String,
    #[serde(default)]
    uid: String,
    #[serde(default)]
    verified: bool,
}

#[derive(Debug, Deserialize, Default)]
struct TokenResponse {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    expires_in: i64,
}

impl TokenResponse {
    fn expires_at(&self) -> i64 {
        now_secs()
            + if self.expires_in > 0 {
                self.expires_in
            } else {
                DEFAULT_TOKEN_TTL
            }
    }
}

impl AuthManager {
    pub fn new(dir: PathBuf, http: Arc<Http>, config: Arc<RwLock<RemoteConfig>>) -> Self {
        let mut manager = Self {
            dir,
            http,
            config,
            state: Mutex::new(AuthState::default()),
        };
        if let Ok(data) = std::fs::read(manager.path()) {
            if let Ok(stored) = serde_json::from_slice::<StoredAuth>(&data) {
                if !stored.access_token.is_empty() || !stored.refresh_token.is_empty() {
                    manager.state.get_mut().stored = Some(stored);
                }
            }
        }
        manager
    }

    fn path(&self) -> PathBuf {
        self.dir.join("auth.json")
    }

    pub async fn signed_in(&self) -> bool {
        self.state.lock().await.stored.is_some()
    }

    pub async fn email(&self) -> String {
        self.state
            .lock()
            .await
            .stored
            .as_ref()
            .map(|s| s.email.clone())
            .unwrap_or_default()
    }

    pub async fn has_pending(&self) -> bool {
        self.state.lock().await.pending.is_some()
    }

    pub async fn clear(&self) {
        let mut state = self.state.lock().await;
        state.stored = None;
        state.pending = None;
        drop(state);
        let _ = std::fs::remove_file(self.path());
    }

    pub async fn ensure_fresh(&self, force: bool) -> Result<StoredAuth, String> {
        let mut state = self.state.lock().await;
        let stored = state
            .stored
            .as_ref()
            .ok_or_else(|| "not signed in".to_string())?
            .clone();
        if !force && stored.valid() {
            return Ok(stored);
        }
        if stored.refresh_token.is_empty() {
            return Err("the stored session cannot be renewed; sign in again".into());
        }
        match self.refresh_token(&stored.refresh_token).await {
            Ok(tokens) => {
                let mut updated = stored;
                let expires_at = tokens.expires_at();
                updated.access_token = tokens.access_token;
                if !tokens.refresh_token.is_empty() {
                    updated.refresh_token = tokens.refresh_token;
                }
                updated.expires_at = expires_at;
                state.stored = Some(updated.clone());
                self.persist(&updated);
                Ok(updated)
            }
            Err(err) => {
                if err.permanent() {
                    state.stored = None;
                    state.pending = None;
                    drop(state);
                    let _ = std::fs::remove_file(self.path());
                }
                Err(err.to_string())
            }
        }
    }

    pub async fn login(&self, email: &str, password: &str) -> Result<LoginOutcome, String> {
        let email = email.trim().to_string();
        if email.is_empty() || password.is_empty() {
            return Err("email and password are required".into());
        }
        let mut kind = "email-code";
        let response = match self.login_attempt(&email, password, Some("email-2fa")).await {
            Ok(r) => r,
            Err(err) if err.errno == 107 => {
                kind = "email-link";
                self.login_attempt(&email, password, None)
                    .await
                    .map_err(|e| e.to_string())?
            }
            Err(err) => return Err(err.to_string()),
        };
        if response.session_token.is_empty() {
            return Err("Firefox Accounts did not return a session token".into());
        }
        match self.exchange_session(&response.session_token).await {
            Ok(tokens) => {
                let expires_at = tokens.expires_at();
                let stored = StoredAuth {
                    access_token: tokens.access_token,
                    refresh_token: tokens.refresh_token,
                    expires_at,
                    uid: response.uid,
                    email: email.clone(),
                };
                {
                    let mut state = self.state.lock().await;
                    state.stored = Some(stored.clone());
                    state.pending = None;
                }
                self.persist(&stored);
                let session = response.session_token.clone();
                let http = self.http.clone();
                let config = self.config.clone();
                tokio::spawn(async move {
                    destroy_session(http, config, &session).await;
                });
                return Ok(LoginOutcome {
                    need_confirm: false,
                    confirmation_kind: kind.into(),
                    email,
                });
            }
            Err(err) if is_unconfirmed(&err) => {
                let mut state = self.state.lock().await;
                state.pending = Some(PendingLogin {
                    session_token: response.session_token,
                    email: email.clone(),
                    created_at: now_secs(),
                });
            }
            Err(err) => return Err(err.to_string()),
        }
        Ok(LoginOutcome {
            need_confirm: true,
            confirmation_kind: kind.into(),
            email,
        })
    }

    pub async fn verify_pending(&self, code: &str) -> Result<(), String> {
        let pending = {
            let state = self.state.lock().await;
            state
                .pending
                .clone()
                .ok_or_else(|| "no sign-in is waiting for confirmation".to_string())?
        };
        let code = code.trim();
        if !code.is_empty() {
            self.verify_code(&pending.session_token, code).await?;
        }
        let deadline = tokio::time::Instant::now() + Duration::from_secs(150);
        loop {
            if let Ok(true) = self.session_verified(&pending.session_token).await {
                break;
            }
            if tokio::time::Instant::now() > deadline {
                if code.is_empty() {
                    return Err("the sign-in was not confirmed. Open the confirmation email and follow the link, then try again".into());
                }
                return Err("the confirmation code was not accepted in time".into());
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        let mut last_err = String::from("the sign-in was not confirmed");
        for _ in 0..10 {
            match self.exchange_session(&pending.session_token).await {
                Ok(tokens) => {
                    let expires_at = tokens.expires_at();
                    let stored = StoredAuth {
                        access_token: tokens.access_token,
                        refresh_token: tokens.refresh_token,
                        expires_at,
                        uid: String::new(),
                        email: pending.email.clone(),
                    };
                    {
                        let mut state = self.state.lock().await;
                        state.stored = Some(stored.clone());
                        state.pending = None;
                    }
                    self.persist(&stored);
                    let session = pending.session_token.clone();
                    let http = self.http.clone();
                    let config = self.config.clone();
                    tokio::spawn(async move {
                        destroy_session(http, config, &session).await;
                    });
                    return Ok(());
                }
                Err(err) if is_unconfirmed(&err) => {
                    last_err = err.to_string();
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
                Err(err) => return Err(err.to_string()),
            }
        }
        Err(last_err)
    }

    /// Finishes a browser sign-in: the embedded page captured a session token,
    /// which is confirmed and exchanged for OAuth tokens here.
    pub async fn complete_browser_login(
        &self,
        session_token: &str,
        email: &str,
        uid: &str,
    ) -> Result<String, String> {
        let token = normalize_session_token(session_token)
            .ok_or_else(|| "The sign-in page did not hand over a usable session token.".to_string())?;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(120);
        loop {
            match self.session_verified(&token).await {
                Ok(true) => break,
                Ok(false) => {
                    if tokio::time::Instant::now() >= deadline {
                        return Err("The sign-in was not confirmed in time. Please try again.".into());
                    }
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                }
                Err(err) if err.status == 401 || err.status == 403 => {
                    return Err("The browser sign-in expired. Please sign in again.".into())
                }
                Err(_) => {
                    if tokio::time::Instant::now() >= deadline {
                        return Err("The sign-in could not be confirmed. Please try again.".into());
                    }
                    tokio::time::sleep(Duration::from_millis(1500)).await;
                }
            }
        }

        let mut tokens = None;
        let mut last = String::from("the sign-in was not confirmed");
        for attempt in 0..10 {
            match self.exchange_session(&token).await {
                Ok(value) => {
                    tokens = Some(value);
                    break;
                }
                Err(err) if is_unconfirmed(&err) && attempt < 9 => {
                    last = err.to_string();
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                Err(err) => return Err(err.to_string()),
            }
        }
        let tokens = tokens.ok_or(last)?;

        let mut email = email.trim().to_string();
        let mut uid = uid.trim().to_string();
        if email.is_empty() || uid.is_empty() {
            if let Some((profile_email, profile_uid)) = self.profile(&tokens.access_token).await {
                if email.is_empty() {
                    email = profile_email;
                }
                if uid.is_empty() {
                    uid = profile_uid;
                }
            }
        }

        let expires_at = tokens.expires_at();
        let stored = StoredAuth {
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            expires_at,
            uid,
            email: email.clone(),
        };
        {
            let mut state = self.state.lock().await;
            state.stored = Some(stored.clone());
            state.pending = None;
        }
        self.persist(&stored);

        let session = token.clone();
        let http = self.http.clone();
        let config = self.config.clone();
        tokio::spawn(async move {
            destroy_session(http, config, &session).await;
        });
        Ok(email)
    }

    async fn profile(&self, access_token: &str) -> Option<(String, String)> {
        let mut headers = crate::net::json_headers(self.control_headers());
        headers.insert("Authorization".into(), format!("Bearer {access_token}"));
        let resp = self
            .http
            .get("https://profile.accounts.firefox.com/v1/profile", &headers)
            .await
            .ok()?;
        if resp.status != 200 {
            return None;
        }
        #[derive(Deserialize)]
        struct Profile {
            #[serde(default)]
            email: String,
            #[serde(default)]
            uid: String,
        }
        let profile: Profile = serde_json::from_slice(&resp.body).ok()?;
        Some((profile.email, profile.uid))
    }

    fn persist(&self, stored: &StoredAuth) {
        if let Ok(data) = serde_json::to_vec_pretty(stored) {
            let _ = crate::settings::write_atomic(&self.path(), &data);
        }
    }

    async fn login_attempt(
        &self,
        email: &str,
        password: &str,
        verification_method: Option<&str>,
    ) -> Result<LoginResponse, FxaError> {
        let auth_pw = derive_auth_pw(email, password).map_err(|e| FxaError {
            status: 0,
            errno: 0,
            message: e,
            body: String::new(),
        })?;
        let mut body = serde_json::json!({
            "email": email,
            "authPW": hex::encode(auth_pw),
        });
        if let Some(method) = verification_method {
            body["verificationMethod"] = serde_json::Value::String(method.into());
        }
        let payload = serde_json::to_vec(&body).unwrap_or_default();
        let headers = self.control_headers();
        let resp = self
            .http
            .post_json(&format!("{FXA_SERVER}/account/login"), &headers, &payload)
            .await
            .map_err(other_fxa)?;
        if resp.status != 200 {
            return Err(FxaError::from_response(resp.status, &resp.body));
        }
        serde_json::from_slice(&resp.body).map_err(|e| FxaError {
            status: resp.status,
            errno: 0,
            message: format!("could not parse the login response: {e}"),
            body: String::new(),
        })
    }

    async fn oauth_token(
        &self,
        payload: &[u8],
        session_token: Option<&str>,
    ) -> Result<TokenResponse, FxaError> {
        let (primary, fallback) = {
            let cfg = self.config.read().unwrap();
            (
                cfg.endpoints.control_plane.oauth_token.clone(),
                cfg.endpoints.control_plane.oauth_fallback.clone(),
            )
        };
        let mut urls = vec![primary.clone()];
        if !fallback.is_empty() && fallback != primary {
            urls.push(fallback);
        }
        let mut last = FxaError {
            status: 0,
            errno: 0,
            message: "could not obtain an OAuth token".into(),
            body: String::new(),
        };
        for url in urls {
            let mut headers = crate::net::json_headers(self.control_headers());
            if let Some(token) = session_token {
                match hawk_session_header("POST", &url, token, payload) {
                    Ok(value) => {
                        headers.insert("Authorization".into(), value);
                    }
                    Err(e) => {
                        return Err(FxaError {
                            status: 0,
                            errno: 0,
                            message: e,
                            body: String::new(),
                        });
                    }
                }
            }
            let resp = match self.http.post_json(&url, &headers, payload).await {
                Ok(r) => r,
                Err(e) => {
                    last = other_fxa(e);
                    continue;
                }
            };
            if resp.status != 200 {
                last = FxaError::from_response(resp.status, &resp.body);
                continue;
            }
            match serde_json::from_slice::<TokenResponse>(&resp.body) {
                Ok(tokens) if !tokens.access_token.is_empty() => return Ok(tokens),
                Ok(_) => {
                    last = FxaError {
                        status: resp.status,
                        errno: 0,
                        message: "Firefox Accounts returned no access token".into(),
                        body: String::new(),
                    }
                }
                Err(e) => {
                    last = FxaError {
                        status: resp.status,
                        errno: 0,
                        message: format!("could not parse the token response: {e}"),
                        body: String::new(),
                    }
                }
            }
        }
        Err(last)
    }

    async fn refresh_token(&self, refresh_token: &str) -> Result<TokenResponse, FxaError> {
        let payload = serde_json::to_vec(&serde_json::json!({
            "client_id": FIREFOX_CLIENT_ID,
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
            "scope": OAUTH_SCOPE,
        }))
        .unwrap_or_default();
        let mut tokens = self.oauth_token(&payload, None).await?;
        if tokens.refresh_token.is_empty() {
            tokens.refresh_token = refresh_token.to_string();
        }
        Ok(tokens)
    }

    async fn exchange_session(&self, session_token: &str) -> Result<TokenResponse, FxaError> {
        let payload = serde_json::to_vec(&serde_json::json!({
            "client_id": FIREFOX_CLIENT_ID,
            "grant_type": "fxa-credentials",
            "scope": OAUTH_SCOPE,
            "access_type": "offline",
        }))
        .unwrap_or_default();
        self.oauth_token(&payload, Some(session_token)).await
    }

    async fn verify_code(&self, session_token: &str, code: &str) -> Result<(), String> {
        let payload = serde_json::to_vec(&serde_json::json!({ "code": code })).unwrap_or_default();
        let mut headers = crate::net::json_headers(self.control_headers());
        headers.insert(
            "Authorization".into(),
            hawk_session_header("POST", &format!("{FXA_SERVER}/session/verify_code"), session_token, &payload)
                .map_err(|e| e.to_string())?,
        );
        let resp = self
            .http
            .post_json(
                &format!("{FXA_SERVER}/session/verify_code"),
                &headers,
                &payload,
            )
            .await?;
        if resp.status != 200 {
            let err = FxaError::from_response(resp.status, &resp.body);
            if resp.status == 400 || resp.status == 401 {
                return Err("the confirmation code is not valid (it may have expired)".into());
            }
            return Err(err.to_string());
        }
        Ok(())
    }

    async fn session_verified(&self, session_token: &str) -> Result<bool, FxaError> {
        let url = {
            let cfg = self.config.read().unwrap();
            cfg.endpoints.control_plane.recovery_status.clone()
        };
        let headers = self.control_headers();
        let auth = hawk_session_header("GET", &url, session_token, &[]).map_err(other_fxa)?;
        let mut headers = headers;
        headers.insert("Authorization".into(), auth);
        let resp = self.http.get(&url, &headers).await.map_err(other_fxa)?;
        if resp.status != 200 {
            return Err(FxaError::from_response(resp.status, &resp.body));
        }
        #[derive(Deserialize)]
        struct Body {
            #[serde(default)]
            verified: bool,
        }
        let body: Body = serde_json::from_slice(&resp.body).map_err(|e| FxaError {
            status: resp.status,
            errno: 0,
            message: format!("could not parse the confirmation status: {e}"),
            body: String::new(),
        })?;
        Ok(body.verified)
    }

    fn control_headers(&self) -> std::collections::HashMap<String, String> {
        self.config.read().unwrap().control_headers()
    }
}

async fn destroy_session(http: Arc<Http>, config: Arc<RwLock<RemoteConfig>>, session_token: &str) {
    let url = {
        let cfg = config.read().unwrap();
        cfg.endpoints.control_plane.session_destroy.clone()
    };
    let payload = b"{}";
    let mut headers = config.read().unwrap().control_headers();
    match hawk_session_header("POST", &url, session_token, payload) {
        Ok(auth) => {
            headers.insert("Authorization".into(), auth);
            let _ = http.post_json(&url, &headers, payload).await;
        }
        Err(_) => {}
    }
}

fn other_fxa(message: String) -> FxaError {
    FxaError {
        status: 0,
        errno: 0,
        message,
        body: String::new(),
    }
}

pub fn normalize_session_token(raw: &str) -> Option<String> {
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '"')
        .collect::<String>()
        .to_ascii_lowercase();
    if clean.len() == 64 && clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(clean)
    } else {
        None
    }
}

fn is_unconfirmed(err: &FxaError) -> bool {
    if err.errno == 104 || err.errno == 138 {
        return true;
    }
    if err.status == 400 || err.status == 401 {
        let lower = format!("{} {}", err.message, err.body).to_lowercase();
        return lower.contains("unconfirmed") || lower.contains("unverified");
    }
    false
}

pub fn derive_auth_pw(email: &str, password: &str) -> Result<[u8; 32], String> {
    let salt = format!(
        "{}quickStretch:{}",
        PROTOCOL_VERSION,
        email.trim().to_lowercase()
    );
    let mut stretched = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt.as_bytes(), PBKDF2_ROUNDS, &mut stretched);
    let hk = Hkdf::<Sha256>::new(Some(&[0u8]), &stretched);
    let mut out = [0u8; 32];
    hk.expand(format!("{}authPW", PROTOCOL_VERSION).as_bytes(), &mut out)
        .map_err(|_| "could not derive authPW".to_string())?;
    Ok(out)
}

fn derive_hawk_credentials(session_token: &str) -> Result<(String, Vec<u8>), String> {
    let cleaned = session_token
        .trim()
        .trim_matches('"')
        .to_lowercase();
    let raw = hex::decode(cleaned).map_err(|_| "invalid Firefox Accounts session token".to_string())?;
    if raw.is_empty() {
        return Err("invalid Firefox Accounts session token".into());
    }
    let hk = Hkdf::<Sha256>::new(None, &raw);
    let mut out = [0u8; 64];
    hk.expand(format!("{}sessionToken", PROTOCOL_VERSION).as_bytes(), &mut out)
        .map_err(|_| "could not derive Hawk credentials".to_string())?;
    Ok((hex::encode(&out[..32]), out[32..].to_vec()))
}

pub fn hawk_session_header(
    method: &str,
    url: &str,
    session_token: &str,
    payload: &[u8],
) -> Result<String, String> {
    let (id, key) = derive_hawk_credentials(session_token)?;
    hawk_header(method, url, &id, &key, payload)
}

pub fn hawk_header(
    method: &str,
    raw_url: &str,
    id: &str,
    key: &[u8],
    payload: &[u8],
) -> Result<String, String> {
    let parsed = url::Url::parse(raw_url).map_err(|e| format!("invalid URL: {e}"))?;
    let mut nonce_bytes = [0u8; 6];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = URL_SAFE_NO_PAD.encode(nonce_bytes);
    let ts = now_secs().to_string();
    let mut path = parsed.path().to_string();
    if path.is_empty() {
        path = "/".into();
    }
    if let Some(query) = parsed.query() {
        path.push('?');
        path.push_str(query);
    }
    let payload_hash = if payload.is_empty() {
        String::new()
    } else {
        let mut hasher = Sha256::new();
        hasher.update(b"hawk.1.payload\napplication/json\n");
        hasher.update(payload);
        hasher.update(b"\n");
        STANDARD.encode(hasher.finalize())
    };
    let host = parsed.host_str().ok_or_else(|| "URL has no host".to_string())?;
    let port = parsed
        .port_or_known_default()
        .ok_or_else(|| "URL has no port".to_string())?;
    let normalized = [
        "hawk.1.header",
        &ts,
        &nonce,
        &method.to_uppercase(),
        &path,
        host,
        &port.to_string(),
        &payload_hash,
        "",
        "",
    ]
    .join("\n");
    let mut mac = Hmac::<Sha256>::new_from_slice(key).map_err(|_| "invalid Hawk key".to_string())?;
    mac.update(normalized.as_bytes());
    let mac_b64 = STANDARD.encode(mac.finalize().into_bytes());
    let mut header = format!(r#"Hawk id="{id}", ts="{ts}", nonce="{nonce}", mac="{mac_b64}""#);
    if !payload_hash.is_empty() {
        header.push_str(&format!(r#", hash="{payload_hash}""#));
    }
    Ok(header)
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn jwt_expiry(token: &str) -> i64 {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 2 {
        return 0;
    }
    let decoded = URL_SAFE_NO_PAD
        .decode(parts[1].trim_end_matches('='))
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(parts[1]));
    let Ok(payload) = decoded else {
        return 0;
    };
    #[derive(Deserialize)]
    struct Claims {
        #[serde(default)]
        exp: i64,
        #[serde(default)]
        iat: i64,
        #[serde(default)]
        nbf: i64,
    }
    let Ok(claims) = serde_json::from_slice::<Claims>(&payload) else {
        return 0;
    };
    if claims.exp <= 0 {
        return 0;
    }
    let now = now_secs();
    let start = if claims.nbf > 0 { claims.nbf } else { claims.iat };
    if start > 0 && claims.exp > start {
        let offset = now - start;
        if !(-60..=60).contains(&offset) {
            return now + (claims.exp - start);
        }
    }
    claims.exp
}
