//! Inicio de sesión en Enseñanza Virtual usando un Chromium real.
//!
//! Abrimos un navegador Chromium con un perfil dedicado y depuración remota.
//! El usuario completa el SSO y el MFA como siempre. Después leemos las cookies
//! por el protocolo CDP (DevTools) y cerramos el navegador.

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use ussync_net::{EvClient, EvUser, ProfileResult, SessionCookies};

#[derive(Debug, thiserror::Error)]
pub enum LoginError {
    #[error("no se encontró un navegador Chromium, Chrome, Edge o Brave instalado")]
    NoBrowser,
    #[error("no se pudo abrir el navegador: {0}")]
    Spawn(String),
    #[error("el navegador se cerró antes de completar el inicio de sesión")]
    BrowserClosed,
    #[error("el navegador no expuso la depuración remota a tiempo")]
    DebuggerTimeout,
    #[error("la sesión no se completó a tiempo")]
    Timeout,
    #[error("no se pudieron leer las cookies: {0}")]
    Cookies(String),
}

/// Devuelve la ruta del primer navegador compatible encontrado.
pub fn find_browser() -> Option<PathBuf> {
    let candidates = browser_candidates();
    for candidate in candidates {
        if candidate.is_absolute() {
            if candidate.is_file() {
                return Some(candidate);
            }
        } else if let Some(path) = which(&candidate) {
            return Some(path);
        }
    }
    None
}

fn browser_candidates() -> Vec<PathBuf> {
    let mut names: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "linux")]
    {
        for name in [
            "chromium",
            "chromium-browser",
            "google-chrome",
            "google-chrome-stable",
            "microsoft-edge",
            "microsoft-edge-stable",
            "brave-browser",
            "brave",
        ] {
            names.push(PathBuf::from(name));
        }
    }
    #[cfg(target_os = "macos")]
    {
        for path in [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ] {
            names.push(PathBuf::from(path));
        }
    }
    #[cfg(target_os = "windows")]
    {
        let roots = [
            std::env::var("ProgramFiles").unwrap_or_default(),
            std::env::var("ProgramFiles(x86)").unwrap_or_default(),
            std::env::var("LocalAppData").unwrap_or_default(),
        ];
        for root in roots.iter().filter(|root| !root.is_empty()) {
            for relative in [
                "Google\\Chrome\\Application\\chrome.exe",
                "Microsoft\\Edge\\Application\\msedge.exe",
                "BraveSoftware\\Brave-Browser\\Application\\brave.exe",
            ] {
                names.push(PathBuf::from(root).join(relative));
            }
        }
    }
    names
}

fn which(name: &Path) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        let candidate = directory.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Abre el navegador, espera a que el usuario inicie sesión y devuelve las
/// cookies de `ev.us.es`.
pub async fn interactive_login(
    profile_dir: &Path,
    timeout: Duration,
) -> Result<(SessionCookies, EvUser), LoginError> {
    let browser = find_browser().ok_or(LoginError::NoBrowser)?;
    let port = free_port()?;
    let _ = std::fs::create_dir_all(profile_dir);
    for lock_name in ["SingletonLock", "SingletonSocket", "SingletonCookie"] {
        let _ = std::fs::remove_file(profile_dir.join(lock_name));
    }

    let mut child = tokio::process::Command::new(&browser)
        .arg(format!("--remote-debugging-port={port}"))
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--new-window")
        .arg("https://ev.us.es/ultra")
        .spawn()
        .map_err(|error| LoginError::Spawn(error.to_string()))?;

    let result = login_loop(&mut child, port, timeout).await;
    let _ = child.kill().await;
    let _ = child.wait().await;
    result
}

fn free_port() -> Result<u16, LoginError> {
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").map_err(|error| LoginError::Spawn(error.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|error| LoginError::Spawn(error.to_string()))?
        .port();
    drop(listener);
    Ok(port)
}

async fn login_loop(
    child: &mut tokio::process::Child,
    port: u16,
    timeout: Duration,
) -> Result<(SessionCookies, EvUser), LoginError> {
    let http = reqwest::Client::new();
    let deadline = tokio::time::Instant::now() + timeout;

    let ws_url = loop {
        if tokio::time::Instant::now() >= deadline {
            return Err(LoginError::DebuggerTimeout);
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            return Err(LoginError::BrowserClosed);
        }
        if let Ok(response) = http
            .get(format!("http://127.0.0.1:{port}/json/version"))
            .send()
            .await
        {
            if let Ok(value) = response.json::<Value>().await {
                if let Some(ws) = value
                    .get("webSocketDebuggerUrl")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                {
                    break ws;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    };

    loop {
        if tokio::time::Instant::now() >= deadline {
            return Err(LoginError::Timeout);
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            return Err(LoginError::BrowserClosed);
        }
        let pairs = tokio::time::timeout(Duration::from_secs(5), collect_cookies(&ws_url))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default();
        if !pairs.is_empty() {
            let cookies = SessionCookies::new(pairs);
            if let ProfileResult::Valid(user) = EvClient::new(cookies.clone()).verify().await {
                return Ok((cookies, user));
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

async fn collect_cookies(ws_url: &str) -> Result<Vec<(String, String)>, LoginError> {
    let (mut socket, _) = tokio_tungstenite::connect_async(ws_url)
        .await
        .map_err(|error| LoginError::Cookies(error.to_string()))?;
    let request = json!({ "id": 1, "method": "Storage.getCookies", "params": {} });
    socket
        .send(Message::Text(request.to_string().into()))
        .await
        .map_err(|error| LoginError::Cookies(error.to_string()))?;

    let read = async {
        while let Some(frame) = socket.next().await {
            let frame = frame.map_err(|error| LoginError::Cookies(error.to_string()))?;
            let text = match frame {
                Message::Text(text) => text.to_string(),
                Message::Binary(bytes) => String::from_utf8_lossy(&bytes).to_string(),
                _ => continue,
            };
            let value: Value = match serde_json::from_str(&text) {
                Ok(value) => value,
                Err(_) => continue,
            };
            if value.get("id").and_then(Value::as_i64) != Some(1) {
                continue;
            }
            let cookies = value
                .get("result")
                .and_then(|result| result.get("cookies"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let pairs = cookies
                .into_iter()
                .filter(|cookie| {
                    cookie
                        .get("domain")
                        .and_then(Value::as_str)
                        .map(|domain| domain.ends_with("us.es"))
                        .unwrap_or(false)
                })
                .filter_map(|cookie| {
                    let name = cookie.get("name")?.as_str()?.to_string();
                    let value = cookie.get("value")?.as_str()?.to_string();
                    if name.is_empty() {
                        None
                    } else {
                        Some((name, value))
                    }
                })
                .collect::<Vec<_>>();
            return Ok(pairs);
        }
        Err(LoginError::Cookies(
            "la conexión de depuración se cerró".to_string(),
        ))
    };

    tokio::time::timeout(Duration::from_secs(10), read)
        .await
        .map_err(|_| LoginError::Cookies("tiempo de espera agotado".to_string()))?
}
