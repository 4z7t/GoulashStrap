use std::path::PathBuf;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn local_appdata() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// Where GoulashStrap keeps settings, its installed copy and any Roblox versions it downloads.
pub fn data_dir() -> PathBuf {
    #[cfg(feature = "mock")]
    if let Some(d) = std::env::var_os("GOULASH_MOCK_DIR") {
        return d.into();
    }
    local_appdata().join("GoulashStrap")
}

/// Tells the UI test where everything clickable is.
#[cfg(feature = "mock")]
pub fn dump(file: &str, hits: &crate::ui::Hits) {
    let t: String = hits.iter().map(|(r, a)| format!("{a:?}\t{}\t{}\n", (r.left + r.right) / 2, (r.top + r.bottom) / 2)).collect();
    let _ = std::fs::write(data_dir().join(file), t);
}

/// Timings for the UI test.
#[cfg(feature = "mock")]
pub fn log(file: &str, ms: f32, y: i32) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join(file)) {
        let _ = writeln!(f, "{ms:.2}\t{y}");
    }
}
/// Saves one frame from the middle of the slide, to look at.
#[cfg(feature = "mock")]
pub fn keep(px: &[u32], w: i32, h: i32, blur: i32) {
    use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
    static LAST: AtomicI32 = AtomicI32::new(0);
    if LAST.swap(blur, Relaxed) > blur && (60..100).contains(&blur) {
        LAST.store(0, Relaxed);
        let mut b = format!("{w} {h} {blur}\n").into_bytes();
        b.extend(px.iter().flat_map(|p| p.to_le_bytes()));
        let _ = std::fs::write(data_dir().join("frame.bin"), b);
    }
}

/// Keeps a line for the UI test.
#[cfg(feature = "mock")]
pub fn note(file: &str, line: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join(file)) {
        let _ = writeln!(f, "{line}");
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 that survives links and chats: URL alphabet, no padding.
pub fn b64(data: &[u8]) -> String {
    data.chunks(3)
        .flat_map(|c| {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            (0..c.len() + 1).map(move |i| B64[(n >> (18 - 6 * i) & 63) as usize] as char)
        })
        .collect()
}

pub fn unb64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for c in text.as_bytes().chunks(4) {
        if c.len() == 1 {
            return None;
        }
        let mut n = 0u32;
        for i in 0..4 {
            n = n << 6 | c.get(i).map_or(Some(0), |b| B64.iter().position(|x| x == b))? as u32;
        }
        out.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64() {
        for n in 0..70u8 {
            let d: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37) ^ 0xa5).collect();
            assert_eq!(super::unb64(&super::b64(&d)).unwrap(), d);
        }
        assert_eq!(super::b64(b"hello"), "aGVsbG8");
        assert!(super::unb64("a").is_none() && super::unb64("a+b/").is_none());
    }
}
