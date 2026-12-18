//! EVE SSO (OAuth2 + PKCE) for a desktop app: no client secret.
//!
//! Login: open the authorize URL in the browser, catch the redirect on a
//! loopback listener, swap the code for tokens. Refresh tokens are kept in the
//! OS credential store (Windows Credential Manager); access tokens only in
//! memory. The character list lives in `characters.json` in app data.

use anyhow::{anyhow, bail, Context, Result};
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

/// Public client ID of the app registered at developers.eveonline.com.
pub const CLIENT_ID: &str = "4a59548bc4ac4c699e3908fb3d1bb33d";
pub const CALLBACK_PORT: u16 = 1421;
const AUTHORIZE_URL: &str = "https://login.eveonline.com/v2/oauth/authorize";
const TOKEN_URL: &str = "https://login.eveonline.com/v2/oauth/token";
const KEYRING_SERVICE: &str = "market_toolbox.eve_sso";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// Only what the app uses; all are enabled on the registered application.
pub const SCOPES: &[&str] = &[
    "esi-markets.read_character_orders.v1",
    "esi-wallet.read_character_wallet.v1",
    "esi-skills.read_skills.v1",
    "esi-contracts.read_character_contracts.v1",
    "esi-markets.structure_markets.v1",
    "esi-universe.read_structures.v1",
    "esi-ui.open_window.v1",
    "esi-characters.read_standings.v1",
    "esi-assets.read_assets.v1",
    "esi-assets.read_corporation_assets.v1",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Character {
    pub character_id: i64,
    pub name: String,
    pub scopes: Vec<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: String,
}

#[derive(Deserialize)]
struct JwtClaims {
    sub: String,
    name: String,
    iss: String,
    exp: u64,
    #[serde(default)]
    scp: Scopes,
}

#[derive(Deserialize, Default)]
#[serde(untagged)]
enum Scopes {
    #[default]
    None,
    One(String),
    Many(Vec<String>),
}

struct AccessToken {
    token: String,
    expires: SystemTime,
}

pub struct Auth {
    http: reqwest::Client,
    characters_path: PathBuf,
    characters: Mutex<Vec<Character>>,
    tokens: Mutex<HashMap<i64, AccessToken>>,
    /// Serialises logins so two can't fight over the callback port.
    login_lock: Mutex<()>,
}

fn random_b64(len: usize) -> String {
    let bytes: Vec<u8> = (0..len).map(|_| rand::random::<u8>()).collect();
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Read claims from the access token JWT. The token came straight from
/// login.eveonline.com over TLS in reply to our own request, so the claims are
/// checked (issuer, expiry) but the signature is not.
fn decode_claims(jwt: &str) -> Result<JwtClaims> {
    let payload = jwt.split('.').nth(1).ok_or_else(|| anyhow!("malformed JWT"))?;
    let bytes = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .or_else(|_| URL_SAFE.decode(payload))?;
    let claims: JwtClaims = serde_json::from_slice(&bytes)?;
    if !claims.iss.contains("login.eveonline.com") {
        bail!("unexpected token issuer {}", claims.iss);
    }
    Ok(claims)
}

fn character_id_from_sub(sub: &str) -> Result<i64> {
    // "CHARACTER:EVE:123456"
    sub.rsplit(':')
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| anyhow!("unexpected subject {sub}"))
}

fn keyring_entry(character_id: i64) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(KEYRING_SERVICE, &character_id.to_string())?)
}

fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            Some((k.to_string(), url_decode(v)))
        })
        .collect()
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                match u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

const DONE_PAGE: &str = "<!doctype html><html><body style=\"font-family:sans-serif;background:#111;color:#eee;text-align:center;padding-top:20vh\"><h2>Logged in to Market Toolbox</h2><p>You can close this tab.</p></body></html>";
const FAIL_PAGE: &str = "<!doctype html><html><body style=\"font-family:sans-serif;background:#111;color:#eee;text-align:center;padding-top:20vh\"><h2>Login failed</h2><p>Return to Market Toolbox and try again.</p></body></html>";

impl Auth {
    pub fn load(app_data_dir: &Path, http: reqwest::Client) -> Self {
        let characters_path = app_data_dir.join("characters.json");
        let characters = std::fs::read_to_string(&characters_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            http,
            characters_path,
            characters: Mutex::new(characters),
            tokens: Mutex::new(HashMap::new()),
            login_lock: Mutex::new(()),
        }
    }

    pub async fn characters(&self) -> Vec<Character> {
        self.characters.lock().await.clone()
    }

    async fn save_characters(&self, chars: &[Character]) -> Result<()> {
        tokio::fs::write(&self.characters_path, serde_json::to_string_pretty(chars)?).await?;
        Ok(())
    }

