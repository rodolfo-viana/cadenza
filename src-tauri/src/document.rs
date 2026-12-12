//! An open document: the deck, its media and its editing session.
//!
//! Each open document gets a private working directory
//! (`<cache>/sessions/<id>/`) holding its extracted assets plus a recovery
//! snapshot that is refreshed while editing. The directory is deleted when
//! the document is closed normally, so any directory found at startup belongs
//! to a session that crashed and can be recovered.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::Deck;
use crate::ops::{self, History, Op, OpOutcome};
use crate::package;
use crate::render::{self, Ctx, Mode, SlideRender};
use crate::util::{encode_url_path, now_ms};
use crate::versions::{self, VersionInfo};

const RECOVERY_FILE: &str = "recovery.json";
const RECOVERY_INTERVAL_MS: u64 = 4000;
/// How long a session whose snapshot can't be read is kept.
const KEEP_UNREADABLE: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 3600);

pub struct Document {
    pub id: String,
    pub deck: Deck,
    pub path: Option<PathBuf>,
    pub work_dir: PathBuf,
    pub history: History,
    saved: Deck,
    /// Last rendering sent to the UI, used to send only what changed.
    rendered: HashMap<String, SlideRender>,
    /// Monotonic view order, including saves and other changes to UI metadata.
    view_revision: u64,
    last_recovery: u64,
    /// Recovered or imported: unsaved until the first successful save.
    needs_save: bool,
    /// The version history, newest first. The decks are files of the
    /// session folder (see `versions`).
    pub versions: Vec<VersionInfo>,
    /// The history changed since the file was written.
    versions_dirty: bool,
    /// Versions the file listed that could not be read when it was opened;
    /// none once it is saved again.
    versions_lost: usize,
    /// What the deck cites, as of the last rendering.
    cites: crate::citations::CiteSummary,
}

/// What the UI receives after every change.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DocView {
    pub doc_id: String,
    pub revision: u64,
    pub deck: Deck,
    /// Renderings of slides that changed (all slides when `full`).
    pub slides: HashMap<String, SlideRender>,
    pub full: bool,
    pub dirty: bool,
    pub path: Option<String>,
    pub file_name: String,
    pub can_undo: bool,
    pub can_redo: bool,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    pub outcome: Option<OpOutcome>,
    /// Stylesheet of the deck's theme (UI-relative path; empty for custom
    /// themes, which are part of `deck_css`).
    pub theme_href: &'static str,
    /// Fonts and Cadenza theme variables.
    pub deck_css: String,
    /// The deck's custom CSS, which the editor keeps to the slides.
    pub custom_css: String,
    /// Which references the text cites, in what order, and which cited keys
    /// have no reference.
    pub cites: crate::citations::CiteSummary,
    /// The version history, newest first.
    pub versions: Vec<VersionInfo>,
    /// Versions the file listed that could not be read when it was opened.
    #[serde(skip_serializing_if = "is_zero")]
    pub versions_lost: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct RecoveryFile {
    path: Option<PathBuf>,
    saved_at: u64,
    deck: Deck,
}

/// A crashed session that can be restored.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryInfo {
    pub session_id: String,
    pub title: String,
    pub path: Option<String>,
    pub saved_at: u64,
    pub slides: usize,
}

/// Information about an imported asset.
#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AssetInfo {
    pub name: String,
    /// "image", "video", "audio" or "other".
    pub kind: String,
    pub width: u32,
    pub height: u32,
    pub url: String,
}

/// URL prefix of Tauri's asset protocol on this platform (the equivalent of
/// `convertFileSrc` in JavaScript).
pub fn asset_protocol_base() -> &'static str {
    if cfg!(windows) { "http://asset.localhost/" } else { "asset://localhost/" }
}

/// URL of a file of an open document. Slashes stay as they are, because
/// reveal.js re-encodes background URLs (`%2F` would become `%252F`). On
/// Linux, video and audio come from the local server instead: WebKitGTK's
/// media player can't read `asset://` (see `embed`).
pub fn file_url(path: &Path) -> String {
    #[cfg(target_os = "linux")]
    if let Some(ext) = path.extension().and_then(|e| e.to_str())
        && matches!(asset_kind(&ext.to_ascii_lowercase()), "video" | "audio")
        && let Some(url) = crate::embed::file_url(path)
    {
        return url;
    }
    // Unix paths start with `/`; the asset protocol drops one leading slash.
    let path = path.to_string_lossy().replace('\\', "/");
    format!("{}{}", asset_protocol_base(), encode_url_path(&path))
}

