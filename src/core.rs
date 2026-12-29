use crate::config::{build_sing_box_config, write_sing_box_files, write_token, CONTROLLER_PORT};
use crate::fxa::AuthManager;
use crate::guardian::{Guardian, GuardianError, ProxyPass};
use crate::net::{self, Http, RemoteConfig};
use crate::servers::{Candidate, Selection, ServerDirectory, VpnCountry};
use crate::settings::{Settings, APP_VERSION};
use crate::singbox::{LogSink, SingBox, Traffic};
use rand::RngCore;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct UiState {
    pub signed_in: bool,
    pub email: String,
    pub pending: bool,
    pub pending_kind: String,
    pub browser_open: bool,
    pub busy: bool,
    pub tunnel: String,
    pub error: String,
    pub notice: String,
    pub candidate: Option<Candidate>,
    pub selection: Selection,
    pub settings: Settings,
    pub settings_error: String,
    pub countries: Vec<VpnCountry>,
    pub traffic: Traffic,
    pub quota_limited: bool,
    pub quota_max: Option<i64>,
    pub quota_remaining: Option<i64>,
    pub latency_ms: u64,
    pub exit_ip: String,
    pub exit_country: String,
    pub connected_at: Option<i64>,
    pub admin: bool,
    pub log: Vec<String>,
    pub version: String,
    pub data_dir: String,
}

impl UiState {
    pub fn connected(&self) -> bool {
        self.tunnel == "connected"
    }
    pub fn active(&self) -> bool {
        matches!(
            self.tunnel.as_str(),
            "connecting" | "connected" | "disconnecting"
        )
    }
}

struct Life {
    gen: u64,
}

pub struct AppCore {
    pub dir: PathBuf,
    pub rt: tokio::runtime::Handle,
    pub http: Arc<Http>,
    pub config: Arc<RwLock<RemoteConfig>>,
    pub auth: Arc<AuthManager>,
    pub guardian: Arc<Guardian>,
    pub servers: Arc<ServerDirectory>,
    pub singbox: Arc<SingBox>,
    browser: Mutex<Option<crate::weblogin::Handle>>,
    state: Mutex<UiState>,
    life: Mutex<Life>,
    log_file: Mutex<Option<std::fs::File>>,
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn clock() -> String {
    let secs = now_secs();
    format!(
        "{:02}:{:02}:{:02}",
        (secs / 3600) % 24,
        (secs / 60) % 60,
        secs % 60
    )
}

fn read_stored_email(dir: &std::path::Path) -> (bool, String) {
    let path = dir.join("auth.json");
    let Ok(data) = std::fs::read(path) else {
        return (false, String::new());
    };
    #[derive(serde::Deserialize, Default)]
    #[serde(rename_all = "camelCase", default)]
    struct Stored {
        email: String,
        access_token: String,
        refresh_token: String,
    }
    match serde_json::from_slice::<Stored>(&data) {
        Ok(s) if !s.access_token.is_empty() || !s.refresh_token.is_empty() => (true, s.email),
        _ => (false, String::new()),
    }
}

impl AppCore {
    pub fn new(dir: PathBuf, rt: tokio::runtime::Handle) -> Result<Arc<Self>, String> {
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        let http = Arc::new(Http::new()?);
        let config = Arc::new(RwLock::new(
            net::load_cached_config(&dir).unwrap_or_else(RemoteConfig::defaults),
        ));
        let auth = Arc::new(AuthManager::new(
            dir.clone(),
            http.clone(),
            config.clone(),
        ));
        let guardian = Arc::new(Guardian::new(http.clone(), config.clone()));
        let servers = Arc::new(ServerDirectory::new(
            dir.clone(),
            http.clone(),
            config.clone(),
        ));
        let singbox = SingBox::new(dir.clone());

        let mut settings = Settings::load(&dir).unwrap_or_default();
        let _ = settings.normalize(CONTROLLER_PORT);
        let selection = crate::servers::load_selection(&dir);
        let (signed_in, email) = read_stored_email(&dir);

        let core = Arc::new(Self {
            dir: dir.clone(),
            rt,
            http,
            config,
            auth,
            guardian,
            servers,
            singbox,
            browser: Mutex::new(None),
            state: Mutex::new(UiState {
                signed_in,
                email,
                pending: false,
                pending_kind: String::new(),
                browser_open: false,
                busy: false,
                tunnel: "disconnected".into(),
                error: String::new(),
                notice: String::new(),
                candidate: None,
                selection,
                settings,
                settings_error: String::new(),
                countries: Vec::new(),
                traffic: Traffic::default(),
                quota_limited: false,
                quota_max: None,
                quota_remaining: None,
                latency_ms: 0,
                exit_ip: String::new(),
                exit_country: String::new(),
                connected_at: None,
                admin: crate::win::is_elevated(),
                log: Vec::new(),
                version: APP_VERSION.into(),
                data_dir: dir.display().to_string(),
            }),
            life: Mutex::new(Life { gen: 0 }),
            log_file: Mutex::new(open_log_file(&dir)),
        });
        Ok(core)
    }

