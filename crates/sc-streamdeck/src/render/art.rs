//! Bundled art drawn beneath a readout, loaded relative to the plugin directory.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use tiny_skia::Pixmap;

pub type Art = Arc<Pixmap>;

pub struct ArtCache {
    entries: Mutex<Option<HashMap<String, Option<Art>>>>,
}

impl Default for ArtCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ArtCache {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Mutex::new(None),
        }
    }

    #[must_use]
    pub fn load(&self, relative: &str) -> Option<Art> {
        self.load_with(relative, read)
    }

    #[must_use]
    pub fn load_background(&self, path: &str) -> Option<Art> {
        self.load_with(path, read_background)
    }

    fn load_with(&self, key: &str, reader: fn(&str) -> Option<Art>) -> Option<Art> {
        let mut guard = self.entries.lock();
        let entries = guard.get_or_insert_with(HashMap::new);
        if let Some(cached) = entries.get(key) {
            return cached.clone();
        }

        let loaded = reader(key);
        entries.insert(key.to_owned(), loaded.clone());
        loaded
    }

    pub fn forget_all(&self) {
        self.entries.lock().take();
    }
}

static CACHE: ArtCache = ArtCache::new();

#[cfg(target_os = "linux")]
static HOST_ASSET_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

#[cfg(target_os = "linux")]
pub(crate) fn set_host_asset_dir(dir: PathBuf) {
    let _ = HOST_ASSET_DIR.set(dir);
}

pub const PLUGIN_DIR_ENV: &str = "SC_STREAMDECK_PLUGIN_DIR";

#[must_use]
pub fn plugin_dir() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(dir) = HOST_ASSET_DIR.get() {
        return Some(dir.clone());
    }
    if let Some(dir) = std::env::var_os(PLUGIN_DIR_ENV) {
        return Some(PathBuf::from(dir));
    }
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

#[must_use]
pub fn load(relative: &str) -> Option<Art> {
    CACHE.load(relative)
}

#[must_use]
pub fn load_background(path: &str) -> Option<Art> {
    CACHE.load_background(path)
}

#[cfg(test)]
#[must_use]
pub(crate) fn exclusive() -> Exclusive {
    static ORDER: Mutex<()> = Mutex::new(());

    let guard = ORDER.lock();
    CACHE.forget_all();
    Exclusive { _order: guard }
}

#[cfg(test)]
pub(crate) struct Exclusive {
    _order: parking_lot::MutexGuard<'static, ()>,
}

#[cfg(test)]
impl Exclusive {
    pub(crate) fn cache(&self) -> &'static ArtCache {
        &CACHE
    }

    /// Makes `relative` load as a one-pixel image until the guard drops.
    pub(crate) fn plant(&self, relative: &str) {
        let pixel = Pixmap::new(1, 1).expect("a 1x1 pixmap is valid");
        CACHE
            .entries
            .lock()
            .get_or_insert_with(HashMap::new)
            .insert(relative.to_owned(), Some(Arc::new(pixel)));
    }
}

#[cfg(test)]
impl Drop for Exclusive {
    fn drop(&mut self) {
        CACHE.forget_all();
    }
}

fn read(relative: &str) -> Option<Art> {
    decode(&resolve(relative)?)
}

fn read_background(path: &str) -> Option<Art> {
    if is_contained(path) {
        return read(path);
    }
    let absolute = Path::new(path);
    let is_png = absolute
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"));
    (absolute.is_absolute() && is_png && !names_a_share_or_device(path))
        .then(|| decode(absolute))
        .flatten()
}

/// Opening a share or device path connects out, and Windows can send the user's credentials, before the read fails.
fn names_a_share_or_device(path: &str) -> bool {
    path.chars()
        .take(2)
        .filter(|character| matches!(character, '/' | '\\'))
        .count()
        == 2
}

const MAX_ART_BYTES: u64 = 32 * 1024 * 1024;

const MAX_ART_SIDE: u32 = 4096;

fn decode(path: &Path) -> Option<Art> {
    use std::io::Read;

    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_ART_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_ART_BYTES {
        return None;
    }
    let (width, height) = png_size(&bytes)?;
    if width > MAX_ART_SIDE || height > MAX_ART_SIDE {
        return None;
    }
    Pixmap::decode_png(&bytes).ok().map(Arc::new)
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let header = bytes.get(12..24)?;
    if &header[..4] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(header[4..8].try_into().ok()?);
    let height = u32::from_be_bytes(header[8..12].try_into().ok()?);
    Some((width, height))
}