impl Document {
    fn with_deck(sessions_root: &Path, id: String, deck: Deck, path: Option<PathBuf>) -> anyhow::Result<Self> {
        let work_dir = sessions_root.join(&id);
        fs::create_dir_all(work_dir.join("assets")).context("Cannot create the session folder")?;
        Ok(Document {
            id,
            saved: deck.clone(),
            deck,
            path,
            work_dir,
            history: History::default(),
            rendered: HashMap::new(),
            view_revision: 0,
            last_recovery: 0,
            needs_save: false,
            versions: Vec::new(),
            versions_lost: 0,
            versions_dirty: false,
            cites: Default::default(),
        })
    }

    pub fn new(sessions_root: &Path, mut deck: Deck) -> anyhow::Result<Self> {
        deck.normalize();
        crate::sanitize::deck(&mut deck);
        Self::with_deck(sessions_root, uuid::Uuid::new_v4().to_string(), deck, None)
    }

    /// A foreign import has no native path or history, but must prompt to save.
    pub fn from_import(sessions_root: &Path, deck: Deck) -> anyhow::Result<Self> {
        let mut doc = Self::new(sessions_root, deck)?;
        doc.needs_save = true;
        Ok(doc)
    }

    pub fn open(sessions_root: &Path, path: &Path) -> anyhow::Result<Self> {
        let id = uuid::Uuid::new_v4().to_string();
        let session = sessions_root.join(&id);
        let opened = match package::read_with_history(path, &session.join("assets"), Some(&session)) {
            Ok(d) => d,
            Err(e) => {
                let _ = fs::remove_dir_all(&session);
                return Err(e);
            }
        };
        let mut doc = Self::with_deck(sessions_root, id, opened.deck, Some(path.to_path_buf()))?;
        doc.versions = opened.history;
        doc.versions_lost = opened.lost;
        Ok(doc)
    }