    pub fn snapshot(&self) -> UiState {
        self.state.lock().unwrap().clone()
    }

    pub fn set_error(&self, message: impl Into<String>) {
        self.state.lock().unwrap().error = message.into();
    }

    pub fn log(&self, message: impl AsRef<str>) {
        let message = message.as_ref();
        let entry = format!("{} {}", clock(), message);
        {
            let mut state = self.state.lock().unwrap();
            state.log.push(entry);
            if state.log.len() > 400 {
                let cut = state.log.len() - 400;
                state.log.drain(0..cut);
            }
        }
        if let Ok(mut guard) = self.log_file.lock() {
            if let Some(file) = guard.as_mut() {
                use std::io::Write;
                let _ = writeln!(file, "{}", message);
            }
        }
    }

    fn current_gen(&self, gen: u64) -> bool {
        self.life.lock().unwrap().gen == gen
    }

    fn next_gen(&self) -> u64 {
        let mut life = self.life.lock().unwrap();
        life.gen += 1;
        life.gen
    }

    fn set_tunnel(&self, tunnel: &str, error: &str) {
        let mut state = self.state.lock().unwrap();
        state.tunnel = tunnel.into();
        state.error = error.into();
        if tunnel == "disconnected" || tunnel == "error" {
            state.connected_at = None;
            state.latency_ms = 0;
            state.exit_ip.clear();
            state.exit_country.clear();
            state.candidate = None;
            state.quota_limited = false;
            state.quota_max = None;
            state.quota_remaining = None;
        }
        if tunnel == "connected" {
            state.connected_at = Some(now_secs());
        }
    }

    fn fail(&self, gen: u64, message: &str) {
        if !self.current_gen(gen) {
            return;
        }
        self.log(format!("tunnel: {message}"));
        self.set_tunnel("error", message);
    }

    pub fn start_init(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn(async move {
            me.log(format!(
                "windows 95 vpn {} starting (data directory: {})",
                APP_VERSION,
                me.dir.display()
            ));
            let cached = me.servers.load_cached();
            if !cached.is_empty() {
                me.state.lock().unwrap().countries = cached;
            }
            match net::fetch_remote_config(&me.http).await {
                Ok(cfg) => {
                    if let Ok(raw) = serde_json::to_vec(&cfg) {
                        net::save_cached_config(&me.dir, &raw);
                    }
                    *me.config.write().unwrap() = cfg;
                    me.log("config: remote configuration updated");
                }
                Err(err) => me.log(format!("config: keeping the cached configuration ({err})")),
            }
            match me.servers.countries(true).await {
                Ok(list) => {
                    let count = list.len();
                    me.state.lock().unwrap().countries = list;
                    me.log(format!("servers: {count} locations available"));
                }
                Err(err) => me.log(format!("servers: {err}")),
            }
        });
    }

