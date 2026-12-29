//! Embedded Firefox Accounts sign-in window.
//!
//! The login page is loaded in an embedded web view and driven through the
//! same WebChannel protocol the Android client uses: the page asks the host
//! about the browser state, and once the user finishes signing in it hands
//! over the 64 hex character session token. A session token is then exchanged
//! for OAuth tokens through the regular (non browser) endpoints.
//!
//! Windows uses WebView2 through `wry`; Linux uses WebKitGTK through `wry`
//! inside a small GTK window running on its own thread.

use serde::Deserialize;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod unix;
#[cfg(not(windows))]
pub use unix::*;

#[derive(Debug, Clone, Default)]
pub struct LoginSession {
    pub token: String,
    pub email: String,
    pub uid: String,
}

#[derive(Debug, Clone)]
pub enum Event {
    /// The page handed over a usable session token.
    Session(LoginSession),
    /// The window went away before a token was captured.
    Closed,
    /// The sign-in window could not be shown (for example WebView2 is missing).
    Failed(String),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClientMessage {
    #[serde(default)]
    session_token: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    uid: String,
}

fn normalize_token(raw: &str) -> Option<String> {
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

fn trusted_target(raw: &str) -> bool {
    match url::Url::parse(raw) {
        Ok(parsed) => match parsed.scheme() {
            "http" | "https" => {
                let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
                host == "accounts.firefox.com"
                    || host.ends_with(".firefox.com")
                    || host == "mozilla.org"
                    || host.ends_with(".mozilla.org")
            }
            // about:blank, blob:, data: and friends belong to the page itself.
            _ => true,
        },
        Err(_) => true,
    }
}

/// Test-only helper: dispatches a synthetic WebChannel sign-in so the bridge
/// can be exercised without real credentials (enabled with
/// `FOXY_WEBLOGIN_SELFTEST=1`).
const WEBCHANNEL_SELFTEST: &str = r#"
(function () {
  if (window.__foxyTestScheduled) return;
  window.__foxyTestScheduled = true;
  setTimeout(function () {
    try {
      window.dispatchEvent(new CustomEvent('WebChannelMessageToChrome', { detail: {
        id: 'selftest',
        message: {
          messageId: '1',
          command: 'fxaccounts:login',
          data: {
            sessionToken: '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
            email: 'selftest@example.invalid',
            uid: 'selftest'
          }
        }
      }}));
    } catch (e) {}
  }, 2500);
})();
"#;

/// `WebChannelMessageToChrome` events and expects answers on
/// `WebChannelMessageToContent`. The Android client answers these through a
/// JavaScript interface; here the same answer is dispatched by the hook itself
/// and the session token is forwarded through the wry IPC channel.
/// WebChannel bridge. The Firefox Accounts page talks to the "browser" through
/// `WebChannelMessageToChrome` events and expects answers on
/// `WebChannelMessageToContent`. The Android client answers these through a
/// JavaScript interface; here the same answer is dispatched by the hook itself
/// and the session token is forwarded through the wry IPC channel.
const WEBCHANNEL_HOOK: &str = r#"
(function () {
  if (window.__foxyChannelHooked) return;
  window.__foxyChannelHooked = true;

  function originOk() {
    try {
      var host = (window.location.hostname || '').toLowerCase();
      return host === 'accounts.firefox.com' || host === 'firefox.com' || host.slice(-12) === '.firefox.com';
    } catch (e) {
      return false;
    }
  }

  function reply(envelope, command, data) {
    try {
      var id = (envelope && envelope.id) || '';
      var messageId = (envelope && envelope.message && envelope.message.messageId) || '';
      var detail = { id: id, message: { messageId: messageId, command: command, data: data } };
      window.dispatchEvent(new CustomEvent('WebChannelMessageToContent', { detail: detail }));
      document.dispatchEvent(new CustomEvent('WebChannelMessageToContent', { detail: detail }));
    } catch (e) {}
  }

  function parse(event) {
    var detail = event && event.detail;
    if (typeof detail === 'string') {
      try { detail = JSON.parse(detail); } catch (e) { return null; }
    }
    return detail || null;
  }

  function onChannel(event) {
    if (!originOk()) return;
    var envelope = parse(event);
    if (!envelope || !envelope.message) return;
    var message = envelope.message;
    var command = message.command || '';
    var data = message.data || {};

    if (command === 'fxaccounts:fxa_status') {
      reply(envelope, command, { capabilities: {}, signedInUser: null });
    } else if (command === 'fxaccounts:can_link_account') {
      reply(envelope, command, { ok: true });
    } else if (command === 'fxaccounts:login' || command === 'fxaccounts:oauth_login') {
      var token = String(data.sessionToken || data.token || '').replace(/[\s"]/g, '').toLowerCase();
      if (/^[0-9a-f]{64}$/.test(token)) {
        try {
          window.ipc.postMessage(JSON.stringify({
            sessionToken: token,
            email: data.email || '',
            uid: data.uid || '',
            href: window.location.href
          }));
        } catch (e) {}
      }
      reply(envelope, command, { ok: true });
    } else if (message.messageId) {
      reply(envelope, command, { ok: true });
    }
  }

  window.addEventListener('WebChannelMessageToChrome', onChannel);
  document.addEventListener('WebChannelMessageToChrome', onChannel);
})();
"#;