    /// Restores a crashed session, reusing its working directory.
    pub fn recover(sessions_root: &Path, session_id: &str) -> anyhow::Result<Self> {
        if !session_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            anyhow::bail!("invalid session");
        }
        let dir = sessions_root.join(session_id);
        let rec: RecoveryFile = serde_json::from_slice(&fs::read(dir.join(RECOVERY_FILE))?)?;
        let mut deck = rec.deck;
        deck.normalize();
        crate::sanitize::deck(&mut deck);
        let mut doc = Self::with_deck(sessions_root, session_id.to_string(), deck, rec.path.clone())?;
        doc.needs_save = true;
        doc.versions = versions::load(&dir);
        Ok(doc)
    }

    /// Treats the current deck as the unmodified starting point (used right
    /// after creating a document).
    pub fn reset_baseline(&mut self) {
        self.saved = self.deck.clone();
    }

    pub fn assets_dir(&self) -> PathBuf {
        self.work_dir.join("assets")
    }

    /// Rejects work requested for a document that has since been replaced.
    pub fn ensure_id(&self, expected: &str) -> anyhow::Result<()> {
        if self.id != expected {
            anyhow::bail!("The presentation changed while the operation was running.");
        }
        Ok(())
    }

    pub fn is_dirty(&self) -> bool {
        self.needs_save || self.versions_dirty || self.deck != self.saved
    }

    pub fn file_name(&self) -> String {
        match &self.path {
            Some(p) => p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            None => {
                let t = self.deck.title.trim();
                if t.is_empty() { "Untitled".into() } else { t.to_string() }
            }
        }
    }

    pub fn asset_url(&self, name: &str) -> String {
        file_url(&self.assets_dir().join(name))
    }

    /// Every slide and every layout as the editor shows it, and what the
    /// deck cites.
    fn render_all(&self) -> (HashMap<String, SlideRender>, crate::citations::CiteSummary) {
        let assets = self.assets_dir();
        let url = move |name: &str| file_url(&assets.join(name));
        let ctx = Ctx {
            mode: Mode::Editor,
            asset_url: &url,
            youtube_host: None,
            cache: Default::default(),
        };
        let slides = self
            .deck
            .pages()
            .map(|s| (s.id.clone(), render::slide_for_editor(&self.deck, s, &ctx)))
            .collect();
        (slides, ctx.cites(&self.deck).summary())
    }

    /// Builds the view for the UI. With `full`, every slide is included;
    /// otherwise only slides whose rendering changed since the last view.
    pub fn view(&mut self, full: bool, outcome: Option<OpOutcome>) -> DocView {
        self.view_revision += 1;
        let (all, cites) = self.render_all();
        self.cites = cites;
        let slides = if full {
            all.clone()
        } else {
            all.iter()
                .filter(|(id, r)| self.rendered.get(*id) != Some(*r))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        self.rendered = all;
        DocView {
            doc_id: self.id.clone(),
            revision: self.view_revision,
            deck: self.deck.clone(),
            slides,
            full,
            dirty: self.is_dirty(),
            path: self.path.as_ref().map(|p| p.to_string_lossy().to_string()),
            file_name: self.file_name(),
            can_undo: self.history.undo_label().is_some(),
            can_redo: self.history.redo_label().is_some(),
            undo_label: self.history.undo_label().map(str::to_string),
            redo_label: self.history.redo_label().map(str::to_string),
            outcome,
            theme_href: self.deck.theme_href().unwrap_or(""),
            cites: self.cites.clone(),
            versions: self.versions.clone(),
            versions_lost: self.versions_lost,
            custom_css: render::custom_css(&self.deck),
            deck_css: {
                let assets = self.assets_dir();
                let url = move |name: &str| file_url(&assets.join(name));
                render::theme_css(
                    &self.deck,
                    &Ctx {
                        mode: Mode::Editor,
                        asset_url: &url,
                        youtube_host: None,
                        cache: Default::default(),
                    },
                )
            },
        }
    }

    pub fn apply(&mut self, op: Op, coalesce: Option<&str>) -> anyhow::Result<OpOutcome> {
        let before = self.deck.clone();
        let out = ops::apply(&mut self.deck, op)?;
        if self.deck != before {
            self.history.record(before, &self.deck, &out, coalesce);
            let _ = self.maybe_write_recovery(false);
        }
        Ok(out)
    }

    /// Applies a change that is not an editing step of its own (e.g. caching a
    /// diagram rendering, the measured height of a text box): no undo entry,
    /// redo history kept. Such derived data leaves a saved document saved.
    pub fn apply_untracked(&mut self, op: Op) -> anyhow::Result<OpOutcome> {
        let clean = !self.is_dirty();
        let out = ops::apply_derived(&mut self.deck, op)?;
        if clean {
            self.saved = self.deck.clone();
        }
        let _ = self.maybe_write_recovery(false);
        Ok(out)
    }

    pub fn undo(&mut self) -> Option<OpOutcome> {
        let out = self.history.undo(&mut self.deck);
        let _ = self.maybe_write_recovery(false);
        out
    }

    pub fn redo(&mut self) -> Option<OpOutcome> {
        let out = self.history.redo(&mut self.deck);
        let _ = self.maybe_write_recovery(false);
        out
    }

    pub fn save(&mut self, path: &Path) -> anyhow::Result<()> {
        package::write_with_history(path, &self.deck, &self.assets_dir(), Some((&self.work_dir, &self.versions)))?;
        self.path = Some(path.to_path_buf());
        self.saved = self.deck.clone();
        self.needs_save = false;
        self.versions_dirty = false;
        self.versions_lost = 0;
        self.history.seal();
        let _ = fs::remove_file(self.work_dir.join(RECOVERY_FILE));
        Ok(())
    }

    /// Persists a recovery snapshot (throttled unless `force`). Edits call it
    /// in passing and leave failures to the next try; checkpoints and updates
    /// rely on the snapshot, so they check the result.
    pub fn maybe_write_recovery(&mut self, force: bool) -> anyhow::Result<()> {
        if !self.is_dirty() {
            let _ = fs::remove_file(self.work_dir.join(RECOVERY_FILE));
            return Ok(());
        }
        let now = now_ms();
        if !force && now.saturating_sub(self.last_recovery) < RECOVERY_INTERVAL_MS {
            return Ok(());
        }
        let rec = RecoveryFile {
            path: self.path.clone(),
            saved_at: now,
            deck: self.deck.clone(),
        };
        crate::util::write_atomic(&self.work_dir.join(RECOVERY_FILE), &serde_json::to_vec(&rec)?, false)
            .context("Cannot keep a copy of the unsaved changes")?;
        self.last_recovery = now;
        Ok(())
    }

    // -- version history ----------------------------------------------------

    fn versions_changed(&mut self) {
        self.versions_dirty = true;
        let _ = self.maybe_write_recovery(true);
    }

    /// Keeps the deck as it is now as a named version. It reaches the file
    /// with the next save.
    pub fn save_version(&mut self, name: &str) -> anyhow::Result<()> {
        versions::create(&self.work_dir, &mut self.versions, &self.deck, name, false)?;
        self.versions_changed();
        Ok(())
    }

    pub fn rename_version(&mut self, id: &str, name: &str) -> anyhow::Result<()> {
        versions::rename(&self.work_dir, &mut self.versions, id, name)?;
        self.versions_changed();
        Ok(())
    }

    /// Deletes versions; with no ids, the whole history.
    pub fn delete_versions(&mut self, ids: &[String]) -> anyhow::Result<()> {
        versions::delete(&self.work_dir, &mut self.versions, ids)?;
        self.versions_changed();
        Ok(())
    }

    pub fn version_deck(&self, id: &str) -> anyhow::Result<Deck> {
        versions::read(&self.work_dir, &self.versions, id)
    }

    /// Makes a version the current deck. What it replaces is kept as a
    /// version of its own first, and the restore is one undo step.
    pub fn restore_version(&mut self, id: &str) -> anyhow::Result<OpOutcome> {
        let deck = self.version_deck(id)?;
        let name = self.versions.iter().find(|v| v.id == id).map(|v| v.name.clone()).unwrap_or_default();
        if versions::create(&self.work_dir, &mut self.versions, &self.deck, &name, true)?.is_some() {
            self.versions_changed();
        }
        self.apply(
            Op::ReplaceDeck {
                deck: Box::new(deck),
                label: Some(ops::RESTORE_VERSION.into()),
            },
            None,
        )
    }

    /// Removes the working directory. Called when the document is closed.
    pub fn dispose(self) {
        let _ = fs::remove_dir_all(&self.work_dir);
    }

    // -- assets -------------------------------------------------------------

    pub fn import_file(&self, src: &Path) -> anyhow::Result<AssetInfo> {
        let dir = self.assets_dir();
        Ok(asset_info(&dir, store_asset_file(&dir, src)?))
    }

    pub fn import_bytes(&self, bytes: &[u8], ext: &str) -> anyhow::Result<AssetInfo> {
        let dir = self.assets_dir();
        Ok(asset_info(&dir, store_asset(&dir, bytes, ext)?))
    }
}

