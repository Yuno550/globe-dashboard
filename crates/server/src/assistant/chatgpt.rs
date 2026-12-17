//! "Continue with ChatGPT": lets someone use their own ChatGPT plan for the
//! assistant, through OpenAI's Sign in with ChatGPT for open-source and
//! locally hosted apps (developers.openai.com/siwc/token-sharing-open-source).
//!
//! The flow is OpenAI's own: the browser signs in on auth.openai.com, which
//! sends a one-time code back to this program on 127.0.0.1; the program swaps
//! it (with a PKCE verifier) for tokens. The refresh token goes into the
//! computer's key store; the hour-long access token stays in memory. Nothing
//! here sees the user's password or their ChatGPT conversations.

use super::keys::SecretStore;
use ring::rand::SecureRandom;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::Mutex;

pub const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
pub const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
pub const DISCOVERY: &str = "https://auth.openai.com/.well-known/openid-configuration";
pub const ISSUER: &str = "https://auth.openai.com";
pub const RESOURCE: &str = "https://api.openai.com/v1";
pub const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
pub const FIRST_CLIENT: &str = "dynamic_agent_client";
pub const APP_NAME: &str = "Northern Lights";
/// The key-store entry with the refresh token and the client id it belongs to.
pub const STORE_NAME: &str = "chatgpt-plan";
const PENDING_MS: f64 = 10.0 * 60_000.0;

// ------------------------------------------------------------------ base64url

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn b64url(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        let chars = [n >> 18, n >> 12, n >> 6, n].map(|x| B64[(x & 63) as usize] as char);
        out.extend(&chars[..c.len() + 1]);
    }
    out
}

pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for ch in s.trim_end_matches('=').bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        } as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

pub fn random(n: usize) -> Result<Vec<u8>, String> {
    let mut b = vec![0u8; n];
    ring::rand::SystemRandom::new().fill(&mut b).map_err(|_| "no random numbers on this computer".to_string())?;
    Ok(b)
}