    pub fn refresh_servers(self: &Arc<Self>) {
        let me = self.clone();
        self.rt.spawn(async move {
            match me.servers.countries(true).await {
                Ok(list) => {
                    let count = list.len();
                    me.state.lock().unwrap().countries = list;
                    me.log(format!("servers: refreshed ({count} locations)"));
                }
                Err(err) => {
                    me.state.lock().unwrap().error = err.clone();
                    me.log(format!("servers: {err}"));
                }
            }
        });
    }

    pub fn login(self: &Arc<Self>, email: String, password: String) {
        if email.trim().is_empty() || password.is_empty() {
            self.state.lock().unwrap().error = "Enter your email and password.".into();
            return;
        }
        {
            let mut state = self.state.lock().unwrap();
            state.busy = true;
            state.error.clear();
            state.notice.clear();
        }
        let me = self.clone();
        self.rt.spawn(async move {
            let result = me.auth.login(&email, &password).await;
            match result {
                Ok(outcome) => {
                    if outcome.need_confirm {
                        let mut state = me.state.lock().unwrap();
                        state.busy = false;
                        state.pending = true;
                        state.pending_kind = outcome.confirmation_kind.clone();
                        state.notice = if outcome.confirmation_kind == "email-code" {
                            format!("Enter the confirmation code sent to {}.", outcome.email)
                        } else {
                            format!(
                                "Open the confirmation link sent to {}, then press Continue.",
                                outcome.email
                            )
                        };
                        drop(state);
                        me.log("account: confirmation required");
                    } else {
                        let email = outcome.email.clone();
                        {
                            let mut state = me.state.lock().unwrap();
                            state.busy = false;
                            state.signed_in = true;
                            state.email = email.clone();
                            state.pending = false;
                            state.notice = format!("Signed in as {email}");
                        }
                        me.log(format!("account: signed in as {email}"));
                    }
                }
                Err(err) => {
                    me.state.lock().unwrap().busy = false;
                    me.state.lock().unwrap().error = err.clone();
                    me.log(format!("account: sign-in failed: {err}"));
                }
            }
        });
    }

    pub fn verify_code(self: &Arc<Self>, code: String) {
        {
            let mut state = self.state.lock().unwrap();
            state.busy = true;
            state.error.clear();
        }
        let me = self.clone();
        self.rt.spawn(async move {
            match me.auth.verify_pending(&code).await {
                Ok(()) => {
                    let email = me.auth.email().await;
                    {
                        let mut state = me.state.lock().unwrap();
                        state.busy = false;
                        state.signed_in = true;
                        state.email = email.clone();
                        state.pending = false;
                        state.notice = format!("Signed in as {email}");
                    }
                    me.log(format!("account: signed in as {email}"));
                }
                Err(err) => {
                    {
                        let mut state = me.state.lock().unwrap();
                        state.busy = false;
                        state.error = err.clone();
                    }
                    me.log(format!("account: confirmation failed: {err}"));
                }
            }
        });
    }

    pub fn sign_out(self: &Arc<Self>) {
        self.cancel_browser_login();
        self.disconnect();
        let me = self.clone();
        self.rt.spawn(async move {
            me.auth.clear().await;
            {
                let mut state = me.state.lock().unwrap();
                state.signed_in = false;
                state.email.clear();
                state.pending = false;
                state.notice = "Signed out.".into();
            }
            me.log("account: signed out");
        });
    }

    fn browser_login_url(&self) -> String {
        let cfg = self.config.read().unwrap();
        let url = cfg.endpoints.control_plane.login.trim().to_string();
        if url.is_empty() {
            "https://accounts.firefox.com/?context=fx_desktop_v3&service=sync&action=email".into()
        } else {
            url
        }
    }