/// Describes a stored asset: its extension gives the kind, and images are
/// measured.
pub fn asset_info(dir: &Path, name: String) -> AssetInfo {
    let path = dir.join(&name);
    let kind = asset_kind(name.rsplit('.').next().unwrap_or(""));
    let (width, height) = if kind == "image" {
        imagesize::size(&path).map(|s| (s.width as u32, s.height as u32)).unwrap_or((0, 0))
    } else {
        (0, 0)
    };
    AssetInfo {
        url: file_url(&path),
        name,
        kind: kind.into(),
        width,
        height,
    }
}

fn asset_name(hash: &[u8], ext: &str, head: &[u8]) -> String {
    let ext: String = ext
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    let ext = if ext.is_empty() { sniff_extension(head).to_string() } else { ext };
    format!("{}.{}", &hex::encode(hash)[..20], ext)
}

/// Moves a complete temporary file to its content-hash name. Content-hash
/// names make this idempotent: when another writer got there first, its
/// file has the same bytes.
fn publish_asset(tmp: &Path, dest: &Path) -> anyhow::Result<()> {
    if dest.exists() {
        let _ = fs::remove_file(tmp);
        return Ok(());
    }
    if let Err(e) = fs::rename(tmp, dest) {
        let _ = fs::remove_file(tmp);
        if !dest.exists() {
            return Err(e.into());
        }
    }
    Ok(())
}

