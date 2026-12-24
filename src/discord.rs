//! Alerts to the user's own Discord channel, through a webhook they made there.
use crate::{net, util::data_dir};
use serde_json::json;
use std::{fs, path::PathBuf, ptr::{null, null_mut}, time::Duration};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

pub const RED: u32 = 0xff5c5c;
pub const GREEN: u32 = 0x35c26b;
pub const YELLOW: u32 = 0xf5b82e;

/// Anyone who has the address can post to the channel, so it's kept encrypted for this Windows account.
#[derive(Default)]
pub struct Webhook {
    url: String,
}

fn file() -> PathBuf {
    data_dir().join("discord.bin")
}

impl Webhook {
    pub fn load() -> Self {
        let url = fs::read(file()).ok().and_then(|b| crypt(&b, false)).and_then(|b| String::from_utf8(b).ok()).filter(|u| split(u).is_some());
        Self { url: url.unwrap_or_default() }
    }

    pub fn set(&self) -> bool {
        !self.url.is_empty()
    }
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Which webhook it is, without giving it away.
    pub fn hint(&self) -> String {
        split(&self.url).and_then(|(_, p)| p.split('/').nth(3).map(|id| format!("Webhook \u{2026}{}", &id[id.len().saturating_sub(4)..]))).unwrap_or_default()
    }

    /// Empty removes it.
    pub fn change(&mut self, url: &str) -> Result<(), String> {
        let url = url.trim();
        if url.is_empty() {
            self.url.clear();
            return fs::remove_file(file()).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }).map_err(|e| format!("Couldn't remove the webhook: {e}"));
        }
        split(url).ok_or("That isn't a Discord webhook. It starts with https://discord.com/api/webhooks/")?;
        let b = crypt(url.as_bytes(), true).ok_or("Windows couldn't encrypt the webhook, so it wasn't saved.")?;
        fs::create_dir_all(data_dir()).and_then(|_| fs::write(file(), b)).map_err(|e| format!("Couldn't save the webhook: {e}"))?;
        self.url = url.into();
        Ok(())
    }

    /// Posts in the background; `done` hears how it went.
    pub fn send(&self, title: &str, text: &str, color: u32, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let Some((host, path)) = split(&self.url).map(|(h, p)| (h.to_string(), p.to_string())) else { return };
        let body = message(title, text, color);
        std::thread::spawn(move || done(post(&host, &path, &body)));
    }
}

fn post(host: &str, path: &str, body: &str) -> Result<(), String> {
    for again in [true, false] {
        let (status, answer) = if cfg!(feature = "mock") { pretend(path, body) } else { net::post(host, path, body)? };
        match status {
            200..=299 => return Ok(()),
            429 if again => {
                let wait = serde_json::from_str::<serde_json::Value>(&answer).ok().and_then(|v| v["retry_after"].as_f64()).unwrap_or(2.0);
                std::thread::sleep(Duration::from_secs_f64(wait.clamp(0.5, 30.0)));
            }
            401 | 403 | 404 => return Err("Discord doesn't know that webhook. Was it deleted?".into()),
            s => return Err(format!("Discord answered with an error ({s}).")),
        }
    }
    Err("Discord is busy, so that alert was dropped.".into())
}

fn pretend(path: &str, body: &str) -> (u32, String) {
    let status = fs::read_to_string(data_dir().join("discord_status")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(204);
    #[cfg(feature = "mock")]
    crate::util::note("discord.txt", &format!("{path} {body}"));
    let _ = (path, body);
    (status, String::new())
}

fn message(title: &str, text: &str, color: u32) -> String {
    let mut embed = json!({ "title": plain(title, 250), "color": color });
    if !text.is_empty() {
        embed["description"] = plain(text, 1000).into();
    }
    json!({
        "username": "GoulashStrap",
        // Names can't ping anyone.
        "allowed_mentions": { "parse": [] },
        "embeds": [embed],
    }).to_string()
}

/// Discord would read `_a_` in a name as italics.
fn plain(s: &str, most: usize) -> String {
    s.chars().take(most).fold(String::new(), |mut o, c| {
        if "\\_*~`|>#[]".contains(c) {
            o.push('\\');
        }
        o.push(c);
        o
    })
}

/// Host and path of a genuine webhook address.
fn split(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let at = rest.find('/')?;
    let (host, path) = rest.split_at(at);
    let mut p = path.strip_prefix("/api/webhooks/")?.split('/');
    let (id, token) = (p.next()?, p.next()?);
    let ok = ["discord.com", "discordapp.com", "ptb.discord.com", "canary.discord.com"].contains(&host)
        && p.next().is_none() && (5..=25).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
        && (20..=120).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    ok.then_some((host, path))
}

pub(crate) fn crypt(b: &[u8], lock: bool) -> Option<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as _ };
    let mut to = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    unsafe {
        let ok = if lock {
            CryptProtectData(&from, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut to)
        } else {
            CryptUnprotectData(&from, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut to)
        };
        if ok == 0 || to.pbData.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(to.pbData as _);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "https://discord.com/api/webhooks/123456789012345678/abcDEF-_0123456789abcDEF0123456789";

    #[test]
    fn addresses() {
        assert_eq!(split(GOOD).unwrap().0, "discord.com");
        assert_eq!(Webhook { url: GOOD.into() }.hint(), "Webhook \u{2026}5678");
        let token = "abcDEF-_0123456789abcDEF0123456789";
        for bad in ["", "hi", "http://discord.com/api/webhooks/123456789/x", &GOOD.replace("discord.com", "evil.com"), &GOOD.replace("discord.com", "discord.com.evil.com"), &GOOD.replace("discord.com", "a@evil.com"), &format!("{GOOD}/github"), &format!("https://discord.com/api/webhooks/12345x/{token}"), &format!("{GOOD}?wait=true")] {
            assert!(split(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn secret_and_message() {
        let b = crypt(GOOD.as_bytes(), true).unwrap();
        assert!(!b.windows(8).any(|w| w == b"webhooks"));
        assert_eq!(crypt(&b, false).unwrap(), GOOD.as_bytes());
        assert!(crypt(b"junk", false).is_none());
        let v: serde_json::Value = serde_json::from_str(&message("a_b (1) \"x\"", "l1\nl2 @everyone", RED)).unwrap();
        assert_eq!((v["embeds"][0]["title"].as_str(), v["embeds"][0]["description"].as_str()), (Some("a\\_b (1) \"x\""), Some("l1\nl2 @everyone")));
        assert_eq!(v["allowed_mentions"]["parse"], json!([]));
    }

    /// Reaches Discord with a webhook that doesn't exist.
    #[test]
    #[ignore]
    fn real_answer() {
        let (_, path) = split(GOOD).unwrap();
        assert_eq!(post("discord.com", path, &message("t", "x", RED)), Err("Discord doesn't know that webhook. Was it deleted?".into()));
    }
}
