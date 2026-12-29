use crate::servers::Candidate;
use crate::settings::Settings;
use serde_json::{json, Map, Value};
use std::path::Path;

pub const CONTROLLER_PORT: u16 = 9090;

const TUN_ADDR_V4: &str = "172.19.0.1/30";
const TUN_DNS_V4: &str = "172.19.0.2";
const TUN_ADDR_V6: &str = "fdfe:dcba:9876::1/126";
const TUN_DNS_V6: &str = "fdfe:dcba:9876::2";

fn doh_url(provider: &str, custom: &str) -> String {
    match provider {
        "google" => "https://8.8.8.8/dns-query".into(),
        "cloudflare" => "https://1.1.1.1/dns-query".into(),
        "quad9" => "https://9.9.9.9/dns-query".into(),
        "custom" => custom.trim().to_string(),
        _ => String::new(),
    }
}

fn dns_strategy(mode: &str) -> Option<String> {
    match mode {
        "prefer_ipv4" | "prefer_ipv6" | "ipv4_only" | "ipv6_only" => Some(mode.to_string()),
        _ => None,
    }
}

fn has_letter(host: &str) -> bool {
    host.chars().any(|c| c.is_ascii_alphabetic())
}

fn is_local_proxy_loop(host: &str, port: u16, mixed_port: u16) -> bool {
    let h = host
        .trim()
        .trim_matches(|c| c == '[' || c == ']')
        .trim_end_matches('.')
        .to_lowercase();
    let loopback = h == "localhost"
        || h == "::1"
        || h == "::ffff:127.0.0.1"
        || h.starts_with("127.");
    let local = loopback || h == "0.0.0.0" || h == "::";
    local && (port == mixed_port || port == CONTROLLER_PORT)
}

fn doh_server(tag: &str, url: &str, resolver: &str) -> Option<Map<String, Value>> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.trim_matches(|c| c == '[' || c == ']').to_string();
    if host.is_empty() {
        return None;
    }
    let mut srv = Map::new();
    srv.insert("type".into(), json!("https"));
    srv.insert("tag".into(), json!(tag));
    srv.insert("server".into(), json!(host));
    if let Some(port) = parsed.port() {
        if port != 443 {
            srv.insert("server_port".into(), json!(port));
        }
    }
    let path = parsed.path();
    if !path.is_empty() && path != "/dns-query" {
        srv.insert("path".into(), json!(path));
    }
    if has_letter(&host) && !resolver.is_empty() {
        srv.insert("domain_resolver".into(), json!(resolver));
    }
    Some(srv)
}