/// Stores bytes in an assets folder under a content-hash name (deduplicated)
/// and returns that name. The folder must exist: it is gone only when its
/// presentation was closed, and then nothing should be stored there.
pub fn store_asset(dir: &Path, bytes: &[u8], ext: &str) -> anyhow::Result<String> {
    if bytes.is_empty() {
        anyhow::bail!("The file is empty");
    }
    let name = asset_name(&Sha256::digest(bytes), ext, bytes);
    let dest = dir.join(&name);
    if !dest.exists() {
        // Each writer has its own temporary file (fonts are downloaded in parallel).
        let tmp = crate::util::temp_path(&dest);
        let mut f = crate::util::create_new(&tmp, false)?;
        if let Err(e) = f.write_all(bytes) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        drop(f);
        publish_asset(&tmp, &dest)?;
    }
    Ok(name)
}

/// Copies a file into an assets folder like `store_asset`, a piece at a time
/// (videos can be larger than memory allows).
pub fn store_asset_file(dir: &Path, src: &Path) -> anyhow::Result<String> {
    let mut input = fs::File::open(src).with_context(|| format!("Cannot read {}", src.display()))?;
    let ext = src.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = crate::util::temp_path(&dir.join("import"));
    let mut out = std::io::BufWriter::new(crate::util::create_new(&tmp, false)?);
    let copied = (|| -> anyhow::Result<String> {
        let mut hasher = Sha256::new();
        let mut head = Vec::new();
        let mut buf = vec![0u8; 1 << 16];
        let mut total = 0u64;
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if head.len() < 64 {
                head.extend_from_slice(&buf[..n.min(64)]);
            }
            hasher.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            total += n as u64;
        }
        out.flush()?;
        if total == 0 {
            anyhow::bail!("The file is empty");
        }
        Ok(asset_name(&hasher.finalize(), &ext, &head))
    })();
    drop(out);
    let name = match copied {
        Ok(name) => name,
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    };
    publish_asset(&tmp, &dir.join(&name))?;
    Ok(name)
}

pub fn asset_kind(ext: &str) -> &'static str {
    match ext {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif" | "bmp" | "ico" => "image",
        "mp4" | "webm" | "ogv" | "mov" | "m4v" | "mkv" => "video",
        "mp3" | "wav" | "ogg" | "oga" | "m4a" | "flac" | "aac" => "audio",
        _ => "other",
    }
}

fn sniff_extension(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, 0xFF, ..] => "jpg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => "mp4",
        [0x1A, 0x45, 0xDF, 0xA3, ..] => "webm",
        _ if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") => "svg",
        _ => "bin",
    }
}

/// Lists sessions left behind by a crash that have unsaved work.
pub fn list_recoverable(sessions_root: &Path) -> Vec<RecoveryInfo> {
    let Ok(entries) = fs::read_dir(sessions_root) else { return vec![] };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let file = dir.join(RECOVERY_FILE);
        let Some(id) = dir.file_name().map(|n| n.to_string_lossy().to_string()) else {
            continue;
        };
        let bytes = match fs::read(&file) {
            Ok(b) => b,
            // Nothing to recover: clean up.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let _ = fs::remove_dir_all(&dir);
                continue;
            }
            // Perhaps readable next time.
            Err(_) => continue,
        };
        match serde_json::from_slice::<RecoveryFile>(&bytes) {
            Ok(rec) => out.push(RecoveryInfo {
                session_id: id,
                title: rec.deck.title.clone(),
                path: rec.path.map(|p| p.to_string_lossy().to_string()),
                saved_at: rec.saved_at,
                slides: rec.deck.slides.len(),
            }),
            // A snapshot this version can't read (damaged, or from a newer
            // Cadenza) is kept with its media for a while, in case a newer
            // version or a person can still use it.
            Err(_) => {
                let age = fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                if age.is_some_and(|a| a > KEEP_UNREADABLE) {
                    let _ = fs::remove_dir_all(&dir);
                }
            }
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.saved_at));
    out
}