    fn browser_user_agent(&self) -> String {
        let cfg = self.config.read().unwrap();
        cfg.browser
            .headers
            .get("User-Agent")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| {
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0"
                    .into()
            })
    }

    /// Opens the embedded Firefox Accounts sign-in window.
    pub fn start_browser_login(self: &Arc<Self>) {
        {
            let mut state = self.state.lock().unwrap();
            if state.browser_open {
                return;
            }
            state.browser_open = true;
            state.error.clear();
            state.notice.clear();
        }
        let url = self.browser_login_url();
        let user_agent = self.browser_user_agent();
        let me = self.clone();
        let on_event: Arc<dyn Fn(crate::weblogin::Event) + Send + Sync> =
            Arc::new(move |event| me.clone().browser_event(event));
        match crate::weblogin::open(url, user_agent, self.dir.clone(), on_event) {
            Ok(handle) => {
                *self.browser.lock().unwrap() = Some(handle);
                self.log("account: opening the sign-in window");
            }
            Err(err) => {
                {
                    let mut state = self.state.lock().unwrap();
                    state.browser_open = false;
                    state.error = err.clone();
                }
                self.log(format!("account: {err}"));
            }
        }
    }

    pub fn cancel_browser_login(&self) {
        let handle = self.browser.lock().unwrap().take();
        if let Some(handle) = handle {
            handle.close();
        }
        let mut state = self.state.lock().unwrap();
        if state.browser_open {
            state.browser_open = false;
            state.notice = "Sign-in cancelled.".into();
        }
    }

    fn browser_event(self: Arc<Self>, event: crate::weblogin::Event) {
        match event {
            crate::weblogin::Event::Session(session) => {
                self.browser.lock().unwrap().take();
                {
                    let mut state = self.state.lock().unwrap();
                    state.browser_open = false;
                    state.busy = true;
                    state.error.clear();
                    state.notice = "Finishing sign-in...".into();
                }
                self.log("account: the sign-in window handed over a session");
                let me = self.clone();
                self.rt.spawn(async move {
                    match me
                        .auth
                        .complete_browser_login(&session.token, &session.email, &session.uid)
                        .await
                    {
                        Ok(email) => {
                            {
                                let mut state = me.state.lock().unwrap();
                                state.busy = false;
                                state.signed_in = true;
                                state.email = email.clone();
                                state.pending = false;
                                state.notice = format!("Signed in as {email}");
                            }
                            me.log(format!("account: signed in as {email}"));
                        }
                        Err(err) => {
                            {
                                let mut state = me.state.lock().unwrap();
                                state.busy = false;
                                state.notice.clear();
                                state.error = err.clone();
                            }
                            me.log(format!("account: browser sign-in failed: {err}"));
                        }
                    }
                });
            }
            crate::weblogin::Event::Closed => {
                self.browser.lock().unwrap().take();
                let mut state = self.state.lock().unwrap();
                let was_open = state.browser_open;
                state.browser_open = false;
                if was_open && !state.busy && !state.signed_in {
                    state.notice = "Sign-in window closed.".into();
                }
            }
            crate::weblogin::Event::Failed(err) => {
                self.browser.lock().unwrap().take();
                {
                    let mut state = self.state.lock().unwrap();
                    state.browser_open = false;
                    state.notice.clear();
                    state.error = err.clone();
                }
                self.log(format!("account: {err}"));
            }
        }
    }

    pub fn set_selection(&self, country_code: String, city_code: String) {
        let mut state = self.state.lock().unwrap();
        state.selection.country_code = country_code.trim().to_uppercase();
        state.selection.city_code = city_code.trim().to_uppercase();
        state.selection.host.clear();
        state.selection.port = 0;
        let sel = state.selection.clone();
        drop(state);
        self.servers.write_selection(&sel);
    }

