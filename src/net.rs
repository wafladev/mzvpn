use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

pub const ANDROID_RELEASE: &str = "14";
pub const DEFAULT_UA: &str = "MozillaVPN/2.24.0 (sys:android 14)";
pub const BROWSER_UA: &str =
    "Mozilla/5.0 (Android 14; Mobile; rv:159.0) Gecko/159.0 Firefox/159.0";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GuardianEndpoints {
    pub token: String,
    pub status: String,
    pub activate: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlPlaneEndpoints {
    pub oauth_token: String,
    pub oauth_fallback: String,
    pub authorization: String,
    pub recovery_status: String,
    pub session_destroy: String,
    pub login: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Endpoints {
    pub guardian: GuardianEndpoints,
    pub control_plane: ControlPlaneEndpoints,
    pub server_list: String,
    pub product_details: String,
    pub exit_check: String,
    pub latency_probe: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComponentConfig {
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub settings: ComponentSettings,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ComponentSettings {
    pub protocols: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteConfig {
    pub version: u32,
    pub endpoints: Endpoints,
    pub relayer_routes: Vec<String>,
    pub relayers: HashMap<String, String>,
    pub failover_codes: Vec<u16>,
    pub control_plane: ComponentConfig,
    pub guardian: ComponentConfig,
    pub solver: ComponentConfig,
    pub browser: ComponentConfig,
}

fn headers(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

impl RemoteConfig {
    pub fn defaults() -> Self {
        let mut cfg = Self::default();
        cfg.version = 1;
        cfg.endpoints = Endpoints {
            guardian: GuardianEndpoints {
                token: "https://vpn.mozilla.org/api/v1/fpn/token".into(),
                status: "https://vpn.mozilla.org/api/v1/fpn/status".into(),
                activate: "https://vpn.mozilla.org/api/v1/fpn/activate".into(),
            },
            control_plane: ControlPlaneEndpoints {
                oauth_token: "https://oauth.accounts.firefox.com/v1/token".into(),
                oauth_fallback: "https://api.accounts.firefox.com/v1/oauth/token".into(),
                authorization: "https://api.accounts.firefox.com/v1/oauth/authorization".into(),
                recovery_status: "https://api.accounts.firefox.com/v1/recovery_email/status"
                    .into(),
                session_destroy: "https://api.accounts.firefox.com/v1/session/destroy".into(),
                login: "https://accounts.firefox.com/?context=fx_desktop_v3&service=sync&action=email"
                    .into(),
            },
            server_list:
                "https://firefox.settings.services.mozilla.com/v1/buckets/main/collections/vpn-serverlist/records"
                    .into(),
            product_details: "https://product-details.mozilla.org/1.0/firefox_versions.json".into(),
            exit_check: "https://www.cloudflare.com/cdn-cgi/trace".into(),
            latency_probe: "https://www.gstatic.com/generate_204".into(),
        };
        cfg.relayer_routes = vec![
            "guardian".into(),
            "fxa".into(),
            "config".into(),
            "server_list".into(),
        ];
        cfg.failover_codes = vec![406, 451];
        cfg.control_plane.headers = headers(&[
            ("User-Agent", DEFAULT_UA),
            ("Accept", "application/json"),
            ("Accept-Encoding", "identity"),
        ]);
        cfg.guardian.headers = headers(&[
            ("User-Agent", DEFAULT_UA),
            ("Accept", "application/json"),
            ("Accept-Encoding", "identity"),
            ("Cache-Control", "max-age=0"),
        ]);
        cfg.solver.headers = headers(&[
            ("User-Agent", DEFAULT_UA),
            ("Accept", "application/json"),
            ("Accept-Encoding", "identity"),
        ]);
        cfg.browser.headers = headers(&[("User-Agent", BROWSER_UA)]);
        cfg
    }

    pub fn normalize(&mut self) {
        let def = Self::defaults();
        if self.version == 0 {
            self.version = 1;
        }
        let g = &mut self.endpoints.guardian;
        if g.token.is_empty() {
            g.token = def.endpoints.guardian.token.clone();
        }
        if g.status.is_empty() {
            g.status = def.endpoints.guardian.status.clone();
        }
        if g.activate.is_empty() {
            g.activate = def.endpoints.guardian.activate.clone();
        }
        let c = &mut self.endpoints.control_plane;
        if c.oauth_token.is_empty() {
            c.oauth_token = def.endpoints.control_plane.oauth_token.clone();
        }
        if c.oauth_fallback.is_empty() {
            c.oauth_fallback = def.endpoints.control_plane.oauth_fallback.clone();
        }
        if c.authorization.is_empty() {
            c.authorization = def.endpoints.control_plane.authorization.clone();
        }
        if c.recovery_status.is_empty() {
            c.recovery_status = def.endpoints.control_plane.recovery_status.clone();
        }
        if c.session_destroy.is_empty() {
            c.session_destroy = def.endpoints.control_plane.session_destroy.clone();
        }
        if c.login.is_empty() {
            c.login = def.endpoints.control_plane.login.clone();
        }
        if self.endpoints.server_list.is_empty() {
            self.endpoints.server_list = def.endpoints.server_list.clone();
        }
        if self.endpoints.product_details.is_empty() {
            self.endpoints.product_details = def.endpoints.product_details.clone();
        }
        if self.endpoints.exit_check.is_empty() {
            self.endpoints.exit_check = def.endpoints.exit_check.clone();
        }
        if self.endpoints.latency_probe.is_empty() {
            self.endpoints.latency_probe = def.endpoints.latency_probe.clone();
        }
        fix_headers(&mut self.control_plane, &def.control_plane.headers);
        fix_headers(&mut self.guardian, &def.guardian.headers);
        fix_headers(&mut self.solver, &def.solver.headers);
        fix_headers(&mut self.browser, &def.browser.headers);
        if self.relayer_routes.is_empty() {
            self.relayer_routes = def.relayer_routes.clone();
        }
        if self.failover_codes.is_empty() {
            self.failover_codes = def.failover_codes.clone();
        }
    }

    pub fn control_headers(&self) -> HashMap<String, String> {
        resolved_headers(&self.control_plane.headers)
    }
    pub fn guardian_headers(&self) -> HashMap<String, String> {
        resolved_headers(&self.guardian.headers)
    }
    pub fn solver_ua(&self) -> String {
        self.solver
            .headers
            .get("User-Agent")
            .map(|v| resolve_placeholders(v))
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_UA.to_string())
    }
}

fn fix_headers(component: &mut ComponentConfig, fallback: &HashMap<String, String>) {
    if component.headers.is_empty() {
        component.headers = resolved_headers(fallback);
        return;
    }
    component.headers.retain(|_, v| !v.trim().is_empty());
    for value in component.headers.values_mut() {
        *value = resolve_placeholders(value);
    }
}

fn resolved_headers(input: &HashMap<String, String>) -> HashMap<String, String> {
    input
        .iter()
        .map(|(k, v)| (k.clone(), resolve_placeholders(v)))
        .collect()
}

pub fn resolve_placeholders(s: &str) -> String {
    s.replace("${android_version}", ANDROID_RELEASE)
        .replace("{android_version}", ANDROID_RELEASE)
        .replace("${os_version}", ANDROID_RELEASE)
        .replace("{os_version}", ANDROID_RELEASE)
        .replace("${android_sdk}", "34")
        .replace("{android_sdk}", "34")
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

pub struct Http {
    client: reqwest::Client,
}

impl Http {
    pub fn new() -> Result<Self, String> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .cookie_store(true)
            .timeout(Duration::from_secs(45))
            .connect_timeout(Duration::from_secs(20))
            .gzip(true)
            .brotli(true)
            .build()
            .map_err(|e| format!("could not create the HTTP client: {e}"))?;
        Ok(Self { client })
    }

    pub async fn request(
        &self,
        method: reqwest::Method,
        url: &str,
        headers: &HashMap<String, String>,
        body: Option<&[u8]>,
    ) -> Result<HttpResponse, String> {
        let mut last_status = 0;
        for attempt in 0..4 {
            let mut req = self.client.request(method.clone(), url);
            for (name, value) in headers {
                if let (Ok(name), Ok(value)) = (
                    HeaderName::from_bytes(name.as_bytes()),
                    HeaderValue::from_str(value),
                ) {
                    req = req.header(name, value);
                }
            }
            if let Some(data) = body {
                req = req.body(data.to_vec());
            }
            let resp = req
                .send()
                .await
                .map_err(|e| friendly_reqwest_error(url, &e))?;
            let status = resp.status().as_u16();
            if status != 406 || attempt == 3 {
                let hdrs = resp.headers().clone();
                let bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| friendly_reqwest_error(url, &e))?;
                return Ok(HttpResponse {
                    status,
                    headers: hdrs,
                    body: bytes.to_vec(),
                });
            }
            last_status = status;
            tokio::time::sleep(Duration::from_millis(700)).await;
        }
        Err(format!(
            "the server rejected the request (HTTP {last_status}); try again in a moment"
        ))
    }

    pub async fn get(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
    ) -> Result<HttpResponse, String> {
        self.request(reqwest::Method::GET, url, headers, None).await
    }

    pub async fn post_json(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        body: &[u8],
    ) -> Result<HttpResponse, String> {
        let mut h = headers.clone();
        h.insert("Content-Type".into(), "application/json".into());
        self.request(reqwest::Method::POST, url, &h, Some(body))
            .await
    }
}

fn friendly_reqwest_error(url: &str, err: &reqwest::Error) -> String {
    if err.is_timeout() {
        format!("the request to {url} timed out")
    } else if err.is_connect() {
        format!("could not connect to {url}; check your internet connection")
    } else {
        format!("network error: {err}")
    }
}

pub fn json_headers(mut headers: HashMap<String, String>) -> HashMap<String, String> {
    headers.insert("Content-Type".into(), "application/json".into());
    headers
}

pub fn proxy_client(port: u16) -> Result<reqwest::Client, String> {
    let proxy = reqwest::Proxy::http(format!("http://127.0.0.1:{port}"))
        .map_err(|e| format!("invalid local proxy: {e}"))?;
    reqwest::Client::builder()
        .no_proxy()
        .proxy(proxy)
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| format!("could not create the probe client: {e}"))
}

pub async fn fetch_remote_config(http: &Http) -> Result<RemoteConfig, String> {
    let urls = [
        "https://raw.githubusercontent.com/Vauth/FoxyConfig/main/config.json",
        "https://cdn.jsdelivr.net/gh/Vauth/FoxyConfig@main/config.json",
    ];
    let mut last = String::new();
    for url in urls {
        let headers = HashMap::from([
            ("Accept".to_string(), "application/json".to_string()),
            ("Cache-Control".to_string(), "no-cache".to_string()),
        ]);
        match http.get(url, &headers).await {
            Ok(resp) if resp.status == 200 => {
                match serde_json::from_slice::<RemoteConfig>(&resp.body) {
                    Ok(mut cfg) => {
                        cfg.normalize();
                        return Ok(cfg);
                    }
                    Err(e) => last = format!("invalid remote config: {e}"),
                }
            }
            Ok(resp) => last = format!("config fetch HTTP {}", resp.status),
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub fn load_cached_config(dir: &Path) -> Option<RemoteConfig> {
    let data = std::fs::read(dir.join("foxy_config.json")).ok()?;
    let mut cfg: RemoteConfig = serde_json::from_slice(&data).ok()?;
    cfg.normalize();
    Some(cfg)
}

pub fn save_cached_config(dir: &Path, raw: &[u8]) {
    let _ = std::fs::write(dir.join("foxy_config.json"), raw);
}