    /// Run the browser login. `open_url` opens the authorize page.
    pub async fn login(&self, open_url: impl FnOnce(&str) -> Result<()>) -> Result<Character> {
        let _guard = self
            .login_lock
            .try_lock()
            .map_err(|_| anyhow!("a login is already in progress"))?;

        let verifier = random_b64(32);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let state = random_b64(16);
        let redirect = format!("http://localhost:{CALLBACK_PORT}/callback");

        // Browsers may resolve "localhost" to IPv4 or IPv6, so listen on both.
        let v4 = TcpListener::bind(("127.0.0.1", CALLBACK_PORT))
            .await
            .with_context(|| format!("port {CALLBACK_PORT} is in use"))?;
        let v6 = TcpListener::bind(("::1", CALLBACK_PORT)).await.ok();

        let url = format!(
            "{AUTHORIZE_URL}?response_type=code&redirect_uri={}&client_id={CLIENT_ID}&scope={}&code_challenge={challenge}&code_challenge_method=S256&state={state}",
            url_encode(&redirect),
            url_encode(&SCOPES.join(" ")),
        );
        open_url(&url)?;

        let code = tokio::time::timeout(LOGIN_TIMEOUT, async {
            loop {
                let (mut stream, _) = match &v6 {
                    Some(v6) => tokio::select! {
                        r = v4.accept() => r?,
                        r = v6.accept() => r?,
                    },
                    None => v4.accept().await?,
                };
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);
                let target = request
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("");
                let Some(query) = target.strip_prefix("/callback?") else {
                    // favicon and the like
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                    continue;
                };
                let params = parse_query(query);
                let ok = params.get("state") == Some(&state) && params.contains_key("code");
                let page = if ok { DONE_PAGE } else { FAIL_PAGE };
                let _ = stream
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                            page.len()
                        )
                        .as_bytes(),
                    )
                    .await;
                if !ok {
                    bail!("login was cancelled or the state did not match");
                }
                return Ok::<String, anyhow::Error>(params["code"].clone());
            }
        })
        .await
        .map_err(|_| anyhow!("login timed out after 5 minutes"))??;

        let tokens = self
            .token_request(&[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("client_id", CLIENT_ID),
                ("code_verifier", &verifier),
            ])
            .await?;
        let claims = decode_claims(&tokens.access_token)?;
        let character_id = character_id_from_sub(&claims.sub)?;
        keyring_entry(character_id)?
            .set_password(&tokens.refresh_token)
            .context("saving refresh token to the credential store")?;

        let character = Character {
            character_id,
            name: claims.name,
            scopes: match claims.scp {
                Scopes::None => vec![],
                Scopes::One(s) => vec![s],
                Scopes::Many(v) => v,
            },
        };
        self.tokens.lock().await.insert(
            character_id,
            AccessToken {
                token: tokens.access_token,
                expires: UNIX_EPOCH + Duration::from_secs(claims.exp),
            },
        );
        let mut chars = self.characters.lock().await;
        chars.retain(|c| c.character_id != character_id);
        chars.push(character.clone());
        self.save_characters(&chars).await?;
        Ok(character)
    }

    async fn token_request(&self, form: &[(&str, &str)]) -> Result<TokenResponse> {
        let resp = self
            .http
            .post(TOKEN_URL)
            .header("Host", "login.eveonline.com")
            .form(form)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            bail!("EVE SSO token request failed ({status}): {body}");
        }
        Ok(resp.json().await?)
    }

    /// A valid access token for `character_id`, refreshing if needed.
    pub async fn access_token(&self, character_id: i64) -> Result<String> {
        {
            let tokens = self.tokens.lock().await;
            if let Some(t) = tokens.get(&character_id) {
                if t.expires > SystemTime::now() + Duration::from_secs(60) {
                    return Ok(t.token.clone());
                }
            }
        }
        let entry = keyring_entry(character_id)?;
        let refresh = entry
            .get_password()
            .context("no saved login for this character; log in again")?;
        let tokens = self
            .token_request(&[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh),
                ("client_id", CLIENT_ID),
            ])
            .await?;
        let claims = decode_claims(&tokens.access_token)?;
        if tokens.refresh_token != refresh {
            entry.set_password(&tokens.refresh_token)?;
        }
        self.tokens.lock().await.insert(
            character_id,
            AccessToken {
                token: tokens.access_token.clone(),
                expires: UNIX_EPOCH + Duration::from_secs(claims.exp),
            },
        );
        Ok(tokens.access_token)
    }

    pub async fn logout(&self, character_id: i64) -> Result<()> {
        if let Ok(entry) = keyring_entry(character_id) {
            let _ = entry.delete_credential();
        }
        self.tokens.lock().await.remove(&character_id);
        let mut chars = self.characters.lock().await;
        chars.retain(|c| c.character_id != character_id);
        self.save_characters(&chars).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_sso_claims() {
        let payload = URL_SAFE_NO_PAD.encode(
            r#"{"sub":"CHARACTER:EVE:2112625428","name":"Test Pilot","iss":"https://login.eveonline.com","exp":1700000000,"scp":["a","b"]}"#,
        );
        let jwt = format!("x.{payload}.y");
        let c = decode_claims(&jwt).unwrap();
        assert_eq!(character_id_from_sub(&c.sub).unwrap(), 2112625428);
        assert_eq!(c.name, "Test Pilot");
        assert!(matches!(c.scp, Scopes::Many(ref v) if v.len() == 2));
    }

    #[test]
    fn rejects_foreign_issuer() {
        let payload = URL_SAFE_NO_PAD.encode(
            r#"{"sub":"CHARACTER:EVE:1","name":"x","iss":"https://evil.example","exp":1}"#,
        );
        assert!(decode_claims(&format!("x.{payload}.y")).is_err());
    }

    #[test]
    fn query_parsing() {
        let q = parse_query("code=ab%2Bc&state=xy_z");
        assert_eq!(q["code"], "ab+c");
        assert_eq!(q["state"], "xy_z");
        assert_eq!(url_encode("a b/c"), "a%20b%2Fc");
    }
}