    pub fn connect(self: &Arc<Self>) {
        let settings = self.state.lock().unwrap().settings.clone();
        {
            let state = self.state.lock().unwrap();
            if state.active() {
                return;
            }
        }
        if !settings.proxy_only && !crate::win::is_elevated() {
            match crate::win::relaunch_elevated(&self.dir, true) {
                Ok(()) => {
                    self.log("elevation: restarting with administrator rights");
                    std::thread::spawn(|| {
                        std::thread::sleep(Duration::from_millis(1200));
                        std::process::exit(0);
                    });
                }
                Err(err) => {
                    #[cfg(windows)]
                    let message = format!("TUN mode needs administrator rights: {err}");
                    #[cfg(not(windows))]
                    let message = format!("TUN mode needs root rights: {err}");
                    self.state.lock().unwrap().error = message;
                }
            }
            return;
        }
        let gen = self.next_gen();
        self.set_tunnel("connecting", "");
        let me = self.clone();
        self.rt.spawn(async move { me.run_connect(gen).await });
    }

    async fn run_connect(self: Arc<Self>, gen: u64) {
        if !self.auth.signed_in().await {
            self.fail(gen, "Sign in to your Firefox Account first.");
            return;
        }
        let selection = self.state.lock().unwrap().selection.clone();
        let candidate = match self.servers.resolve(&selection).await {
            Ok(c) => c,
            Err(err) => {
                self.fail(gen, &err);
                return;
            }
        };
        if !self.current_gen(gen) {
            return;
        }
        {
            let mut state = self.state.lock().unwrap();
            state.candidate = Some(candidate.clone());
            state.selection.host = candidate.host.clone();
            state.selection.port = candidate.port;
            let sel = state.selection.clone();
            drop(state);
            self.servers.write_selection(&sel);
        }
        self.log(format!(
            "tunnel: selected {}:{} ({} / {})",
            candidate.host, candidate.port, candidate.country_name, candidate.city_code
        ));

        let pass = match self.mint_pass().await {
            Ok(p) => p,
            Err(err) => {
                self.fail(gen, &err);
                return;
            }
        };
        if !self.current_gen(gen) {
            return;
        }
        self.log(if pass.has_expiry {
            format!(
                "guardian: acquired proxy pass (expires in {}s)",
                (pass.expires_at - now_secs()).max(0)
            )
        } else {
            "guardian: acquired proxy pass".to_string()
        });

        let settings = self.state.lock().unwrap().settings.clone();
        let secret = random_hex(16);
        let cfg = match build_sing_box_config(&candidate, &settings, &secret) {
            Ok(c) => c,
            Err(err) => {
                self.fail(gen, &err);
                return;
            }
        };
        let (cfg_path, token_path) = match write_sing_box_files(&self.dir, &cfg, &pass.token) {
            Ok(paths) => paths,
            Err(err) => {
                self.fail(gen, &err);
                return;
            }
        };
        let sink: LogSink = {
            let me = self.clone();
            Arc::new(move |line: String| me.log(format!("core: {line}")))
        };
        if let Err(err) = self
            .singbox
            .start(&cfg_path, &token_path, &secret, sink)
            .await
        {
            self.fail(gen, &err);
            return;
        }
        if !self.current_gen(gen) {
            self.singbox.stop().await;
            return;
        }

        {
            let mut state = self.state.lock().unwrap();
            state.tunnel = "connected".into();
            state.error.clear();
            state.connected_at = Some(now_secs());
            if pass.quota_remaining.is_some() || pass.quota_max.is_some() {
                state.quota_limited = true;
                state.quota_max = pass.quota_max;
                state.quota_remaining = pass.quota_remaining;
            }
        }
        self.log(format!(
            "tunnel: connected via {}:{} ({})",
            candidate.host, candidate.port, candidate.country_name
        ));

        {
            let me = self.clone();
            self.rt.spawn(async move {
                if let Ok(auth) = me.auth.ensure_fresh(false).await {
                    let ent = me.guardian.fetch_user_info(&auth.access_token).await;
                    let mut state = me.state.lock().unwrap();
                    state.quota_limited = ent.limited_bandwidth;
                    if ent.max_bytes.is_some() {
                        state.quota_max = ent.max_bytes;
                    }
                    if ent.quota_remaining.is_some() {
                        state.quota_remaining = ent.quota_remaining;
                    }
                }
            });
        }

        self.start_renewal(gen, pass);
        self.start_health(gen, settings);
    }