/// Compares two secrets without stopping at the first difference.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// PKCE: the S256 challenge for a verifier.
pub fn challenge(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

/// An opaque id for this computer, the same every time (not a user id).
pub fn new_host_id() -> Result<String, String> {
    let mut b = random(16)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!("urn:uuid:{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32]))
}

// ------------------------------------------------------------------ sign-in

/// One sign-in in progress (in memory only).
#[derive(Clone)]
pub struct Pending {
    pub state: String,
    pub nonce: String,
    pub verifier: String,
    pub client_id: String,
    pub redirect: String,
    pub started: f64,
}

pub struct Login {
    pub url: String,
    pub pending: Pending,
}

/// The address that starts a sign-in on auth.openai.com.
pub fn start(port: u16, host_id: &str, client_id: Option<&str>, now: f64) -> Result<Login, String> {
    let state = b64url(&random(24)?);
    let nonce = b64url(&random(24)?);
    let verifier = b64url(&random(48)?);
    let redirect = format!("http://127.0.0.1:{port}/auth/callback");
    let cid = client_id.filter(|c| !c.is_empty()).unwrap_or(FIRST_CLIENT).to_string();
    let ch = challenge(&verifier);
    let mut q: Vec<(&str, &str)> = vec![
        ("client_id", cid.as_str()),
        ("ext_agent_host_id", host_id),
        ("response_type", "code"),
        ("redirect_uri", redirect.as_str()),
        ("scope", SCOPE),
        ("resource", RESOURCE),
        ("state", state.as_str()),
        ("nonce", nonce.as_str()),
        ("code_challenge_method", "S256"),
        ("code_challenge", ch.as_str()),
    ];
    if cid == FIRST_CLIENT {
        q.push(("agent_name_hint", APP_NAME));
    }
    let url = reqwest::Url::parse_with_params(AUTHORIZE, &q).map_err(|e| e.to_string())?.to_string();
    Ok(Login { url, pending: Pending { state, nonce, verifier, client_id: cid, redirect, started: now } })
}

/// What came back to /auth/callback, checked against the sign-in we started.
/// Returns the code and the client id to use from now on.
pub fn check_callback(p: &Pending, q: &[(String, String)], now: f64) -> Result<(String, String), String> {
    let get = |k: &str| q.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
    if let Some(e) = get("error") {
        let why = get("error_description").unwrap_or(e);
        return Err(format!("ChatGPT sign-in stopped: {}", globe_core::assist::plain(why, 160)));
    }
    if now - p.started > PENDING_MS {
        return Err("That sign-in took too long. Start it again from the assistant settings.".into());
    }
    let state = get("state").unwrap_or("");
    if state.is_empty() || !same(state.as_bytes(), p.state.as_bytes()) {
        return Err("That sign-in answer doesn't match the one this program started.".into());
    }
    let code = get("code").filter(|c| !c.is_empty()).ok_or("OpenAI sent no sign-in code.")?;
    let cid = match get("client_id").filter(|c| !c.is_empty()) {
        Some(c) => c.to_string(),
        None if p.client_id != FIRST_CLIENT => p.client_id.clone(),
        None => return Err("OpenAI didn't send this app's client id.".into()),
    };
    if cid.len() > 200 || !cid.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("OpenAI sent a client id this app can't read.".into());
    }
    Ok((code.to_string(), cid))
}

/// The parts of the ID token's payload we check: issuer, audience (our
/// client id), expiry and the nonce we sent.
pub fn check_claims(c: &Value, client_id: &str, nonce: &str, now_s: f64) -> Result<(), String> {
    if c.get("iss").and_then(|v| v.as_str()) != Some(ISSUER) {
        return Err("the sign-in token isn't from auth.openai.com".into());
    }
    let aud_ok = match c.get("aud") {
        Some(Value::String(a)) => a == client_id,
        Some(Value::Array(a)) => a.iter().any(|x| x.as_str() == Some(client_id)),
        _ => false,
    };
    if !aud_ok {
        return Err("the sign-in token is for another app".into());
    }
    let exp = c.get("exp").and_then(|v| v.as_f64()).unwrap_or(0.0);
    if exp + 60.0 < now_s {
        return Err("the sign-in token has expired".into());
    }
    if c.get("nonce").and_then(|v| v.as_str()) != Some(nonce) {
        return Err("the sign-in token doesn't match this sign-in".into());
    }
    Ok(())
}

/// Checks an RS256 ID token's signature against OpenAI's published keys
/// (the JWKS from its discovery document), then its claims.
pub fn verify_id_token(token: &str, jwks: &Value, client_id: &str, nonce: &str, now_s: f64) -> Result<Value, String> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return Err("the sign-in token isn't a signed token".into());
    }
    let header: Value = b64url_decode(parts[0]).and_then(|b| serde_json::from_slice(&b).ok()).ok_or("bad token header")?;
    if header.get("alg").and_then(|a| a.as_str()) != Some("RS256") {
        return Err("the sign-in token uses a signature this app doesn't check".into());
    }
    let kid = header.get("kid").and_then(|k| k.as_str()).unwrap_or("");
    let key = jwks
        .get("keys")
        .and_then(|k| k.as_array())
        .into_iter()
        .flatten()
        .find(|k| {
            k.get("kty").and_then(|t| t.as_str()) == Some("RSA") && (kid.is_empty() || k.get("kid").and_then(|x| x.as_str()) == Some(kid))
        })
        .ok_or("OpenAI's signing key for this token wasn't found")?;
    let n = key.get("n").and_then(|v| v.as_str()).and_then(b64url_decode).ok_or("bad signing key")?;
    let e = key.get("e").and_then(|v| v.as_str()).and_then(b64url_decode).ok_or("bad signing key")?;
    let sig = b64url_decode(parts[2]).ok_or("bad signature")?;
    let msg = format!("{}.{}", parts[0], parts[1]);
    ring::signature::RsaPublicKeyComponents { n: &n, e: &e }
        .verify(&ring::signature::RSA_PKCS1_2048_8192_SHA256, msg.as_bytes(), &sig)
        .map_err(|_| "the sign-in token's signature doesn't check out".to_string())?;
    let claims: Value = b64url_decode(parts[1]).and_then(|b| serde_json::from_slice(&b).ok()).ok_or("bad token payload")?;
    check_claims(&claims, client_id, nonce, now_s)?;
    Ok(claims)
}

