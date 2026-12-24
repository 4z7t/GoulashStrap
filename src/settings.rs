use crate::{skin::SKINS, util::{data_dir, wide}};
use std::{fs, path::PathBuf, ptr::{null, null_mut}};
use windows_sys::Win32::System::Registry::*;

const PROTOCOLS: [&str; 2] = ["roblox-player", "roblox"];

/// On/off choices, stored by position in `OPTIONS`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Opt {
    Background,
    Previews,
    Mute,
    Streamer,
    Tooltips,
    ShowConsole,
    Timestamps,
    Output,
    Errors,
    ClearOnTeleport,
    Rejoin,
    Notify,
    Memory,
    /// What goes to Discord.
    TellDrops,
    TellBack,
    TellMemory,
    /// Keep GoulashStrap itself up to date.
    Updates,
}
const COUNT: usize = 17;
const OPTIONS: [(&str, bool); COUNT] = [
    ("background", true), ("previews", true), ("mute", true), ("streamer", false), ("tooltips", false),
    ("show_logs", true), ("timestamps", true), ("redirect_output", false), ("redirect_errors", false), ("clear_on_teleport", false),
    ("auto_rejoin", true), ("notify", true), ("memory_warning", true),
    ("discord_drops", true), ("discord_back", true), ("discord_memory", true),
    ("auto_update", true),
];

/// Frame rate limits there are; 0 is none.
pub const FPS: [u32; 3] = [0, 30, 60];
/// Fewest and most console lines to keep.
pub const SCROLLBACK: (usize, usize) = (100, 10_000);

pub struct Settings {
    on: [bool; COUNT],
    /// How many console lines to keep.
    pub scrollback: usize,
    /// Frame rate for clients we start; 0 leaves Roblox's own setting.
    pub fps: u32,
    /// Which of `skin::SKINS`.
    pub skin: usize,
    /// Where the mini window was left.
    pub mini_at: Option<(i32, i32)>,
    /// Who opened website links before us, so switching off puts it back.
    previous: [String; 2],
}

fn file() -> PathBuf {
    data_dir().join("settings.txt")
}

impl Settings {
    pub fn load() -> Self {
        Self::parse(&fs::read_to_string(file()).unwrap_or_default())
    }

    /// Settings from the file's text; whatever is missing gets its default.
    pub fn parse(t: &str) -> Self {
        let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::to_string);
        Self {
            on: OPTIONS.map(|(k, default)| get(k).map_or(default, |v| v == "1")),
            scrollback: get("scrollback").and_then(|v| v.parse().ok()).unwrap_or(500).clamp(SCROLLBACK.0, SCROLLBACK.1),
            fps: get("fps_limit").and_then(|v| v.parse().ok()).filter(|n| FPS.contains(n)).unwrap_or(30),
            skin: get("ui").and_then(|v| SKINS.iter().position(|s| s.name == v)).unwrap_or(0),
            mini_at: get("mini_at").and_then(|v| v.split_once(',').and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))),
            previous: PROTOCOLS.map(|p| get(p).unwrap_or_default()),
        }
    }

    pub fn is(&self, o: Opt) -> bool {
        self.on[o as usize]
    }

    pub fn set(&mut self, o: Opt, on: bool) {
        self.on[o as usize] = on;
    }

    pub fn flip(&mut self, o: Opt) {
        self.on[o as usize] ^= true;
    }

    pub fn save(&self) {
        let mut t: String = OPTIONS.iter().zip(self.on).map(|((k, _), v)| format!("{k}={}\n", v as u8)).collect();
        t += &format!("scrollback={}\nfps_limit={}\nui={}\n", self.scrollback, self.fps, SKINS[self.skin].name);
        if let Some((x, y)) = self.mini_at {
            t += &format!("mini_at={x},{y}\n");
        }
        for (p, v) in PROTOCOLS.iter().zip(&self.previous) {
            t += &format!("{p}={v}\n");
        }
        let _ = fs::create_dir_all(data_dir());
        let _ = fs::write(file(), t);
    }

    /// Points the website's Play button at an installed copy of this exe, or back at the previous app.
    pub fn set_play_button(&mut self, on: bool) -> Result<(), String> {
        if on {
            let exe = install_self()?;
            for (i, p) in PROTOCOLS.iter().enumerate() {
                let old = read_command(p);
                if !is_ours(&old) {
                    self.previous[i] = old;
                }
                write(&format!("Software\\Classes\\{p}"), None, &format!("URL: {p} Protocol"))?;
                write(&format!("Software\\Classes\\{p}"), Some("URL Protocol"), "")?;
                write(&command_key(p), None, &format!("\"{}\" \"%1\"", exe.display()))?;
            }
        } else {
            for (i, p) in PROTOCOLS.iter().enumerate() {
                if !is_ours(&read_command(p)) {
                    continue;
                }
                if self.previous[i].is_empty() {
                    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&format!("Software\\Classes\\{p}")).as_ptr()) };
                } else {
                    write(&command_key(p), None, &self.previous[i])?;
                }
            }
        }
        self.save();
        Ok(())
    }
}

/// Website links start the installed copy, so keep it the same version as the one in use.
pub fn refresh_installed() {
    if play_button_is_ours() {
        let _ = install_self();
    }
}

pub fn play_button_is_ours() -> bool {
    is_ours(&read_command(PROTOCOLS[0]))
}

fn is_ours(cmd: &str) -> bool {
    cmd.to_ascii_lowercase().contains("goulashstrap.exe")
}

fn command_key(p: &str) -> String {
    format!("Software\\Classes\\{p}\\shell\\open\\command")
}

/// Copies the exe somewhere permanent, so the website link survives the original being moved.
fn install_self() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let to = data_dir().join("GoulashStrap.exe");
    if me != to {
        fs::create_dir_all(data_dir()).and_then(|_| fs::copy(&me, &to)).map_err(|e| format!("Couldn't install GoulashStrap: {e}"))?;
    }
    Ok(to)
}

fn read_command(p: &str) -> String {
    let (mut b, mut n) = ([0u16; 2048], 4096u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(&command_key(p)).as_ptr(), null(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr() as _, &mut n) };
    if r == 0 { String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]) } else { String::new() }
}

fn write(key: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let (v, n) = (wide(value), name.map(wide));
    let r = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), n.as_ref().map_or(null(), |n| n.as_ptr()), REG_SZ, v.as_ptr() as _, v.len() as u32 * 2)
    };
    if r == 0 { Ok(()) } else { Err(format!("Couldn't change the Play button (registry error {r})")) }
}

/// Only genuine Roblox links may reach the client's command line.
pub fn valid_link(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    (l.starts_with("roblox-player:") || l.starts_with("roblox:")) && s.len() < 16_000 && !s.chars().any(|c| c == '"' || c.is_control())
}

#[cfg(test)]
mod tests {
    #[test]
    fn links() {
        use super::valid_link as v;
        assert!(v("roblox-player:1+launchmode:play+gameinfo:abc"));
        assert!(v("roblox://experiences/start?placeId=1"));
        assert!(!v("--app"));
        assert!(!v("roblox:x\" --evil"));
        assert!(!v("https://roblox.com"));
    }
}