    async fn mint_pass(&self) -> Result<ProxyPass, String> {
        let auth = self.auth.ensure_fresh(false).await?;
        match self.guardian.fetch_proxy_pass(&auth.access_token).await {
            Ok(pass) => Ok(pass),
            Err(GuardianError::QuotaExceeded { .. }) => Err(quota_message()),
            Err(GuardianError::InvalidToken) => {
                self.log("guardian: access token rejected, renewing it");
                let auth = match self.auth.ensure_fresh(true).await {
                    Ok(a) => a,
                    Err(err) => {
                        self.log(format!("guardian: token renewal failed: {err}"));
                        return Err(
                            "Your Firefox Account session was rejected; sign in again.".into(),
                        );
                    }
                };
                match self.guardian.fetch_proxy_pass(&auth.access_token).await {
                    Ok(pass) => Ok(pass),
                    Err(GuardianError::InvalidToken) => {
                        self.log("guardian: activating the VPN entitlement");
                        if let Err(err) = self.guardian.activate(&auth.access_token).await {
                            self.log(format!("guardian: activation failed: {err}"));
                        }
                        self.guardian
                            .fetch_proxy_pass(&auth.access_token)
                            .await
                            .map_err(|e| friendly_guardian(&e))
                    }
                    Err(err) => Err(friendly_guardian(&err)),
                }
            }
            Err(err) => Err(friendly_guardian(&err)),
        }
    }

    fn start_renewal(self: &Arc<Self>, gen: u64, mut pass: ProxyPass) {
        let me = self.clone();
        self.rt.spawn(async move {
            loop {
                if !me.current_gen(gen) {
                    return;
                }
                let deadline = if pass.has_expiry {
                    pass.expires_at - 90
                } else {
                    now_secs() + 600
                };
                let wait = (deadline - now_secs()).max(20) as u64;
                for _ in 0..wait {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if !me.current_gen(gen) {
                        return;
                    }
                }
                match me.mint_pass().await {
                    Ok(fresh) => {
                        if write_token(&me.dir, &fresh.token).is_ok() {
                            me.log("renewal: installed a fresh proxy pass");
                        } else {
                            me.log("renewal: could not update the bearer token file");
                        }
                        pass = fresh;
                    }
                    Err(err) => {
                        me.log(format!("renewal: could not renew the proxy pass: {err}"));
                        if pass.has_expiry && now_secs() > pass.expires_at {
                            me.disconnect_with_error(
                                "The VPN credentials expired and could not be renewed.",
                            );
                            return;
                        }
                        tokio::time::sleep(Duration::from_secs(15)).await;
                    }
                }
            }
        });
    }

    fn start_health(self: &Arc<Self>, gen: u64, settings: Settings) {
        let me = self.clone();
        self.rt.spawn(async move {
            let mut last_exit = Instant::now() - Duration::from_secs(120);
            loop {
                tokio::time::sleep(Duration::from_secs(3)).await;
                if !me.current_gen(gen) {
                    return;
                }
                if !me.singbox.running() {
                    let reason = me
                        .singbox
                        .take_stop_reason()
                        .unwrap_or_else(|| "The tunnel core stopped unexpectedly.".into());
                    me.log(format!("tunnel: {reason}"));
                    me.disconnect_with_error(&reason);
                    return;
                }
                me.singbox.poll_traffic().await;
                let latency = measure_latency(settings.socks_port, &settings.latency_probe).await;
                {
                    let mut state = me.state.lock().unwrap();
                    state.latency_ms = latency;
                    state.traffic = me.singbox.current_traffic();
                }
                if last_exit.elapsed() > Duration::from_secs(60) {
                    if let Some((ip, country)) =
                        check_exit(&me.http_config_exit(), settings.socks_port).await
                    {
                        last_exit = Instant::now();
                        let mut state = me.state.lock().unwrap();
                        state.exit_ip = ip;
                        state.exit_country = country;
                    }
                }
            }
        });
    }

