//! Where the user's own API keys and the ChatGPT sign-in live: only in the
//! computer's own credential store (Windows Credential Manager, the macOS
//! Keychain, the Linux Secret Service), through the `keyring` crate. Never in
//! the repo, .env, logs, recordings, /api/health, .globe files or anything the
//! page can read back: the page only ever sees the last 4 characters.

use std::collections::HashMap;
use std::sync::Mutex;

/// The name the entries are saved under in the credential store.
pub const SERVICE: &str = "globe-dashboard";

pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, value: &str) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
}

/// The computer's own credential store.
pub struct OsStore;

fn os_err(e: keyring::Error) -> String {
    // The keyring's own errors never contain the secret, but keep them short.
    let s = e.to_string();
    let s: String = s.chars().take(160).collect();
    format!("the computer's key store said: {s}")
}

impl SecretStore for OsStore {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        let e = keyring::Entry::new(SERVICE, name).map_err(os_err)?;
        match e.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(os_err(err)),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        let e = keyring::Entry::new(SERVICE, name).map_err(os_err)?;
        e.set_password(value).map_err(os_err)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        let e = keyring::Entry::new(SERVICE, name).map_err(os_err)?;
        match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(os_err(err)),
        }
    }
}

/// A store in memory, for tests.
#[derive(Default)]
pub struct MemStore(pub Mutex<HashMap<String, String>>);

impl SecretStore for MemStore {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().map_err(|_| "lock")?.get(name).cloned())
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.0.lock().map_err(|_| "lock")?.insert(name.into(), value.into());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.0.lock().map_err(|_| "lock")?.remove(name);
        Ok(())
    }
}

/// The only part of a key the page may see: its last 4 characters.
pub fn last4(key: &str) -> String {
    let c: Vec<char> = key.trim().chars().collect();
    if c.len() < 12 {
        return "····".into();
    }
    c[c.len() - 4..].iter().collect()
}

/// A pasted key: trimmed, one line of printable ASCII, a sensible length.
pub fn clean_key(raw: &str) -> Result<String, String> {
    let k = raw.trim();
    if k.len() < 20 || k.len() > 400 {
        return Err("That doesn't look like an API key (wrong length).".into());
    }
    if !k.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("That doesn't look like an API key (it has spaces or unusual characters).".into());
    }
    Ok(k.to_string())
}

/// Takes every secret out of a text (an upstream error, a log line) before it
/// is shown or printed: the exact secrets given, and anything shaped like a
/// key or bearer token.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut t = text.to_string();
    for s in secrets.iter().filter(|s| s.len() >= 8) {
        t = t.replace(*s, "[key hidden]");
    }
    let words: Vec<String> = t
        .split(' ')
        .map(|w| {
            let core = w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_' && c != '.');
            let keyish = ["sk-", "sk_", "AIza", "Bearer", "ya29.", "eyJ", "oaiapp_"].iter().any(|p| core.starts_with(p))
                || (core.len() >= 32
                    && core.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                    && core.chars().any(|c| c.is_ascii_digit()));
            if keyish && core.len() >= 12 {
                w.replace(core, "[key hidden]")
            } else {
                w.to_string()
            }
        })
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_only_the_last_four() {
        assert_eq!(last4("sk-ant-api03-abcdefghijklmnop-WXYZ"), "WXYZ");
        assert_eq!(last4("short"), "····");
    }

    #[test]
    fn checks_pasted_keys() {
        assert!(clean_key("  sk-proj-0123456789abcdefghij \n").is_ok());
        assert!(clean_key("sk 0123456789 abcdefghij").is_err());
        assert!(clean_key("abc").is_err());
    }

    #[test]
    fn hides_keys_in_error_text() {
        let key = "AIzaSyD-0123456789abcdefghijklmnopqrstu";
        let e = format!("API key not valid. Please pass a valid API key. ({key})");
        let r = redact(&e, &[key]);
        assert!(!r.contains(key), "{r}");
        assert!(r.contains("API key not valid"));
        // Shaped like a key, even when it isn't the one we know.
        let r = redact("Incorrect API key provided: sk-proj-abcdefghijklmnop1234.", &[]);
        assert!(!r.contains("sk-proj-abcdefghijklmnop1234"), "{r}");
        let r = redact("Authorization: Bearer eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJ4In0.sig", &[]);
        assert!(!r.contains("eyJhbGciOiJSUzI1NiJ9"), "{r}");
        assert_eq!(redact("model not found", &[]), "model not found");
    }

    #[test]
    fn memory_store_round_trip() {
        let s = MemStore::default();
        assert_eq!(s.get("a").unwrap(), None);
        s.set("a", "secret-value-123").unwrap();
        assert_eq!(s.get("a").unwrap().as_deref(), Some("secret-value-123"));
        s.delete("a").unwrap();
        assert_eq!(s.get("a").unwrap(), None);
    }
}
