use crate::net::{Http, RemoteConfig};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

pub const RECOMMENDED_CODE: &str = "REC";
pub const RECOMMENDED_NAME: &str = "Recommended";
const CACHE_MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VpnProtocol {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VpnServer {
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub quarantined: bool,
    #[serde(default)]
    pub protocols: Vec<VpnProtocol>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VpnCity {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub servers: Vec<VpnServer>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VpnCountry {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub cities: Vec<VpnCity>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Selection {
    pub country_code: String,
    pub city_code: String,
    pub host: String,
    pub port: u16,
}

impl Selection {
    pub fn recommended() -> Self {
        Self {
            country_code: RECOMMENDED_CODE.into(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Candidate {
    pub host: String,
    pub port: u16,
    pub country_code: String,
    pub country_name: String,
    pub city_code: String,
}

impl Candidate {
    pub fn label(&self) -> String {
        if self.country_name.is_empty() {
            self.host.clone()
        } else {
            self.country_name.clone()
        }
    }
}

pub struct ServerDirectory {
    dir: PathBuf,
    http: Arc<Http>,
    config: Arc<RwLock<RemoteConfig>>,
}

impl ServerDirectory {
    pub fn new(dir: PathBuf, http: Arc<Http>, config: Arc<RwLock<RemoteConfig>>) -> Self {
        Self { dir, http, config }
    }

    fn cache_path(&self) -> PathBuf {
        self.dir.join("serverlist.json")
    }

    fn has_fresh_cache(&self) -> bool {
        let Ok(meta) = std::fs::metadata(self.cache_path()) else {
            return false;
        };
        let Ok(modified) = meta.modified() else {
            return false;
        };
        match SystemTime::now().duration_since(modified) {
            Ok(age) => age < CACHE_MAX_AGE,
            Err(_) => false,
        }
    }

    pub fn load_cached(&self) -> Vec<VpnCountry> {
        let Ok(data) = std::fs::read(self.cache_path()) else {
            return Vec::new();
        };
        parse_server_records(&data).unwrap_or_default()
    }

    async fn fetch(&self) -> Result<Vec<VpnCountry>, String> {
        let url = self.config.read().unwrap().endpoints.server_list.clone();
        if url.trim().is_empty() {
            return Err("the server directory endpoint is not configured".into());
        }
        let headers = self.config.read().unwrap().control_headers();
        let resp = self.http.get(&url, &headers).await?;
        if resp.status != 200 {
            return Err(format!(
                "server directory fetch failed (HTTP {})",
                resp.status
            ));
        }
        let countries = parse_server_records(&resp.body)?;
        if countries.is_empty() {
            return Err("the server directory contains no locations".into());
        }
        let _ = std::fs::write(self.cache_path(), &resp.body);
        Ok(countries)
    }

    pub async fn countries(&self, force: bool) -> Result<Vec<VpnCountry>, String> {
        if !force && self.has_fresh_cache() {
            let cached = self.load_cached();
            if !cached.is_empty() {
                return Ok(cached);
            }
        }
        match self.fetch().await {
            Ok(fresh) if !fresh.is_empty() => Ok(fresh),
            other => {
                let cached = self.load_cached();
                if !cached.is_empty() {
                    return Ok(cached);
                }
                other
            }
        }
    }

    pub async fn resolve(&self, sel: &Selection) -> Result<Candidate, String> {
        let countries = self.countries(false).await?;
        let mut code = sel.country_code.trim().to_uppercase();
        if code.is_empty() {
            code = RECOMMENDED_CODE.into();
        }
        let mut candidates = candidates_for_country(&countries, &code);
        if candidates.is_empty() && code != RECOMMENDED_CODE {
            code = RECOMMENDED_CODE.into();
            candidates = candidates_for_country(&countries, &code);
        }
        if candidates.is_empty() {
            if let Some(first) = countries.first() {
                code = first.code.clone();
                candidates = candidates_for_country(&countries, &code);
            }
        }
        if candidates.is_empty() {
            return Err("no servers are available; try refreshing the location list".into());
        }
        for c in &candidates {
            if c.host.eq_ignore_ascii_case(&sel.host) && c.port == sel.port {
                return Ok(c.clone());
            }
        }
        if !sel.city_code.is_empty() {
            let by_city: Vec<Candidate> = candidates
                .iter()
                .filter(|c| c.city_code.eq_ignore_ascii_case(&sel.city_code))
                .cloned()
                .collect();
            if !by_city.is_empty() {
                let mut rng = rand::thread_rng();
                return Ok(by_city.choose(&mut rng).cloned().unwrap_or_default());
            }
        }
        let mut rng = rand::thread_rng();
        Ok(candidates.choose(&mut rng).cloned().unwrap_or_default())
    }

    pub fn write_selection(&self, sel: &Selection) {
        if let Ok(data) = serde_json::to_vec_pretty(sel) {
            let _ = crate::settings::write_atomic(&self.dir.join("selection.json"), &data);
        }
    }

    pub fn read_selection(&self) -> Selection {
        let path = self.dir.join("selection.json");
        match std::fs::read(path) {
            Ok(data) => match serde_json::from_slice::<Selection>(&data) {
                Ok(sel) if !sel.country_code.is_empty() => sel,
                _ => Selection::recommended(),
            },
            Err(_) => Selection::recommended(),
        }
    }
}

pub fn normalize_country_name(code: &str, raw: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    if code.eq_ignore_ascii_case(RECOMMENDED_CODE)
        || lower.starts_with("recomended")
        || trimmed.eq_ignore_ascii_case(RECOMMENDED_NAME)
    {
        RECOMMENDED_NAME.into()
    } else {
        raw.to_string()
    }
}

pub fn display_name(country: &VpnCountry) -> String {
    normalize_country_name(&country.code, &country.name)
}

pub fn parse_server_records(data: &[u8]) -> Result<Vec<VpnCountry>, String> {
    #[derive(Deserialize)]
    struct Root {
        #[serde(default)]
        data: Vec<serde_json::Value>,
    }

    let root: Root =
        serde_json::from_slice(data).map_err(|e| format!("invalid server directory: {e}"))?;

    struct Acc {
        country: VpnCountry,
        cities: BTreeMap<String, VpnCity>,
        servers: BTreeMap<(String, String), VpnServer>,
    }

    let mut accs: Vec<Acc> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();

    for raw in root.data {
        let country_raw = raw.get("country").cloned().unwrap_or_else(|| raw.clone());
        let mut country: VpnCountry = match serde_json::from_value(country_raw) {
            Ok(c) => c,
            Err(_) => continue,
        };
        country.code = country.code.trim().to_uppercase();
        country.name = normalize_country_name(&country.code, &country.name);
        if country.code.is_empty()
            || country.cities.is_empty()
            || country.name.trim().eq_ignore_ascii_case("CatchAll Anycast")
        {
            continue;
        }

        let idx = match index.get(&country.code) {
            Some(&i) => i,
            None => {
                accs.push(Acc {
                    country: VpnCountry {
                        name: country.name.clone(),
                        code: country.code.clone(),
                        cities: Vec::new(),
                    },
                    cities: BTreeMap::new(),
                    servers: BTreeMap::new(),
                });
                let i = accs.len() - 1;
                index.insert(country.code.clone(), i);
                i
            }
        };

        for mut city in country.cities {
            city.code = city.code.trim().to_uppercase();
            let acc = &mut accs[idx];
            acc.cities
                .entry(city.code.clone())
                .or_insert_with(|| VpnCity {
                    name: city.name.clone(),
                    code: city.code.clone(),
                    servers: Vec::new(),
                });
            for srv in city.servers {
                let key = (
                    city.code.clone(),
                    format!(
                        "{}:{}",
                        srv.hostname.trim().to_lowercase(),
                        srv.port
                    ),
                );
                match acc.servers.get_mut(&key) {
                    Some(existing) => {
                        existing.quarantined = existing.quarantined || srv.quarantined;
                        for proto in srv.protocols {
                            let duplicate = existing.protocols.iter().any(|p| {
                                p.name == proto.name && p.host == proto.host && p.port == proto.port
                            });
                            if !duplicate {
                                existing.protocols.push(proto);
                            }
                        }
                    }
                    None => {
                        acc.servers.insert(key, srv);
                    }
                }
            }
        }
    }

    let mut out = Vec::with_capacity(accs.len());
    for acc in accs {
        let mut country = acc.country;
        for (_, city) in acc.cities {
            let mut resolved = city;
            resolved.servers = acc
                .servers
                .iter()
                .filter(|((city_code, _), _)| city_code == &resolved.code)
                .map(|(_, srv)| srv.clone())
                .collect();
            country.cities.push(resolved);
        }
        out.push(country);
    }
    Ok(out)
}

fn default_connect_target(server: &VpnServer) -> Option<(String, u16)> {
    for p in &server.protocols {
        if p.name == "connect" {
            let host = if p.host.trim().is_empty() {
                server.hostname.clone()
            } else {
                p.host.clone()
            };
            let port = if p.port == 0 { server.port } else { p.port };
            if crate::settings::valid_edge_host(&host) && port >= 1 {
                return Some((host, port));
            }
        }
    }
    if server.protocols.is_empty()
        && crate::settings::valid_edge_host(&server.hostname)
        && server.port >= 1
    {
        return Some((server.hostname.clone(), server.port));
    }
    None
}

pub fn candidates_for_country(countries: &[VpnCountry], code: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    for country in countries {
        if !country.code.eq_ignore_ascii_case(code) {
            continue;
        }
        for city in &country.cities {
            for srv in &city.servers {
                if srv.quarantined {
                    continue;
                }
                if let Some((host, port)) = default_connect_target(srv) {
                    out.push(Candidate {
                        host,
                        port,
                        country_code: country.code.clone(),
                        country_name: display_name(country),
                        city_code: city.code.clone(),
                    });
                }
            }
        }
    }
    out
}

pub fn load_selection(dir: &Path) -> Selection {
    let path = dir.join("selection.json");
    match std::fs::read(path) {
        Ok(data) => match serde_json::from_slice::<Selection>(&data) {
            Ok(sel) if !sel.country_code.is_empty() => sel,
            _ => Selection::recommended(),
        },
        Err(_) => Selection::recommended(),
    }
}