pub fn discard_recovery(sessions_root: &Path, session_id: &str) {
    if session_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !session_id.is_empty() {
        let _ = fs::remove_dir_all(sessions_root.join(session_id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use serde_json::json;

    fn new_doc(root: &Path) -> Document {
        Document::new(root, crate::layouts::starter_deck("black", 1280, 720)).unwrap()
    }

    #[test]
    fn view_sends_only_changed_slides() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = new_doc(dir.path());
        doc.apply(
            Op::AddSlide {
                after: None,
                layout: "blank".into(),
            },
            None,
        )
        .unwrap();
        let full = doc.view(true, None);
        assert_eq!(full.slides.len(), 2);
        let sid = doc.deck.slides[0].id.clone();
        let eid = doc.deck.slides[0].elements[0].id.clone();
        doc.apply(
            Op::UpdateElements {
                slide: sid.clone(),
                updates: vec![ops::ElementPatch {
                    id: eid,
                    patch: json!({"x": 5}),
                }],
            },
            None,
        )
        .unwrap();
        let v = doc.view(false, None);
        assert_eq!(v.slides.keys().collect::<Vec<_>>(), vec![&sid]);
        assert!(v.dirty && v.can_undo);
    }

    #[test]
    fn dirty_tracks_saved_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = new_doc(dir.path());
        assert!(!doc.is_dirty());
        doc.apply(
            Op::UpdateDeck {
                patch: json!({"title": "Hello"}),
            },
            None,
        )
        .unwrap();
        assert!(doc.is_dirty());
        doc.undo();
        assert!(!doc.is_dirty());
        doc.redo();
        let file = dir.path().join("x.cadenza");
        doc.save(&file).unwrap();
        assert!(!doc.is_dirty());
        let reopened = Document::open(dir.path(), &file).unwrap();
        assert_eq!(reopened.deck.title, "Hello");
    }

    #[test]
    fn derived_changes_leave_a_saved_document_saved() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = new_doc(dir.path());
        let sid = doc.deck.slides[0].id.clone();
        let eid = doc.deck.slides[0].elements[0].id.clone();
        let measured = |h: f64| Op::UpdateElements {
            slide: sid.clone(),
            updates: vec![ops::ElementPatch {
                id: eid.clone(),
                patch: json!({ "h": h }),
            }],
        };
        doc.apply_untracked(measured(41.0)).unwrap();
        assert!(!doc.is_dirty() && !doc.view(false, None).can_undo);
        doc.apply(
            Op::UpdateDeck {
                patch: json!({"title": "Hello"}),
            },
            None,
        )
        .unwrap();
        doc.apply_untracked(measured(42.0)).unwrap();
        assert!(doc.is_dirty(), "unsaved edits stay unsaved");
    }

    #[test]
    fn assets_are_deduplicated_and_measured() {
        let dir = tempfile::tempdir().unwrap();
        let doc = new_doc(dir.path());
        // 1x1 transparent PNG
        let png = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=",
        )
        .unwrap();
        let a = doc.import_bytes(&png, "").unwrap();
        let b = doc.import_bytes(&png, "png").unwrap();
        assert_eq!(a.name, b.name);
        assert!(a.name.ends_with(".png"));
        assert_eq!((a.width, a.height), (1, 1));
        assert_eq!(a.kind, "image");
    }

    #[test]
    fn concurrent_identical_assets_are_stored_once() {
        let dir = tempfile::tempdir().unwrap();
        let writers: Vec<_> = (0..32)
            .map(|_| {
                let dir = dir.path().to_path_buf();
                std::thread::spawn(move || store_asset(&dir, b"the same font", "woff2"))
            })
            .collect();
        let names: Vec<String> = writers.into_iter().map(|w| w.join().unwrap().unwrap()).collect();
        assert!(names.windows(2).all(|w| w[0] == w[1]));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "one file, no temporary leftovers");
    }

    #[test]
    fn files_are_copied_into_assets_by_content() {
        let dir = tempfile::tempdir().unwrap();
        let doc = new_doc(dir.path());
        let src = dir.path().join("clip.MP4");
        let bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(&src, &bytes).unwrap();
        let a = doc.import_file(&src).unwrap();
        assert_eq!(a.name, store_asset(&doc.assets_dir(), &bytes, "mp4").unwrap());
        assert_eq!((a.kind.as_str(), fs::read(doc.assets_dir().join(&a.name)).unwrap()), ("video", bytes));
        fs::write(&src, b"").unwrap();
        assert!(doc.import_file(&src).is_err());
        // A closed presentation's folder is not brought back.
        let assets = doc.assets_dir();
        doc.dispose();
        assert!(store_asset(&assets, b"late", "png").is_err());
        assert!(!assets.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "only the source file is left");
    }

    #[test]
    fn crashed_sessions_can_be_recovered() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = new_doc(dir.path());
        doc.apply(
            Op::UpdateDeck {
                patch: json!({"title": "Unsaved work"}),
            },
            None,
        )
        .unwrap();
        doc.maybe_write_recovery(true).unwrap();
        let id = doc.id.clone();
        drop(doc); // simulated crash: no dispose()
        let list = list_recoverable(dir.path());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "Unsaved work");
        let rec = Document::recover(dir.path(), &id).unwrap();
        assert!(rec.is_dirty());
        assert_eq!(rec.deck.title, "Unsaved work");
        rec.dispose();
        assert!(list_recoverable(dir.path()).is_empty());
    }

    #[test]
    fn unreadable_snapshots_are_kept_not_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let doc = new_doc(dir.path());
        fs::write(doc.assets_dir().join("photo.png"), b"png").unwrap();
        fs::write(doc.work_dir.join(RECOVERY_FILE), b"{\"deck\": {\"slides\": [").unwrap();
        assert!(list_recoverable(dir.path()).is_empty());
        assert!(doc.assets_dir().join("photo.png").exists());
        // A session without any snapshot has nothing to recover.
        fs::remove_file(doc.work_dir.join(RECOVERY_FILE)).unwrap();
        list_recoverable(dir.path());
        assert!(!doc.work_dir.exists());
    }

    #[test]
    fn failed_snapshots_are_reported_and_retried() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = new_doc(dir.path());
        // The folder is gone (or the disk full): snapshots can't be written,
        // and editing goes on.
        fs::remove_dir_all(&doc.work_dir).unwrap();
        doc.apply(
            Op::UpdateDeck {
                patch: json!({"title": "Unsaved"}),
            },
            None,
        )
        .unwrap();
        assert!(doc.maybe_write_recovery(true).is_err());
        fs::create_dir_all(doc.assets_dir()).unwrap();
        // Failed attempts don't count as a recent snapshot.
        doc.maybe_write_recovery(false).unwrap();
        assert_eq!(list_recoverable(dir.path())[0].title, "Unsaved");
    }

    #[test]
    fn clean_sessions_are_not_offered() {
        let dir = tempfile::tempdir().unwrap();
        let _doc = new_doc(dir.path());
        assert!(list_recoverable(dir.path()).is_empty());
        let _ = Content::default();
    }

    #[test]
    fn opened_and_recovered_documents_sanitize_all_rich_text() {
        let dir = tempfile::tempdir().unwrap();
        let markup = "<p><em>Keep</em> $x$<img src=x onerror=alert(1)><script>alert(1)</script></p>";
        let deck: Deck = serde_json::from_value(json!({"slides": [{"elements": [
            {"content": {"kind": "text", "html": markup}},
            {"content": {"kind": "shape", "text": {"html": markup}}},
            {"content": {"kind": "table", "rows": [[markup]]}}
        ]}]}))
        .unwrap();
        let path = dir.path().join("untrusted.cadenza");
        package::write(&path, &deck, dir.path()).unwrap();
        let opened = Document::open(dir.path(), &path).unwrap();
        assert!(!opened.is_dirty());
        let mut recovery = new_doc(dir.path());
        recovery.deck = deck;
        recovery.maybe_write_recovery(true).unwrap();
        let recovered = Document::recover(dir.path(), &recovery.id).unwrap();
        assert!(recovered.is_dirty());
        for mut doc in [opened, recovered] {
            for el in &doc.deck.slides[0].elements {
                let html = match &el.content {
                    Content::Table(t) => &t.rows[0][0],
                    _ => &el.content.text().unwrap().html,
                };
                assert_eq!(html, "<p><em>Keep</em> $x$</p>");
            }
            let view = doc.view(true, None);
            let html = &view.slides.values().next().unwrap().html;
            assert!(!html.contains("onerror") && !html.contains("<script"));
            assert!(html.contains("cz-math-inline"));
        }
    }

    #[test]
    fn missing_media_does_not_overwrite_saved_file_or_clear_dirty_state() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = new_doc(dir.path());
        let file = dir.path().join("saved.cadenza");
        doc.save(&file).unwrap();
        let previous = fs::read(&file).unwrap();
        doc.apply(
            Op::AddElement {
                slide: doc.deck.slides[0].id.clone(),
                kind: "image".into(),
                variant: String::new(),
                props: Some(json!({"content": {"src": "missing.png"}})),
            },
            None,
        )
        .unwrap();
        let failure = doc.save(&file).unwrap_err();
        let missing = failure.downcast_ref::<package::MissingMedia>().unwrap();
        assert_eq!((missing.slides.as_slice(), missing.fonts.len()), (&[1][..], 0));
        assert!(failure.to_string().contains("slides: 1."));
        // The message is built from translated templates.
        assert_eq!(missing.message(&|_| "<{slides}>".to_string()), "<1>");
        assert!(doc.is_dirty());
        assert_eq!(fs::read(&file).unwrap(), previous);
        assert!(
            !fs::read_dir(dir.path())
                .unwrap()
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "tmp"))
        );
    }

    #[test]
    fn links_that_are_not_asset_names_do_not_block_saving() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = new_doc(dir.path());
        let slide = doc.deck.slides[0].id.clone();
        for src in ["youtu.be/dQw4w9WgXcQ", "www.youtube.com/watch?v=dQw4w9WgXcQ", "vimeo.com/76979871"] {
            let props = Some(json!({"content": {"src": src}}));
            doc.apply(
                Op::AddElement {
                    slide: slide.clone(),
                    kind: "video".into(),
                    variant: String::new(),
                    props,
                },
                None,
            )
            .unwrap();
        }
        doc.save(&dir.path().join("links.cadenza")).unwrap();
        assert!(!doc.is_dirty());
    }

    #[test]
    fn replacing_missing_background_media_allows_saving_and_undo_restores_the_warning() {
        let dir = tempfile::tempdir().unwrap();
        for kind in ["image", "video"] {
            let mut doc = new_doc(dir.path());
            let id = doc.deck.slides[0].id.clone();
            doc.apply(
                Op::UpdateSlides {
                    ids: vec![id.clone()],
                    patch: json!({"background": {"kind": kind, "image": "missing.png", "video": "missing.mp4"}}),
                },
                None,
            )
            .unwrap();
            let path = dir.path().join(format!("{kind}.cadenza"));
            assert!(doc.save(&path).is_err());
            doc.apply(
                Op::UpdateSlides {
                    ids: vec![id],
                    patch: json!({"background": {"kind": "color", "color": "#ffffff"}}),
                },
                None,
            )
            .unwrap();
            doc.save(&path).unwrap();
            let reopened = Document::open(dir.path(), &path).unwrap();
            assert_eq!(reopened.deck.slides[0].background.kind, "color");
            assert!(reopened.deck.referenced_assets().is_empty());
            doc.undo();
            assert!(doc.save(&path).is_err());
        }
    }

    #[test]
    fn views_are_ordered_even_when_the_deck_does_not_change() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = new_doc(dir.path());
        let first = doc.view(true, None);
        let second = doc.view(false, None);
        doc.save(&dir.path().join("saved.cadenza")).unwrap();
        let saved = doc.view(false, None);
        assert!(first.revision < second.revision && second.revision < saved.revision);
        assert_eq!(first.deck, second.deck);
        assert!(second.slides.is_empty());
    }

    #[test]
    fn saving_preserves_available_inactive_backgrounds() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = new_doc(dir.path());
        for name in ["photo.png", "clip.mp4"] {
            fs::write(doc.assets_dir().join(name), name.as_bytes()).unwrap();
        }
        doc.apply(
            Op::UpdateSlides {
                ids: vec![doc.deck.slides[0].id.clone()],
                patch: json!({"background": {"kind": "color", "image": "photo.png", "video": "clip.mp4"}}),
            },
            None,
        )
        .unwrap();
        let path = dir.path().join("backgrounds.cadenza");
        doc.save(&path).unwrap();
        doc.dispose();
        let mut reopened = Document::open(dir.path(), &path).unwrap();
        for (kind, name) in [("image", "photo.png"), ("video", "clip.mp4")] {
            assert_eq!(fs::read(reopened.assets_dir().join(name)).unwrap(), name.as_bytes());
            reopened
                .apply(
                    Op::UpdateSlides {
                        ids: vec![reopened.deck.slides[0].id.clone()],
                        patch: json!({"background": {"kind": kind}}),
                    },
                    None,
                )
                .unwrap();
            reopened.save(&path).unwrap();
        }
    }
}
