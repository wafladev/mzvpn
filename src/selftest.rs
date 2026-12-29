use crate::config::{build_sing_box_config, write_sing_box_files};
use crate::core::AppCore;
use crate::servers::Selection;
use crate::settings::Settings;
use crate::singbox::LogSink;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub fn run(dir: PathBuf, rt: &tokio::runtime::Runtime) -> i32 {
    let handle = rt.handle().clone();
    let core = match AppCore::new(dir, handle) {
        Ok(core) => core,
        Err(err) => {
            println!("FAIL  startup: {err}");
            return 1;
        }
    };
    let mut failures = 0usize;
    let ok = |msg: String| println!("PASS  {msg}");
    let mut fail = |msg: String| {
        println!("FAIL  {msg}");
        failures += 1;
    };

    rt.block_on(async {
        match crate::net::fetch_remote_config(&core.http).await {
            Ok(cfg) => {
                let version = cfg.version;
                *core.config.write().unwrap() = cfg;
                ok(format!("remote config loaded (version {version})"));
            }
            Err(err) => fail(format!("remote config: {err}")),
        }

        match core.servers.countries(true).await {
            Ok(list) => {
                let cities: usize = list.iter().map(|c| c.cities.len()).sum();
                let servers: usize = list
                    .iter()
                    .flat_map(|c| c.cities.iter())
                    .map(|city| city.servers.len())
                    .sum();
                ok(format!(
                    "server directory: {} countries, {cities} cities, {servers} servers",
                    list.len()
                ));
            }
            Err(err) => fail(format!("server directory: {err}")),
        }

        let candidate = match core.servers.resolve(&Selection::recommended()).await {
            Ok(c) => {
                ok(format!(
                    "resolved recommended server {}:{} ({})",
                    c.host, c.port, c.country_name
                ));
                Some(c)
            }
            Err(err) => {
                fail(format!("resolve: {err}"));
                None
            }
        };

        let mut settings = Settings::default();
        settings.proxy_only = true;
        settings.socks_port = 11080;
        if let Some(candidate) = candidate.as_ref() {
            let tun_settings = Settings::default();
            match build_sing_box_config(candidate, &tun_settings, "selftest-secret") {
                Ok(cfg) => {
                    let text = String::from_utf8_lossy(&cfg);
                    if text.contains("\"dynamic_bearer_token\": true")
                        && text.contains("172.19.0.1/30")
                        && text.contains("mixed-in")
                    {
                        ok(format!("sing-box config built ({} bytes)", cfg.len()));
                    } else {
                        fail("sing-box config is missing expected keys".into());
                    }
                }
                Err(err) => fail(format!("sing-box config: {err}")),
            }
        }

        match core
            .auth
            .login("foxyvpn.selftest@example.invalid", "not-a-real-password")
            .await
        {
            Ok(_) => fail("login with a bogus account unexpectedly succeeded".into()),
            Err(err) => ok(format!("login error path: {err}")),
        }

        match core.guardian.fetch_proxy_pass("invalid-selftest-token").await {
            Err(crate::guardian::GuardianError::InvalidToken) => {
                ok("guardian rejects an invalid access token".into())
            }
            Err(err) => ok(format!("guardian invalid-token path: {err}")),
            Ok(_) => fail("guardian accepted an invalid access token".into()),
        }

        if let Some(candidate) = candidate.as_ref() {
            match build_sing_box_config(candidate, &settings, "selftest-secret") {
                Ok(cfg) => match write_sing_box_files(&core.dir, &cfg, "invalid-test-token") {
                    Ok((cfg_path, token_path)) => {
                        let sink: LogSink = Arc::new(|_line| {});
                        match core
                            .singbox
                            .start(&cfg_path, &token_path, "selftest-secret", sink)
                            .await
                        {
                            Ok(()) => {
                                ok("sing-box started and its control API answered".into());
                                tokio::time::sleep(Duration::from_millis(1500)).await;
                                core.singbox.poll_traffic().await;
                                let traffic = core.singbox.current_traffic();
                                ok(format!(
                                    "traffic probe answered ({} connections)",
                                    traffic.connections
                                ));
                                core.singbox.stop().await;
                                ok("sing-box stopped".into());
                            }
                            Err(err) => fail(format!("sing-box start: {err}")),
                        }
                    }
                    Err(err) => fail(format!("sing-box files: {err}")),
                },
                Err(err) => fail(format!("sing-box config: {err}")),
            }
        }
    });

    if failures == 0 {
        println!("ALL CHECKS PASSED");
        0
    } else {
        println!("{failures} CHECK(S) FAILED");
        1
    }
}