fn resolve(relative: &str) -> Option<PathBuf> {
    if !is_contained(relative) {
        return None;
    }
    Some(plugin_dir()?.join(relative))
}

pub(crate) fn is_contained(relative: &str) -> bool {
    let path = Path::new(relative);
    if relative.is_empty() || path.is_absolute() {
        return false;
    }
    // `C:foo` is not `is_absolute` here, and a backslash is a filename character on Linux.
    if relative.contains('\\') {
        return false;
    }
    path.components()
        .all(|component| matches!(component, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_that_leaves_the_bundle_is_refused() {
        for escape in [
            "../../../etc/passwd",
            "/etc/passwd",
            "imgs/../../secrets.png",
            "C:\\Windows\\win.ini",
            "imgs\\bg\\art.png",
            "",
            ".",
        ] {
            assert!(!is_contained(escape), "{escape} should be refused");
            assert_eq!(resolve(escape), None, "{escape}");
        }
    }

    #[test]
    fn a_background_on_a_share_or_device_is_refused_before_it_is_opened() {
        for remote in [
            r"\\attacker\share\art.png",
            "//attacker/share/art.png",
            r"\\?\UNC\attacker\share\art.png",
            r"\\.\pipe\art.png",
            r"/\attacker\share\art.png",
        ] {
            assert!(
                names_a_share_or_device(remote),
                "{remote} should be refused"
            );
            assert!(read_background(remote).is_none(), "{remote}");
        }
        for local in [
            r"C:\Users\pilot\art.png",
            "/home/pilot/art.png",
            "imgs/bg/art.png",
        ] {
            assert!(!names_a_share_or_device(local), "{local} should be allowed");
        }
    }

    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes
    }

    #[test]
    fn an_image_larger_than_a_deck_can_use_is_not_decoded() {
        let dir = std::env::temp_dir().join(format!("art-bounds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let huge = dir.join("huge.png");
        std::fs::write(&huge, png_header(MAX_ART_SIDE + 1, 1)).expect("write header");

        assert_eq!(png_size(&png_header(640, 480)), Some((640, 480)));
        assert!(decode(&huge).is_none());

        let oversized = dir.join("oversized.png");
        let file = std::fs::File::create(&oversized).expect("create");
        file.set_len(MAX_ART_BYTES + 1).expect("grow");
        assert!(decode(&oversized).is_none());

        std::fs::remove_dir_all(&dir).expect("clean up");
    }

    #[test]
    fn a_path_inside_the_bundle_is_accepted() {
        for good in ["imgs/bg/cockpit.png", "art.png", "a/b/c/d.png"] {
            assert!(is_contained(good), "{good} should be accepted");
        }
    }

    #[test]
    fn a_missing_file_is_cached_as_absent_rather_than_retried() {
        let cache = ArtCache::new();
        let missing = "imgs/bg/definitely-not-here.png";
        assert!(cache.load(missing).is_none());
        assert!(
            cache
                .entries
                .lock()
                .as_ref()
                .is_some_and(|entries| entries.contains_key(missing)),
            "the failure has to be remembered — the key asks 13 times a second"
        );
    }

    #[test]
    fn the_guard_makes_the_shared_cache_safe_to_assert_on() {
        let art = exclusive();
        let missing = "imgs/bg/definitely-not-here.png";
        assert!(art.cache().load(missing).is_none());
        assert!(art
            .cache()
            .entries
            .lock()
            .as_ref()
            .is_some_and(|entries| entries.contains_key(missing)));
    }

    #[test]
    fn two_caches_do_not_share_entries() {
        let mine = ArtCache::new();
        let yours = ArtCache::new();
        let missing = "imgs/bg/definitely-not-here.png";

        assert!(mine.load(missing).is_none());
        yours.forget_all();
        assert!(
            mine.entries
                .lock()
                .as_ref()
                .is_some_and(|entries| entries.contains_key(missing)),
            "a flush of one cache emptied another"
        );
    }
}