/// The access token in memory, and when it runs out (ms).
#[derive(Clone)]
pub struct Session {
    pub access: String,
    pub expires: f64,
}

#[derive(Default)]
pub struct ChatGpt {
    pub pending: Mutex<Option<Pending>>,
    pub session: Mutex<Option<Session>>,
    /// Refreshes run one at a time: the refresh token rotates.
    pub refreshing: tokio::sync::Mutex<()>,
}

/// What the key store keeps: the refresh token and the client id it was issued to.
pub fn stored(store: &dyn SecretStore) -> Result<Option<(String, String)>, String> {
    let Some(raw) = store.get(STORE_NAME)? else { return Ok(None) };
    let v: Value = serde_json::from_str(&raw).map_err(|_| "the saved ChatGPT sign-in can't be read; sign in again".to_string())?;
    let cid = v.get("client_id").and_then(|c| c.as_str()).unwrap_or("").to_string();
    let rt = v.get("refresh_token").and_then(|c| c.as_str()).unwrap_or("").to_string();
    if cid.is_empty() || rt.is_empty() {
        return Ok(None);
    }
    Ok(Some((cid, rt)))
}

pub fn save(store: &dyn SecretStore, client_id: &str, refresh: &str) -> Result<(), String> {
    store.set(STORE_NAME, &serde_json::json!({"client_id": client_id, "refresh_token": refresh}).to_string())
}

/// Reads a token answer: the access token, its lifetime (s), the new refresh
/// token, the ID token, and whether ChatGPT plan use was granted.
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    pub id_token: String,
    pub expires_in: f64,
    pub plan_granted: bool,
}