    fn http_config_exit(&self) -> String {
        self.config
            .read()
            .unwrap()
            .endpoints
            .exit_check
            .clone()
    }

    pub fn disconnect(self: &Arc<Self>) {
        let state = self.state.lock().unwrap();
        if state.tunnel == "disconnected" {
            return;
        }
        drop(state);
        self.next_gen();
        self.set_tunnel("disconnecting", "");
        let me = self.clone();
        self.rt.spawn(async move {
            me.singbox.stop().await;
            me.set_tunnel("disconnected", "");
            me.log("tunnel: disconnected");
        });
    }

    pub fn disconnect_with_error(self: &Arc<Self>, message: &str) {
        self.next_gen();
        let message = message.to_string();
        let me = self.clone();
        self.rt.spawn(async move {
            me.singbox.stop().await;
            me.set_tunnel("error", &message);
        });
    }

    pub fn update_settings(&self, mut settings: Settings) -> Result<(), String> {
        settings.normalize(CONTROLLER_PORT)?;
        settings.save(&self.dir)?;
        {
            let mut state = self.state.lock().unwrap();
            state.settings = settings;
            state.settings_error.clear();
        }
        Ok(())
    }

    pub fn shutdown(&self) {
        self.cancel_browser_login();
        self.next_gen();
        let singbox = self.singbox.clone();
        let _ = self.rt.block_on(async move { singbox.stop().await });
    }
}

fn friendly_guardian(err: &GuardianError) -> String {
    match err {
        GuardianError::InvalidToken => {
            "Your Firefox Account session was rejected; sign in again.".into()
        }
        GuardianError::QuotaExceeded { .. } => quota_message(),
        GuardianError::Http {
            status,
            retry_after,
            message,
        } => {
            if *retry_after > 0 {
                format!("Guardian is busy; try again in {retry_after} seconds.")
            } else if *status == 429 {
                "Guardian is rate-limiting requests; try again shortly.".into()
            } else {
                message.clone()
            }
        }
        GuardianError::Other(msg) => msg.clone(),
    }
}

fn quota_message() -> String {
    "Your VPN data quota is exhausted; try again after it resets.".into()
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

async fn measure_latency(port: u16, probe: &str) -> u64 {
    if port < 1 {
        return 0;
    }
    let Ok(client) = net::proxy_client(port) else {
        return 0;
    };
    let start = Instant::now();
    match client.get(probe).send().await {
        Ok(resp) => {
            let _ = resp.bytes().await;
            start.elapsed().as_millis() as u64
        }
        Err(_) => 0,
    }
}

async fn check_exit(endpoint: &str, port: u16) -> Option<(String, String)> {
    let client = net::proxy_client(port).ok()?;
    let resp = client.get(endpoint).send().await.ok()?;
    let body = resp.text().await.ok()?;
    let mut ip = String::new();
    let mut country = String::new();
    for line in body.lines() {
        if let Some(v) = line.strip_prefix("ip=") {
            ip = v.trim().to_string();
        } else if let Some(v) = line.strip_prefix("loc=") {
            country = v.trim().to_string();
        }
    }
    if ip.is_empty() && country.is_empty() {
        None
    } else {
        Some((ip, country))
    }
}

fn open_log_file(dir: &std::path::Path) -> Option<std::fs::File> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("windows95vpn.log"))
        .ok()
}
