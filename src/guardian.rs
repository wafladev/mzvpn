use crate::net::{Http, RemoteConfig};
use reqwest::header::HeaderMap;
use serde::Deserialize;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GuardianError {
    #[error("the Firefox Account session was rejected by Guardian")]
    InvalidToken,
    #[error("the account VPN data quota is exhausted")]
    QuotaExceeded {
        max: Option<i64>,
        remaining: Option<i64>,
        reset: Option<i64>,
    },
    #[error("{message}")]
    Http {
        status: u16,
        retry_after: u64,
        message: String,
    },
    #[error("{0}")]
    Other(String),
}

impl From<String> for GuardianError {
    fn from(value: String) -> Self {
        Self::Other(value)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ProxyPass {
    pub token: String,
    pub expires_at: i64,
    pub has_expiry: bool,
    pub quota_max: Option<i64>,
    pub quota_remaining: Option<i64>,
    pub quota_reset: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct Entitlement {
    pub max_bytes: Option<i64>,
    pub limited_bandwidth: bool,
    pub quota_remaining: Option<i64>,
}

pub struct Guardian {
    http: Arc<Http>,
    config: Arc<RwLock<RemoteConfig>>,
}

impl Guardian {
    pub fn new(http: Arc<Http>, config: Arc<RwLock<RemoteConfig>>) -> Self {
        Self { http, config }
    }

    fn endpoint(&self, kind: &str) -> String {
        let cfg = self.config.read().unwrap();
        let g = &cfg.endpoints.guardian;
        match kind {
            "status" if !g.status.is_empty() => g.status.clone(),
            "activate" if !g.activate.is_empty() => g.activate.clone(),
            _ if !g.token.is_empty() => g.token.clone(),
            _ => "https://vpn.mozilla.org/api/v1/fpn/token".into(),
        }
    }

    fn headers(&self) -> std::collections::HashMap<String, String> {
        self.config.read().unwrap().guardian_headers()
    }

    async fn authorized(
        &self,
        method: reqwest::Method,
        url: &str,
        access_token: &str,
        body: Option<&[u8]>,
    ) -> Result<crate::net::HttpResponse, GuardianError> {
        let mut headers = self.headers();
        headers.insert("Authorization".into(), format!("Bearer {access_token}"));
        if method == reqwest::Method::POST {
            headers
                .entry("Content-Type".into())
                .or_insert_with(|| "application/json".into());
        }
        self.http
            .request(method, url, &headers, body)
            .await
            .map_err(GuardianError::Other)
    }

    pub async fn fetch_proxy_pass(&self, access_token: &str) -> Result<ProxyPass, GuardianError> {
        let url = self.endpoint("token");
        let resp = self
            .authorized(reqwest::Method::GET, &url, access_token, None)
            .await?;
        match resp.status {
            401 | 403 => return Err(GuardianError::InvalidToken),
            429 => {
                let remaining = header_i64(&resp.headers, &["X-Quota-Remaining", "Quota-Remaining"]);
                if remaining.is_some_and(|v| v <= 0) {
                    return Err(GuardianError::QuotaExceeded {
                        max: header_i64(&resp.headers, &["X-Quota-Limit", "Quota-Limit"]),
                        remaining,
                        reset: header_i64(&resp.headers, &["X-Quota-Reset", "Quota-Reset"]),
                    });
                }
                return Err(GuardianError::Http {
                    status: 429,
                    retry_after: parse_retry_after(
                        resp.headers
                            .get("Retry-After")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or(""),
                    ),
                    message: "Guardian rate-limited the request; try again shortly".into(),
                });
            }
            200 => {}
            status => {
                return Err(GuardianError::Http {
                    status,
                    retry_after: parse_retry_after(
                        resp.headers
                            .get("Retry-After")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or(""),
                    ),
                    message: format!("Guardian request failed (HTTP {status})"),
                });
            }
        }
        #[derive(Deserialize)]
        struct Body {
            #[serde(default)]
            token: String,
            #[serde(default)]
            expires_at: i64,
        }
        let body: Body = serde_json::from_slice(&resp.body)
            .map_err(|e| GuardianError::Other(format!("could not parse the Guardian token: {e}")))?;
        if body.token.trim().is_empty() {
            return Err(GuardianError::Other(
                "Guardian returned an empty proxy pass".into(),
            ));
        }
        let mut pass = ProxyPass {
            token: body.token.clone(),
            quota_max: header_i64(&resp.headers, &["X-Quota-Limit", "Quota-Limit"]),
            quota_remaining: header_i64(&resp.headers, &["X-Quota-Remaining", "Quota-Remaining"]),
            quota_reset: header_i64(&resp.headers, &["X-Quota-Reset", "Quota-Reset"]),
            ..Default::default()
        };
        if body.expires_at > 0 {
            pass.expires_at = body.expires_at;
            pass.has_expiry = true;
        } else {
            let exp = crate::fxa::jwt_expiry(&body.token);
            if exp > 0 {
                pass.expires_at = exp;
                pass.has_expiry = true;
            }
        }
        Ok(pass)
    }

    pub async fn activate(&self, access_token: &str) -> Result<Entitlement, GuardianError> {
        let url = self.endpoint("activate");
        let resp = self
            .authorized(reqwest::Method::POST, &url, access_token, Some(b"{}"))
            .await?;
        if resp.status != 200 {
            return Err(GuardianError::Http {
                status: resp.status,
                retry_after: parse_retry_after(
                    resp.headers
                        .get("Retry-After")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or(""),
                ),
                message: format!("Guardian activation failed (HTTP {})", resp.status),
            });
        }
        Ok(parse_entitlement(&resp.body))
    }

    pub async fn status(&self, access_token: &str) -> Result<Entitlement, GuardianError> {
        let url = self.endpoint("status");
        let resp = self
            .authorized(reqwest::Method::GET, &url, access_token, None)
            .await?;
        if resp.status != 200 {
            return Err(GuardianError::Http {
                status: resp.status,
                retry_after: 0,
                message: format!("Guardian status failed (HTTP {})", resp.status),
            });
        }
        Ok(parse_entitlement(&resp.body))
    }

    pub async fn fetch_user_info(&self, access_token: &str) -> Entitlement {
        let mut pass: Option<ProxyPass> = None;
        let mut quota: Option<(Option<i64>, Option<i64>, Option<i64>)> = None;
        let mut first_error: Option<GuardianError> = None;

        match self.fetch_proxy_pass(access_token).await {
            Ok(p) => pass = Some(p),
            Err(GuardianError::InvalidToken) => {
                if self.activate(access_token).await.is_ok() {
                    pass = self.fetch_proxy_pass(access_token).await.ok();
                }
            }
            Err(GuardianError::QuotaExceeded {
                max,
                remaining,
                reset,
            }) => quota = Some((max, remaining, reset)),
            Err(err) => first_error = Some(err),
        }

        let status = self.status(access_token).await.ok();

        let mut remaining = pass.as_ref().and_then(|p| p.quota_remaining);
        let mut max_bytes = pass.as_ref().and_then(|p| p.quota_max);
        if remaining.is_none() {
            if let Some((m, r, _)) = quota {
                remaining = r;
                if max_bytes.is_none() {
                    max_bytes = m;
                }
            }
        }
        if let Some(status) = &status {
            if remaining.is_none() {
                remaining = status.quota_remaining;
            }
            if max_bytes.is_none() {
                max_bytes = status.max_bytes;
            }
        }
        if pass.is_none()
            && quota.is_none()
            && status.as_ref().and_then(|s| s.max_bytes).is_none()
            && first_error.is_some()
        {
            return Entitlement {
                limited_bandwidth: true,
                ..Default::default()
            };
        }
        let limited = if remaining.is_none() && max_bytes.is_none() {
            status
                .as_ref()
                .map(|s| s.limited_bandwidth)
                .unwrap_or(false)
        } else {
            true
        };
        Entitlement {
            max_bytes,
            limited_bandwidth: limited,
            quota_remaining: remaining,
        }
    }
}

fn header_i64(headers: &HeaderMap, names: &[&str]) -> Option<i64> {
    for name in names {
        if let Some(value) = headers.get(*name) {
            if let Ok(text) = value.to_str() {
                if let Ok(parsed) = text.trim().parse::<i64>() {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

fn parse_entitlement(data: &[u8]) -> Entitlement {
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(data) else {
        return Entitlement::default();
    };
    let obj = value.as_object();
    let read_int = |keys: &[&str]| -> Option<i64> {
        let obj = obj?;
        for key in keys {
            if let Some(v) = obj.get(*key) {
                if let Some(n) = v.as_i64() {
                    if n >= 0 {
                        return Some(n);
                    }
                }
            }
        }
        None
    };
    let max_bytes = read_int(&["maxBytes", "max_bytes", "quota_limit"]);
    let quota_remaining = read_int(&["quota_remaining", "quotaRemaining"]);
    let mut limited = max_bytes.is_some() || quota_remaining.is_some();
    if let Some(v) = obj.and_then(|o| o.get("limited_bandwidth")).and_then(|v| v.as_bool()) {
        limited = v;
    } else if let Some(v) = obj
        .and_then(|o| o.get("limitedBandwidth"))
        .and_then(|v| v.as_bool())
    {
        limited = v;
    }
    Entitlement {
        max_bytes,
        limited_bandwidth: limited,
        quota_remaining,
    }
}

pub fn parse_retry_after(value: &str) -> u64 {
    let value = value.trim();
    if value.is_empty() {
        return 0;
    }
    if let Ok(seconds) = value.parse::<u64>() {
        return seconds;
    }
    if let Ok(date) = httpdate_parse(value) {
        let now = crate::fxa::now_secs();
        if date > now {
            return (date - now) as u64;
        }
    }
    0
}

fn httpdate_parse(_value: &str) -> Result<i64, ()> {
    // Retry-After is practically always a number for Guardian; keep this simple.
    Err(())
}

pub async fn sleep_retry(duration: Duration) {
    tokio::time::sleep(duration).await;
}