pub fn read_tokens(v: &Value) -> Result<Tokens, String> {
    if let Some(e) = v.get("error") {
        let why = v.get("error_description").and_then(|d| d.as_str()).or_else(|| e.as_str()).unwrap_or("refused");
        return Err(format!("OpenAI refused the sign-in: {}", globe_core::assist::plain(why, 160)));
    }
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let access = s("access_token");
    if access.is_empty() {
        return Err("OpenAI sent no access token.".into());
    }
    Ok(Tokens {
        plan_granted: s("scope").split_whitespace().any(|x| x == PLAN_SCOPE),
        access,
        refresh: s("refresh_token"),
        id_token: s("id_token"),
        expires_in: v.get("expires_in").and_then(|x| x.as_f64()).unwrap_or(3600.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_round_trip() {
        for s in [&b""[..], b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar", &[0xfb, 0xff, 0xfe]] {
            assert_eq!(b64url_decode(&b64url(s)).unwrap(), s);
        }
        assert_eq!(b64url(b"foobar"), "Zm9vYmFy");
        assert_eq!(b64url(&[0xfb, 0xff]), "-_8");
        assert!(b64url_decode("a b").is_none());
    }

    #[test]
    fn pkce_matches_the_rfc_example() {
        // RFC 7636, appendix B.
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn sign_in_address_and_callback() {
        let host = new_host_id().unwrap();
        assert!(host.starts_with("urn:uuid:") && host.len() == 45, "{host}");
        let l = start(8788, &host, None, 1000.0).unwrap();
        assert!(l.url.starts_with("https://auth.openai.com/api/accounts/authorize?"));
        for part in
            ["client_id=dynamic_agent_client", "code_challenge_method=S256", "agent_name_hint=Northern+Lights", "response_type=code"]
        {
            assert!(l.url.contains(part), "{part} in {}", l.url);
        }
        assert!(l.url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A8788%2Fauth%2Fcallback"), "{}", l.url);
        assert!(l.url.contains("chatgpt.tokens.use.direct"));
        assert!(!l.url.contains(&l.pending.verifier), "the verifier never leaves this program");
        let p = l.pending.clone();
        let q = |v: &[(&str, &str)]| v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        let ok = q(&[("code", "abc"), ("state", p.state.as_str()), ("client_id", "oaiapp_123")]);
        assert_eq!(check_callback(&p, &ok, 2000.0).unwrap(), ("abc".to_string(), "oaiapp_123".to_string()));
        assert!(check_callback(&p, &q(&[("code", "abc"), ("state", "other"), ("client_id", "x")]), 2000.0).is_err());
        assert!(check_callback(&p, &ok, 1000.0 + 11.0 * 60_000.0).is_err(), "too old");
        assert!(check_callback(&p, &q(&[("state", p.state.as_str()), ("client_id", "x")]), 2000.0).is_err(), "no code");
        assert!(check_callback(&p, &q(&[("code", "abc"), ("state", p.state.as_str())]), 2000.0).is_err(), "no issued client id");
        assert!(check_callback(&p, &q(&[("error", "access_denied")]), 2000.0).unwrap_err().contains("access_denied"));
        // A returning user signs in with the client id issued the first time.
        let again = start(8788, &host, Some("oaiapp_123"), 0.0).unwrap();
        assert!(again.url.contains("client_id=oaiapp_123") && !again.url.contains("agent_name_hint"));
    }

    #[test]
    fn id_token_claims() {
        let c = serde_json::json!({"iss": ISSUER, "aud": "oaiapp_1", "exp": 2000.0, "nonce": "n1"});
        assert!(check_claims(&c, "oaiapp_1", "n1", 1000.0).is_ok());
        assert!(check_claims(&c, "oaiapp_2", "n1", 1000.0).is_err());
        assert!(check_claims(&c, "oaiapp_1", "n2", 1000.0).is_err());
        assert!(check_claims(&c, "oaiapp_1", "n1", 5000.0).is_err());
        let arr = serde_json::json!({"iss": ISSUER, "aud": ["x", "oaiapp_1"], "exp": 2000.0, "nonce": "n1"});
        assert!(check_claims(&arr, "oaiapp_1", "n1", 1000.0).is_ok());
        let bad = serde_json::json!({"iss": "https://evil.example", "aud": "oaiapp_1", "exp": 2000.0, "nonce": "n1"});
        assert!(check_claims(&bad, "oaiapp_1", "n1", 1000.0).is_err());
        assert!(verify_id_token("a.b", &serde_json::json!({}), "x", "n", 0.0).is_err());
        let none_alg = format!("{}.{}.", b64url(br#"{"alg":"none"}"#), b64url(br#"{}"#));
        assert!(verify_id_token(&none_alg, &serde_json::json!({}), "x", "n", 0.0).is_err(), "unsigned tokens are refused");
    }

    #[test]
    fn token_answers() {
        let t = read_tokens(&serde_json::json!({"access_token": "a", "refresh_token": "r", "id_token": "i", "expires_in": 3600, "scope": "openid offline_access chatgpt.tokens.use.direct"})).unwrap();
        assert!(t.plan_granted);
        assert_eq!(t.expires_in, 3600.0);
        let t = read_tokens(&serde_json::json!({"access_token": "a", "scope": "openid"})).unwrap();
        assert!(!t.plan_granted);
        assert!(read_tokens(&serde_json::json!({"error": "invalid_grant"})).is_err());
    }

    #[test]
    fn stored_sign_in_round_trip() {
        let s = crate::assistant::keys::MemStore::default();
        assert_eq!(stored(&s).unwrap(), None);
        save(&s, "oaiapp_1", "rt-1").unwrap();
        assert_eq!(stored(&s).unwrap(), Some(("oaiapp_1".to_string(), "rt-1".to_string())));
    }
}
