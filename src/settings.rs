use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_VERSION: &str = "1.0.0";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub http_version: u8,
    pub dns_provider: String,
    pub custom_doh: String,
    pub bootstrap_dns: String,
    pub custom_bootstrap_doh: String,
    pub mtu: u32,
    pub socks_port: u16,
    pub proxy_only: bool,
    pub bypass_local: bool,
    pub ip_mode: String,
    pub utls: String,
    pub tls_fragment: String,
    pub fragment_delay: u32,
    pub max_streams: u32,
    pub custom_edge: String,
    pub custom_sni: String,
    pub upstream_enabled: bool,
    pub upstream_type: String,
    pub upstream_host: String,
    pub upstream_port: u16,
    pub upstream_user: String,
    pub upstream_pass: String,
    pub latency_probe: String,
    pub theme: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            http_version: 2,
            dns_provider: "google".into(),
            custom_doh: String::new(),
            bootstrap_dns: "system".into(),
            custom_bootstrap_doh: String::new(),
            mtu: 1280,
            socks_port: 1080,
            proxy_only: false,
            bypass_local: true,
            ip_mode: "dual_stack".into(),
            utls: "firefox".into(),
            tls_fragment: "off".into(),
            fragment_delay: 300,
            max_streams: 32,
            custom_edge: String::new(),
            custom_sni: String::new(),
            upstream_enabled: false,
            upstream_type: "socks5".into(),
            upstream_host: String::new(),
            upstream_port: 1080,
            upstream_user: String::new(),
            upstream_pass: String::new(),
            latency_probe: "https://www.gstatic.com/generate_204".into(),
            theme: "dark".into(),
        }
    }
}

impl Settings {
    pub fn has_ipv4(&self) -> bool {
        self.ip_mode != "ipv6_only"
    }
    pub fn has_ipv6(&self) -> bool {
        self.ip_mode != "ipv4_only"
    }

    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join("settings.json");
        match fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data)
                .map_err(|e| format!("invalid settings.json: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("could not read settings: {e}")),
        }
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let data = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        write_atomic(&dir.join("settings.json"), &data)
    }

    pub fn normalize(&mut self, controller_port: u16) -> Result<(), String> {
        if !(1..=3).contains(&self.http_version) {
            return Err("protocol must be HTTP/1.1, HTTP/2 or HTTP/3".into());
        }
        let dns = ["system", "google", "cloudflare", "quad9", "custom"];
        if !dns.contains(&self.dns_provider.as_str()) {
            return Err("invalid DNS provider".into());
        }
        if !dns.contains(&self.bootstrap_dns.as_str()) {
            return Err("invalid bootstrap DNS provider".into());
        }
        if self.dns_provider == "custom" && !valid_doh_url(&self.custom_doh) {
            return Err("custom DoH must be a valid HTTPS URL without credentials, query or fragment".into());
        }
        if self.bootstrap_dns == "custom" && !valid_doh_url(&self.custom_bootstrap_doh) {
            return Err("custom bootstrap DoH must be a valid HTTPS URL".into());
        }
        if self.socks_port == 0 || self.socks_port == controller_port {
            return Err(format!("local proxy port must be valid and must not be {controller_port}"));
        }
        if !(576..=9000).contains(&self.mtu) {
            return Err("MTU must be between 576 and 9000".into());
        }
        if self.has_ipv6() && self.mtu < 1280 {
            return Err("IPv6 requires a tunnel MTU of at least 1280".into());
        }
        let ip_modes = ["dual_stack", "prefer_ipv4", "prefer_ipv6", "ipv4_only", "ipv6_only"];
        if !ip_modes.contains(&self.ip_mode.as_str()) {
            return Err("invalid IP mode".into());
        }
        let utls = ["firefox", "chrome", "safari", "ios", "edge", "randomized"];
        if !utls.contains(&self.utls.as_str()) {
            return Err("invalid TLS fingerprint".into());
        }
        if !["off", "record", "packet", "combined"].contains(&self.tls_fragment.as_str()) {
            return Err("invalid TLS fragmentation mode".into());
        }
        if !(50..=2000).contains(&self.fragment_delay) {
            return Err("fragment delay must be between 50 and 2000 ms".into());
        }
        if !(2..=128).contains(&self.max_streams) {
            return Err("concurrent streams must be between 2 and 128".into());
        }
        self.custom_edge = self.custom_edge.trim().trim_end_matches('.').to_lowercase();
        if !self.custom_edge.is_empty() && !valid_edge_host(&self.custom_edge) {
            return Err("invalid custom edge address".into());
        }
        self.custom_sni = self.custom_sni.trim().trim_end_matches('.').to_lowercase();
        if !self.custom_sni.is_empty() && !valid_hostname(&self.custom_sni) {
            return Err("invalid custom SNI".into());
        }
        if self.upstream_enabled {
            if !valid_hostname(self.upstream_host.trim()) {
                return Err("invalid upstream proxy host".into());
            }
            if self.upstream_port == 0 {
                return Err("invalid upstream proxy port".into());
            }
            if !["socks5", "http"].contains(&self.upstream_type.as_str()) {
                return Err("invalid upstream proxy type".into());
            }
            if self.upstream_type == "http" && self.http_version == 3 {
                return Err("HTTP/3 cannot be used through an upstream HTTP proxy".into());
            }
        }
        if !valid_probe_url(&self.latency_probe) {
            return Err("latency endpoint must be HTTPS without credentials or fragment".into());
        }
        if self.theme != "dark" && self.theme != "light" {
            self.theme = "dark".into();
        }
        Ok(())
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let tmp = dir.join(format!(
        ".tmp-{}-{}",
        std::process::id(),
        rand::random::<u32>()
    ));
    fs::write(&tmp, data).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("replace {}: {e}", path.display())
    })
}

pub fn data_dir_from_args(args: &[String]) -> PathBuf {
    if let Some(pos) = args.iter().position(|a| a == "--data-dir") {
        if let Some(value) = args.get(pos + 1) {
            return PathBuf::from(value);
        }
    }
    #[cfg(windows)]
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("windows95vpn")
}

fn valid_doh_url(raw: &str) -> bool {
    match url::Url::parse(raw.trim()) {
        Ok(u) => {
            u.scheme() == "https"
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
                && u.query().is_none()
                && u.fragment().is_none()
        }
        Err(_) => false,
    }
}

fn valid_probe_url(raw: &str) -> bool {
    match url::Url::parse(raw.trim()) {
        Ok(u) => {
            u.scheme() == "https"
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
                && u.fragment().is_none()
        }
        Err(_) => false,
    }
}

pub fn valid_edge_host(host: &str) -> bool {
    let host = host.trim();
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let h = host.trim_start_matches('[').trim_end_matches(']');
    valid_hostname(h)
}

pub fn valid_hostname(host: &str) -> bool {
    let host = host.trim();
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    if host.parse::<std::net::Ipv4Addr>().is_ok() || host.parse::<std::net::Ipv6Addr>().is_ok() {
        return true;
    }
    host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}
