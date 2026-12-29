use crate::config::CONTROLLER_PORT;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

#[cfg(windows)]
const SING_BOX_BIN: &str = "sing-box.exe";
#[cfg(not(windows))]
const SING_BOX_BIN: &str = "sing-box";

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Traffic {
    pub up_total: i64,
    pub down_total: i64,
    pub up_speed: i64,
    pub down_speed: i64,
    pub connections: usize,
}

pub type LogSink = Arc<dyn Fn(String) + Send + Sync>;

struct Inner {
    child: Option<Child>,
    secret: String,
    stopping: bool,
    running: bool,
    last_err: String,
    stop_reason: Option<String>,
    tail: Vec<String>,
    traffic: Traffic,
    prev_up: i64,
    prev_down: i64,
    prev_at: Option<Instant>,
}

pub struct SingBox {
    dir: PathBuf,
    inner: Mutex<Inner>,
    http: reqwest::Client,
}

impl SingBox {
    pub fn new(dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            dir,
            inner: Mutex::new(Inner {
                child: None,
                secret: String::new(),
                stopping: false,
                running: false,
                last_err: String::new(),
                stop_reason: None,
                tail: Vec::new(),
                traffic: Traffic::default(),
                prev_up: 0,
                prev_down: 0,
                prev_at: None,
            }),
            http: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(4))
                .build()
                .unwrap_or_default(),
        })
    }

    pub fn exe_path(&self) -> Result<PathBuf, String> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(v) = std::env::var("FOXY_SINGBOX") {
            if !v.trim().is_empty() {
                candidates.push(PathBuf::from(v.trim()));
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join(SING_BOX_BIN));
            }
        }
        candidates.push(self.dir.join(SING_BOX_BIN));
        candidates.push(PathBuf::from(SING_BOX_BIN));
        for c in candidates {
            if c.is_file() {
                return Ok(c);
            }
        }
        Err(format!(
            "{SING_BOX_BIN} was not found; place it next to the windows 95 vpn executable"
        ))
    }

    pub fn running(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.child.is_some() && !inner.stopping
    }

    pub fn current_traffic(&self) -> Traffic {
        self.inner.lock().unwrap().traffic.clone()
    }

    pub fn take_stop_reason(&self) -> Option<String> {
        self.inner.lock().unwrap().stop_reason.take()
    }

    pub fn last_error(&self) -> String {
        self.inner.lock().unwrap().last_err.clone()
    }

    /// Starts the tunnel core and waits until its control API answers.
    pub async fn start(
        self: &Arc<Self>,
        cfg_path: &Path,
        token_path: &Path,
        secret: &str,
        sink: LogSink,
    ) -> Result<(), String> {
        if self.running() {
            return Err("the tunnel is already running".into());
        }
        let mut last_err = String::new();
        for attempt in 0..4u8 {
            match self
                .start_once(cfg_path, token_path, secret, sink.clone())
                .await
            {
                Ok(()) => return Ok(()),
                Err(err) => {
                    last_err = err;
                    let adapter_conflict = last_err.contains("configure tun interface")
                        || last_err.contains("create adapter")
                        || last_err.contains("open existing adapter");
                    if !adapter_conflict {
                        break;
                    }
                    match attempt {
                        0 => {
                            #[cfg(windows)]
                            {
                                sink("tunnel: resetting the Wintun driver".into());
                                crate::win::reset_wintun_driver();
                            }
                        }
                        1 => {
                            let name = "windows95vpn2";
                            sink(format!("tunnel: retrying with adapter {name}"));
                            if set_interface_name(cfg_path, name).is_err() {
                                break;
                            }
                        }
                        2 => {
                            let name = "windows95vpn3";
                            if set_interface_name(cfg_path, name).is_err() {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
            }
        }
        Err(last_err)
    }

    async fn start_once(
        self: &Arc<Self>,
        cfg_path: &Path,
        token_path: &Path,
        secret: &str,
        sink: LogSink,
    ) -> Result<(), String> {
        let exe = self.exe_path()?;
        let mut cmd = Command::new(&exe);
        cmd.arg("run")
            .arg("-c")
            .arg(cfg_path)
            .arg("--bearer-token-file")
            .arg(token_path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        if let Some(parent) = exe.parent() {
            cmd.current_dir(parent);
        }
        #[cfg(windows)]
        {
            // A shared hidden console lets us shut the core down with Ctrl+Break
            // so it can remove its TUN adapter cleanly.
            if crate::win::ensure_hidden_console() {
                cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
            } else {
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("could not start sing-box: {e}"))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        {
            let mut inner = self.inner.lock().unwrap();
            inner.child = Some(child);
            inner.secret = secret.to_string();
            inner.stopping = false;
            inner.running = false;
            inner.last_err.clear();
            inner.stop_reason = None;
            inner.tail.clear();
            inner.traffic = Traffic::default();
            inner.prev_up = 0;
            inner.prev_down = 0;
            inner.prev_at = None;
        }

        if let Some(out) = stdout {
            self.pump(out, sink.clone());
        }
        if let Some(err) = stderr {
            self.pump(err, sink.clone());
        }
        self.watch();

        let deadline = Instant::now() + Duration::from_secs(25);
        loop {
            if !self.running() {
                let reason = {
                    let inner = self.inner.lock().unwrap();
                    if inner.last_err.trim().is_empty() {
                        "sing-box exited during startup".to_string()
                    } else {
                        inner.last_err.clone()
                    }
                };
                return Err(reason);
            }
            if self.clash_ok().await {
                {
                    let mut inner = self.inner.lock().unwrap();
                    inner.running = true;
                }
                sink(format!("tunnel core ready on 127.0.0.1:{CONTROLLER_PORT}"));
                return Ok(());
            }
            if Instant::now() > deadline {
                self.stop().await;
                return Err("the tunnel core did not become ready in time".into());
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }

    fn pump<R>(self: &Arc<Self>, reader: R, sink: LogSink)
    where
        R: tokio::io::AsyncRead + Unpin + Send + 'static,
    {
        let me = self.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                sink(line.clone());
                let mut inner = me.inner.lock().unwrap();
                inner.tail.push(line.clone());
                if inner.tail.len() > 40 {
                    let cut = inner.tail.len() - 40;
                    inner.tail.drain(0..cut);
                }
                let lower = line.to_lowercase();
                if lower.contains("fatal") || lower.contains("error") {
                    inner.last_err = line;
                }
            }
        });
    }

    fn watch(self: &Arc<Self>) {
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(600)).await;
                let mut inner = me.inner.lock().unwrap();
                if inner.child.is_none() {
                    return;
                }
                let exited = match inner.child.as_mut() {
                    Some(child) => match child.try_wait() {
                        Ok(Some(status)) => Some(status.to_string()),
                        Ok(None) => None,
                        Err(_) => None,
                    },
                    None => return,
                };
                if let Some(status) = exited {
                    inner.child = None;
                    inner.running = false;
                    if !inner.stopping {
                        let reason = if inner.last_err.trim().is_empty() {
                            format!("the tunnel core stopped unexpectedly ({status})")
                        } else {
                            inner.last_err.trim().to_string()
                        };
                        inner.stop_reason = Some(reason);
                    }
                    return;
                }
            }
        });
    }

    pub async fn stop(&self) {
        let (child, pid) = {
            let mut inner = self.inner.lock().unwrap();
            inner.stopping = true;
            let child = inner.child.take();
            let pid = child.as_ref().and_then(|c| c.id());
            (child, pid)
        };
        if let Some(mut child) = child {
            let mut graceful = false;
            // Windows stops the child with Ctrl+Break (shared hidden console);
            // Linux sends SIGTERM. Both let the tunnel remove its adapter.
            if let Some(pid) = pid {
                graceful = crate::win::send_ctrl_break(pid);
            }
            let mut exited = false;
            if graceful {
                exited = tokio::time::timeout(Duration::from_secs(6), child.wait())
                    .await
                    .is_ok();
            }
            if !exited {
                #[cfg(windows)]
                if let Some(pid) = pid {
                    let mut cmd = Command::new("taskkill");
                    cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null());
                    cmd.creation_flags(CREATE_NO_WINDOW);
                    let _ = cmd.status().await;
                }
                let _ = tokio::time::timeout(Duration::from_secs(4), child.wait()).await;
                let _ = child.start_kill();
            }
        }
        let mut inner = self.inner.lock().unwrap();
        inner.running = false;
        inner.stopping = false;
        inner.traffic = Traffic::default();
        inner.prev_up = 0;
        inner.prev_down = 0;
        inner.prev_at = None;
        inner.stop_reason = None;
    }

    async fn clash_request(&self, method: reqwest::Method, path: &str) -> Result<Vec<u8>, String> {
        let secret = self.inner.lock().unwrap().secret.clone();
        let url = format!("http://127.0.0.1:{CONTROLLER_PORT}{path}");
        let mut req = self.http.request(method, &url);
        if !secret.is_empty() {
            req = req.header("Authorization", format!("Bearer {secret}"));
        }
        let resp = req.send().await.map_err(|e| format!("clash API: {e}"))?;
        if resp.status().as_u16() != 200 {
            return Err(format!("clash API HTTP {}", resp.status().as_u16()));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("clash API: {e}"))?;
        Ok(bytes.to_vec())
    }

    async fn clash_ok(&self) -> bool {
        self.clash_request(reqwest::Method::GET, "/version")
            .await
            .is_ok()
    }

    pub async fn poll_traffic(&self) {
        if !self.running() {
            return;
        }
        let Ok(data) = self.clash_request(reqwest::Method::GET, "/connections").await else {
            return;
        };
        #[derive(serde::Deserialize)]
        struct Body {
            #[serde(default, rename = "downloadTotal")]
            download_total: i64,
            #[serde(default, rename = "uploadTotal")]
            upload_total: i64,
            #[serde(default)]
            connections: Vec<serde_json::Value>,
        }
        let Ok(body) = serde_json::from_slice::<Body>(&data) else {
            return;
        };
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap();
        let Some(prev_at) = inner.prev_at else {
            inner.prev_at = Some(now);
            inner.prev_up = body.upload_total;
            inner.prev_down = body.download_total;
            inner.traffic = Traffic {
                up_total: body.upload_total,
                down_total: body.download_total,
                connections: body.connections.len(),
                ..Default::default()
            };
            return;
        };
        let secs = now.duration_since(prev_at).as_secs_f64();
        if secs <= 0.2 {
            return;
        }
        let up_speed = ((body.upload_total - inner.prev_up) as f64 / secs).max(0.0) as i64;
        let down_speed = ((body.download_total - inner.prev_down) as f64 / secs).max(0.0) as i64;
        inner.prev_up = body.upload_total;
        inner.prev_down = body.download_total;
        inner.prev_at = Some(now);
        inner.traffic = Traffic {
            up_total: body.upload_total,
            down_total: body.download_total,
            up_speed,
            down_speed,
            connections: body.connections.len(),
        };
    }
}

/// Rewrites the TUN adapter name in an existing config file. Used when a hard
/// kill left the previous adapter name owned by the Wintun driver.
fn set_interface_name(cfg_path: &Path, name: &str) -> Result<(), String> {
    let raw = std::fs::read(cfg_path)
        .map_err(|e| format!("could not read the tunnel config: {e}"))?;
    let mut value: serde_json::Value = serde_json::from_slice(&raw)
        .map_err(|e| format!("could not parse the tunnel config: {e}"))?;
    let mut changed = false;
    if let Some(inbounds) = value.get_mut("inbounds").and_then(|v| v.as_array_mut()) {
        for inbound in inbounds {
            if inbound.get("type").and_then(|v| v.as_str()) == Some("tun") {
                inbound["interface_name"] = serde_json::Value::String(name.to_string());
                changed = true;
            }
        }
    }
    if !changed {
        return Err("the tunnel config has no TUN inbound".into());
    }
    let data = serde_json::to_vec_pretty(&value)
        .map_err(|e| format!("could not encode the tunnel config: {e}"))?;
    crate::settings::write_atomic(cfg_path, &data)
}