pub fn build_sing_box_config(
    candidate: &Candidate,
    s: &Settings,
    secret: &str,
) -> Result<Vec<u8>, String> {
    if candidate.port < 1 || !crate::settings::valid_edge_host(&candidate.host) {
        return Err("invalid MASQUE server address".into());
    }
    if s.socks_port < 1 || s.socks_port == CONTROLLER_PORT {
        return Err(format!(
            "local proxy port must be valid and must not use controller port {CONTROLLER_PORT}"
        ));
    }
    if s.upstream_enabled {
        if !crate::settings::valid_hostname(&s.upstream_host) {
            return Err("set a valid upstream proxy host before connecting".into());
        }
        if s.upstream_port < 1 {
            return Err("set a valid upstream proxy port before connecting".into());
        }
        if s.upstream_type == "http" && s.http_version == 3 {
            return Err("HTTP/3 cannot be used through an upstream HTTP proxy".into());
        }
        if is_local_proxy_loop(&s.upstream_host, s.upstream_port, s.socks_port) {
            return Err("the upstream proxy must not point at this app's own listeners".into());
        }
    }
    if s.has_ipv6() && s.mtu < 1280 {
        return Err("IPv6 requires a tunnel MTU of at least 1280".into());
    }
    if secret.is_empty() {
        return Err("controller authentication is required".into());
    }

    let mut root = Map::new();
    root.insert("log".into(), json!({"level": "info", "timestamp": true}));
    root.insert("certificate".into(), json!({"store": "mozilla"}));

    let mut local_networks: Vec<String> = Vec::new();
    if s.has_ipv4() {
        local_networks.extend(
            ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16"]
                .iter()
                .map(|v| v.to_string()),
        );
    }
    if s.has_ipv6() {
        local_networks.extend(["fc00::/7", "fe80::/10"].iter().map(|v| v.to_string()));
    }

    let mut dns_servers = vec![json!({"type": "local", "tag": "local-dns"})];
    let mut active_bootstrap = "local-dns".to_string();
    if s.bootstrap_dns != "system" {
        let url = doh_url(&s.bootstrap_dns, &s.custom_bootstrap_doh);
        if let Some(mut srv) = doh_server("bootstrap-dns", &url, "local-dns") {
            srv.insert("tag".into(), json!("bootstrap-dns"));
            dns_servers.push(Value::Object(srv));
            active_bootstrap = "bootstrap-dns".into();
        }
    }

    let mut final_dns = "local-dns".to_string();
    if s.dns_provider != "system" {
        let url = doh_url(&s.dns_provider, &s.custom_doh);
        if let Some(mut srv) = doh_server("remote-dns", &url, &active_bootstrap) {
            srv.insert("detour".into(), json!("proxy-out"));
            dns_servers.push(Value::Object(srv));
            final_dns = "remote-dns".into();
        }
    }

    let mut dns = Map::new();
    dns.insert("servers".into(), Value::Array(dns_servers));
    dns.insert("final".into(), json!(final_dns));
    dns.insert("disable_cache".into(), json!(false));
    if let Some(strategy) = dns_strategy(&s.ip_mode) {
        dns.insert("strategy".into(), json!(strategy));
    }
    root.insert("dns".into(), Value::Object(dns));

    root.insert(
        "http_clients".into(),
        json!([{
            "tag": "default-http-client",
            "engine": "go",
            "version": 2,
            "tls": { "utls": { "enabled": true, "fingerprint": s.utls } }
        }]),
    );

    let mut inbounds: Vec<Value> = Vec::new();
    if !s.proxy_only {
        let mut addresses: Vec<&str> = Vec::new();
        let mut dns_addresses: Vec<&str> = Vec::new();
        if s.has_ipv4() {
            addresses.push(TUN_ADDR_V4);
            dns_addresses.push(TUN_DNS_V4);
        }
        if s.has_ipv6() {
            addresses.push(TUN_ADDR_V6);
            dns_addresses.push(TUN_DNS_V6);
        }
        let mut tun = Map::new();
        tun.insert("type".into(), json!("tun"));
        tun.insert("tag".into(), json!("tun-in"));
        tun.insert("interface_name".into(), json!("windows95vpn"));
        tun.insert("mtu".into(), json!(s.mtu));
        tun.insert("address".into(), json!(addresses));
        tun.insert("dns_address".into(), json!(dns_addresses));
        tun.insert("auto_route".into(), json!(true));
        tun.insert("strict_route".into(), json!(true));
        if s.bypass_local && !local_networks.is_empty() {
            tun.insert("route_exclude_address".into(), json!(&local_networks));
        }
        inbounds.push(Value::Object(tun));
    }
    inbounds.push(json!({
        "type": "mixed",
        "tag": "mixed-in",
        "listen": "127.0.0.1",
        "listen_port": s.socks_port,
        "reuse_addr": true
    }));
    root.insert("inbounds".into(), Value::Array(inbounds));

    let mut outbounds: Vec<Value> = vec![json!({"type": "direct", "tag": "direct-out"})];

    let server_address = if s.custom_edge.is_empty() {
        candidate.host.clone()
    } else {
        s.custom_edge.clone()
    };
    let mut node = Map::new();
    node.insert("type".into(), json!("http"));
    node.insert("tag".into(), json!("proxy-out"));
    node.insert("server".into(), json!(server_address));
    node.insert("server_port".into(), json!(candidate.port));
    node.insert("domain_resolver".into(), json!(active_bootstrap));
    node.insert("dynamic_bearer_token".into(), json!(true));
    node.insert("version".into(), json!(s.http_version));
    node.insert("disable_version_fallback".into(), json!(true));
    if s.http_version == 2 {
        node.insert("max_concurrent_streams".into(), json!(s.max_streams));
        node.insert("stream_receive_window".into(), json!("16 MB"));
        node.insert("connection_receive_window".into(), json!("32 MB"));
        node.insert("idle_timeout".into(), json!("30s"));
        node.insert("keep_alive_period".into(), json!("15s"));
    }
    let mut tls = Map::new();
    tls.insert("enabled".into(), json!(true));
    let server_name = if s.custom_sni.is_empty() {
        candidate.host.clone()
    } else {
        s.custom_sni.clone()
    };
    tls.insert("server_name".into(), json!(server_name));
    if s.http_version != 3 {
        tls.insert(
            "utls".into(),
            json!({"enabled": true, "fingerprint": s.utls}),
        );
        match s.tls_fragment.as_str() {
            "record" => {
                tls.insert("record_fragment".into(), json!(true));
            }
            "packet" => {
                tls.insert("fragment".into(), json!(true));
                tls.insert(
                    "fragment_fallback_delay".into(),
                    json!(format!("{}ms", s.fragment_delay)),
                );
            }
            "combined" => {
                tls.insert("fragment".into(), json!(true));
                tls.insert("record_fragment".into(), json!(true));
                tls.insert(
                    "fragment_fallback_delay".into(),
                    json!(format!("{}ms", s.fragment_delay)),
                );
            }
            _ => {}
        }
    }
    node.insert("tls".into(), Value::Object(tls));

    let has_upstream = s.upstream_enabled && !s.upstream_host.is_empty();
    if has_upstream {
        node.insert("detour".into(), json!("upstream-detour"));
    }
    outbounds.push(Value::Object(node));

    if has_upstream {
        let mut detour = Map::new();
        detour.insert("tag".into(), json!("upstream-detour"));
        detour.insert("server".into(), json!(s.upstream_host));
        detour.insert("server_port".into(), json!(s.upstream_port));
        detour.insert("domain_resolver".into(), json!(active_bootstrap));
        if s.upstream_type == "http" {
            detour.insert("type".into(), json!("http"));
            detour.insert("dynamic_bearer_token".into(), json!(false));
            detour.insert("version".into(), json!(1));
        } else {
            detour.insert("type".into(), json!("socks"));
            detour.insert("version".into(), json!("5"));
        }
        if !s.upstream_user.is_empty() {
            detour.insert("username".into(), json!(s.upstream_user));
            detour.insert("password".into(), json!(s.upstream_pass));
        }
        outbounds.push(Value::Object(detour));
    }
    root.insert("outbounds".into(), Value::Array(outbounds));

    let mut rules: Vec<Value> = vec![
        json!({"protocol": "dns", "action": "hijack-dns"}),
        json!({"port": 53, "action": "hijack-dns"}),
        json!({"port": 853, "action": "reject"}),
    ];
    if s.bypass_local && !local_networks.is_empty() {
        rules.push(json!({"ip_cidr": &local_networks, "outbound": "direct-out"}));
    }
    if !s.has_ipv6() {
        rules.push(json!({"ip_version": 6, "action": "reject"}));
    }
    if !s.has_ipv4() {
        rules.push(json!({"ip_version": 4, "action": "reject"}));
    }
    rules.push(json!({"outbound": "proxy-out"}));

    root.insert(
        "route".into(),
        json!({
            "rules": rules,
            "final": "proxy-out",
            "auto_detect_interface": true,
            "find_process": false,
            "default_domain_resolver": active_bootstrap,
            "default_http_client": "default-http-client"
        }),
    );
    root.insert(
        "experimental".into(),
        json!({
            "cache_file": { "enabled": false },
            "clash_api": {
                "external_controller": format!("127.0.0.1:{CONTROLLER_PORT}"),
                "secret": secret,
                "default_mode": "Rule"
            }
        }),
    );

    serde_json::to_vec_pretty(&Value::Object(root))
        .map_err(|e| format!("could not encode the tunnel config: {e}"))
}

pub fn write_sing_box_files(
    dir: &Path,
    cfg: &[u8],
    token: &str,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    let cfg_path = dir.join("singbox-config.json");
    let token_path = dir.join("bearer-token.txt");
    crate::settings::write_atomic(&cfg_path, cfg)?;
    crate::settings::write_atomic(&token_path, token.as_bytes())?;
    Ok((cfg_path, token_path))
}

pub fn write_token(dir: &Path, token: &str) -> Result<(), String> {
    crate::settings::write_atomic(&dir.join("bearer-token.txt"), token.as_bytes())
}
