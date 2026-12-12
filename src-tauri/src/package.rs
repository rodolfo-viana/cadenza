//! The `.cadenza` file format.
//!
//! A `.cadenza` file is a ZIP archive:
//!
//! ```text
//! deck.json        the Deck model (pretty-printed JSON)
//! meta.json        application/version info
//! assets/<name>    images, videos and other media, named by content hash
//! versions/…       the version history, if any (see `versions`)
//! ```
//!
//! Saving is atomic: the archive is written to a temporary file next to the
//! target and renamed over it only once complete. Where a filesystem refuses
//! that rename, the old file is moved aside first and put back if the new
//! one can't take its place.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::model::{Deck, FORMAT_VERSION, Slide};
use crate::util::{is_valid_asset_name, now_ms};
use crate::versions::{self, VersionInfo};

pub const EXTENSION: &str = "cadenza";
const MAX_DECK_JSON: u64 = 64 * 1024 * 1024;

/// Reads a package, extracting its assets into `assets_dir`.
pub fn read(path: &Path, assets_dir: &Path) -> anyhow::Result<Deck> {
    Ok(read_with_history(path, assets_dir, None)?.deck)
}

/// A package as read, with its version history.
pub struct Opened {
    pub deck: Deck,
    pub history: Vec<VersionInfo>,
    /// Versions the file lists that could not be read (damaged, missing or
    /// beyond the limits): they are in no history, and the next save writes
    /// the file without them. Whoever opens the file is told.
    pub lost: usize,
}

/// The version history of a package, its decks extracted into `session`,
/// and how many versions could not be read. A history that cannot be read
/// is left out: the presentation opens anyway.
fn read_history<R: Read + io::Seek>(zip: &mut ZipArchive<R>, session: &Path) -> (Vec<VersionInfo>, usize) {
    const MAX_INDEX: u64 = 4 * 1024 * 1024;
    let index = (|| -> Option<Vec<u8>> {
        let entry = zip.by_name(&format!("{}/{}", versions::DIR, versions::INDEX)).ok()?;
        if entry.size() > MAX_INDEX {
            return None;
        }
        let mut bytes = Vec::new();
        entry.take(MAX_INDEX).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    })();
    let list = index.map(|bytes| versions::parse_index(&bytes)).unwrap_or_default();
    if list.is_empty() {
        return (Vec::new(), 0);
    }
    if fs::create_dir_all(session.join(versions::DIR)).is_err() {
        return (Vec::new(), list.len());
    }
    let listed = list.len();
    let mut kept = Vec::new();
    // What the history may take of the disk, whatever the file says: a few
    // kilobytes of archive can hold gigabytes of blank JSON.
    let mut total = 0u64;
    for mut version in list {
        let dest = versions::file(session, &version.id);
        let extracted = (|| -> anyhow::Result<u64> {
            let mut entry = zip.by_name(&format!("{}/{}.json", versions::DIR, version.id))?;
            let size = entry.size();
            anyhow::ensure!(size <= versions::MAX_BYTES && total + size <= versions::MAX_TOTAL, "too large");
            let mut out = BufWriter::new(File::create(&dest)?);
            anyhow::ensure!(io::copy(&mut (&mut entry).take(size), &mut out)? == size, "damaged");
            out.flush()?;
            Ok(size)
        })();
        match extracted {
            Ok(size) => {
                total += size;
                version.bytes = size;
                kept.push(version);
            }
            Err(_) => {
                let _ = fs::remove_file(&dest);
            }
        }
    }
    let _ = versions::write_index(session, &kept);
    let lost = listed - kept.len();
    (kept, lost)
}

/// Reads a package like [`read`] and, when `session` is given, also its
/// version history (see `versions`), kept in that folder.
pub fn read_with_history(path: &Path, assets_dir: &Path, session: Option<&Path>) -> anyhow::Result<Opened> {
    let file = File::open(path).with_context(|| format!("Cannot open {}", path.display()))?;
    let mut zip = ZipArchive::new(BufReader::new(file)).context("This file is not a Cadenza presentation")?;
    let mut deck: Deck = {
        let entry = zip.by_name("deck.json").context("The presentation is missing deck.json")?;
        if entry.size() > MAX_DECK_JSON {
            bail!("deck.json is unreasonably large");
        }
        let mut json = String::new();
        entry.take(MAX_DECK_JSON).read_to_string(&mut json)?;
        let value: serde_json::Value = serde_json::from_str(&json).context("deck.json is corrupted")?;
        migrate(value)?
    };
    fs::create_dir_all(assets_dir)?;
    let (history, lost) = session.map(|session| read_history(&mut zip, session)).unwrap_or_default();
    // Only the media the deck and its versions use: anything else in the
    // archive would take disk space (and time) for nothing.
    let mut wanted = deck.retained_assets();
    wanted.extend(versions::assets(&history));
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.to_string();
        let Some(asset) = name.strip_prefix("assets/") else { continue };
        if !is_valid_asset_name(asset) || !wanted.contains(asset) {
            continue;
        }
        let dest = assets_dir.join(asset);
        if dest.exists() {
            continue;
        }
        // No more than the archive says the file holds.
        let size = entry.size();
        let tmp = assets_dir.join(format!(".{asset}.part"));
        {
            let mut out = BufWriter::new(File::create(&tmp)?);
            if io::copy(&mut (&mut entry).take(size), &mut out)? != size {
                bail!("The presentation file is damaged");
            }
            out.flush()?;
        }
        fs::rename(&tmp, &dest)?;
    }
    deck.normalize();
    crate::sanitize::deck(&mut deck);
    Ok(Opened { deck, history, lost })
}

/// Upgrades older documents. Version 1 is the first format.
pub(crate) fn migrate(value: serde_json::Value) -> anyhow::Result<Deck> {
    let version = value.get("formatVersion").and_then(|v| v.as_u64()).unwrap_or(1) as u32;
    if version > FORMAT_VERSION {
        bail!("This presentation was created by a newer version of Cadenza (format {version}). Please update Cadenza.");
    }
    Ok(serde_json::from_value(value)?)
}

/// Media the deck uses that is missing from its assets folder. Saving and
/// exporting refuse rather than write a file that silently lacks it.
#[derive(Debug, PartialEq)]
pub struct MissingMedia {
    /// 1-based numbers of the slides that use missing media.
    pub slides: Vec<usize>,
    /// Embedded fonts whose files are missing.
    pub fonts: Vec<String>,
    /// Names of layouts no slide uses that use missing media.
    pub layouts: Vec<String>,
    /// Found by an export rather than a save; the message says so.
    pub export: bool,
}

impl MissingMedia {
    pub(crate) fn find(deck: &Deck, assets_dir: &Path) -> Option<Self> {
        let missing = |name: &str| !assets_dir.join(name).is_file();
        let lacks = |s: &Slide| s.asset_refs().into_iter().any(missing);
        // A slide shows the media of its layout and of the master: their
        // background and what they share. What a placeholder holds is seen
        // on the layout only.
        let shared = |l: &Slide| {
            l.background.asset_ref().is_some_and(missing)
                || l.elements
                    .iter()
                    .filter(|e| !e.placeholder)
                    .flat_map(crate::model::Element::asset_refs)
                    .any(missing)
        };
        let broken: Vec<&str> = deck.layouts.iter().filter(|l| shared(l)).map(|l| l.id.as_str()).collect();
        let shows = |s: &Slide, layout: &str| {
            crate::masters::layout_of(deck, s).is_some_and(|l| l.id == layout || (l.layout == layout && layout == crate::masters::MASTER))
        };
        let slides: Vec<usize> = deck
            .slides
            .iter()
            .enumerate()
            .filter(|(_, s)| lacks(s) || broken.iter().any(|layout| shows(s, layout)))
            .map(|(i, _)| i + 1)
            .collect();
        // Layouts whose missing media no slide points at.
        let layouts: Vec<String> = deck
            .layouts
            .iter()
            .filter(|l| lacks(l) && !(shared(l) && deck.slides.iter().any(|s| shows(s, &l.id))))
            .map(|l| l.name.clone())
            .collect();
        let fonts: Vec<String> = deck
            .web_fonts
            .iter()
            .filter(|f| f.asset_refs().iter().any(|n| missing(n)))
            .map(|f| f.family.clone())
            .collect();
        (!slides.is_empty() || !fonts.is_empty() || !layouts.is_empty()).then_some(Self {
            slides,
            fonts,
            layouts,
            export: false,
        })
    }

    /// What stops an export: media the slides show and fonts. Media that
    /// only a layout holds is in no export.
    pub(crate) fn for_export(deck: &Deck, assets_dir: &Path) -> Option<Self> {
        Self::find(deck, assets_dir)
            .filter(|m| !m.slides.is_empty() || !m.fonts.is_empty())
            .map(|m| Self {
                layouts: Vec::new(),
                export: true,
                ..m
            })
    }

    /// The explanation shown to the user, translated with `text`.
    pub fn message(&self, text: &dyn Fn(&str) -> String) -> String {
        let mut parts = Vec::new();
        if !self.slides.is_empty() {
            let list = self.slides.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
            let template = if self.export {
                crate::tr(
                    &text,
                    "Cannot export: media is missing on these slides: {slides}. Replace or delete it, then export again.",
                )
            } else {
                crate::tr(
                    &text,
                    "Cannot save: media is missing on these slides: {slides}. Replace or delete it, then save again.",
                )
            };
            parts.push(template.replace("{slides}", &list));
        }
        // Layouts no slide uses are in no export: only saving needs them.
        if !self.layouts.is_empty() && !self.export {
            let template = crate::tr(
                &text,
                "Cannot save: media is missing in these layouts: {layouts}. Replace or delete it, then save again.",
            );
            parts.push(template.replace("{layouts}", &self.layouts.join(", ")));
        }
        if !self.fonts.is_empty() {
            let list = self.fonts.join(", ");
            let template = if self.export {
                crate::tr(
                    &text,
                    "Cannot export: the files of these embedded fonts are missing: {fonts}. Remove them under Document > Typography, then export again.",
                )
            } else {
                crate::tr(
                    &text,
                    "Cannot save: the files of these embedded fonts are missing: {fonts}. Remove them under Document > Typography, then save again.",
                )
            };
            parts.push(template.replace("{fonts}", &list));
        }
        parts.join("\n\n")
    }
}

impl std::fmt::Display for MissingMedia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message(&|s: &str| s.to_string()))
    }
}

impl std::error::Error for MissingMedia {}

/// Writes a package atomically. Only assets referenced by the deck are
/// included, so files never accumulate unused media.
pub fn write(path: &Path, deck: &Deck, assets_dir: &Path) -> anyhow::Result<()> {
    write_with_history(path, deck, assets_dir, None)
}

/// Writes a package like [`write`], with the version history kept in a
/// session folder (see `versions`) and the media its versions use.
pub fn write_with_history(path: &Path, deck: &Deck, assets_dir: &Path, history: Option<(&Path, &[VersionInfo])>) -> anyhow::Result<()> {
    if let Some(missing) = MissingMedia::find(deck, assets_dir) {
        return Err(missing.into());
    }
    // The writer and reader must accept the same size. Check before creating
    // a temporary package, so Save can never replace a readable file with one
    // this version cannot reopen (including embedded original CSV data).
    let json = serde_json::to_vec_pretty(deck)?;
    anyhow::ensure!(
        json.len() as u64 <= MAX_DECK_JSON,
        "Presentation data is too large to save (maximum 64 MB). Reduce large tables or CSV sources."
    );
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "presentation".into());
    let tmp: PathBuf = dir.join(format!(".{file_name}.{}.tmp", now_ms()));
    let result = (|| -> anyhow::Result<()> {
        let file = File::create(&tmp).with_context(|| format!("Cannot write to {}", dir.display()))?;
        let mut zip = ZipWriter::new(BufWriter::new(file));
        let deflate = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).large_file(false);
        let store = SimpleFileOptions::default().compression_method(CompressionMethod::Stored).large_file(true);

        zip.start_file("deck.json", deflate)?;
        zip.write_all(&json)?;

        zip.start_file("meta.json", deflate)?;
        let meta = serde_json::json!({
            "app": "Cadenza",
            "appVersion": env!("CARGO_PKG_VERSION"),
            "formatVersion": FORMAT_VERSION,
            "savedAt": now_ms(),
        });
        zip.write_all(serde_json::to_string_pretty(&meta)?.as_bytes())?;

        // Versions whose deck is still there, with what they use.
        let history: Vec<(&VersionInfo, PathBuf)> = history
            .map(|(session, list)| {
                list.iter()
                    .map(|v| (v, versions::file(session, &v.id)))
                    .filter(|(_, file)| file.is_file())
                    .collect()
            })
            .unwrap_or_default();
        let required = deck.referenced_assets();
        let mut names = deck.retained_assets();
        names.extend(history.iter().flat_map(|(v, _)| v.assets.iter().cloned()));
        for name in names {
            let src = assets_dir.join(&name);
            if !required.contains(&name) && !src.is_file() {
                continue;
            }
            let mut f = File::open(src).with_context(|| format!("Cannot read {name}"))?;
            // Media is already compressed; text-like assets are deflated.
            let compressible = matches!(
                name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str(),
                "svg" | "json" | "txt" | "csv" | "bmp"
            );
            zip.start_file(format!("assets/{name}"), if compressible { deflate } else { store })?;
            io::copy(&mut f, &mut zip)?;
        }
        if !history.is_empty() {
            let index: Vec<&VersionInfo> = history.iter().map(|(v, _)| *v).collect();
            zip.start_file(format!("{}/{}", versions::DIR, versions::INDEX), deflate)?;
            zip.write_all(&serde_json::to_vec_pretty(&index)?)?;
            for (version, file) in &history {
                zip.start_file(format!("{}/{}.json", versions::DIR, version.id), deflate)?;
                io::copy(&mut File::open(file).context("Cannot read the version history")?, &mut zip)?;
            }
        }
        let mut inner = zip.finish()?;
        inner.flush()?;
        inner.get_ref().sync_all()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = replace(&tmp, path, &dir.join(format!(".{file_name}.{}.bak", now_ms()))) {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    // The rename itself is kept through a power cut once the folder is synced.
    #[cfg(unix)]
    let _ = File::open(dir).and_then(|d| d.sync_all());
    Ok(())
}

/// Renames `tmp` over `path`. Some filesystems (sshfs, some network shares)
/// refuse to rename over an existing file: then the old file moves to
/// `backup` first, and back if the new one can't take its place, so a
/// failure never leaves the file's last good version missing. A folder in
/// the way is never moved.
pub(crate) fn replace(tmp: &Path, path: &Path, backup: &Path) -> io::Result<()> {
    let Err(first) = fs::rename(tmp, path) else { return Ok(()) };
    if !path.is_file() || fs::rename(path, backup).is_err() {
        return Err(first);
    }
    match fs::rename(tmp, path) {
        Ok(()) => {
            let _ = fs::remove_file(backup);
            Ok(())
        }
        Err(e) => {
            let _ = fs::rename(backup, path);
            Err(e)
        }
    }
}

/// Lists the assets stored in a package without extracting it.
#[cfg(test)]
fn asset_names(path: &Path) -> anyhow::Result<Vec<String>> {
    let mut zip = ZipArchive::new(BufReader::new(File::open(path)?))?;
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let e = zip.by_index(i)?;
        if let Some(a) = e.name()?.strip_prefix("assets/") {
            out.push(a.to_string());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn oversized_save_preserves_the_last_readable_file_and_leaves_no_temporary_package() {
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("assets");
        fs::create_dir_all(&assets).unwrap();
        let path = dir.path().join("safe.cadenza");
        let mut deck = crate::layouts::starter_deck("black", 1280, 720);
        write(&path, &deck, &assets).unwrap();
        let saved = fs::read(&path).unwrap();
        // Each individual CSV is below its 20 MiB import limit; their combined
        // size exceeds the archive reader's cap, even before parsed chart data.
        for _ in 0..4 {
            deck.slides[0].elements.push(Element {
                content: Content::Table(TableContent::default()),
                data_source: Some(DataSource {
                    text: "a".repeat(17 * 1024 * 1024),
                    ..DataSource::default()
                }),
                ..Element::default()
            });
        }
        let error = write(&path, &deck, &assets).unwrap_err();
        assert!(error.to_string().contains("maximum 64 MB"));
        assert_eq!(fs::read(&path).unwrap(), saved);
        assert!(read(&path, &dir.path().join("reopened")).is_ok());
        assert!(
            !dir.path()
                .read_dir()
                .unwrap()
                .any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".tmp"))
        );
        let missing = dir.path().join("not-created.cadenza");
        assert!(write(&missing, &deck, &assets).is_err());
        assert!(!missing.exists());
    }

    #[test]
    fn round_trip_with_assets() {
        let dir = tempfile::tempdir().unwrap();
        let assets = dir.path().join("assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("abc.png"), b"png-bytes").unwrap();
        fs::write(assets.join("unused.png"), b"nope").unwrap();

        let mut deck = crate::layouts::starter_deck("black", 1280, 720);
        deck.slides[0].elements.push(Element {
            content: Content::Image(ImageContent {
                src: "abc.png".into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        let file = dir.path().join("talk.cadenza");
        write(&file, &deck, &assets).unwrap();
        assert_eq!(asset_names(&file).unwrap(), vec!["abc.png".to_string()]);

        let out_assets = dir.path().join("opened");
        let back = read(&file, &out_assets).unwrap();
        assert_eq!(back, deck);
        assert_eq!(fs::read(out_assets.join("abc.png")).unwrap(), b"png-bytes");

        // Overwriting an existing file works and leaves no temp files.
        write(&file, &back, &out_assets).unwrap();
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn replacing_falls_back_without_losing_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let (tmp, path, backup) = (dir.path().join("new.tmp"), dir.path().join("talk.cadenza"), dir.path().join("talk.bak"));
        fs::write(&path, b"old").unwrap();
        fs::write(&tmp, b"new").unwrap();
        replace(&tmp, &path, &backup).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert!(!tmp.exists() && !backup.exists());
        // The new file can't take the old one's place, even once the old
        // one is moved aside (here it is missing): the old one is put back.
        assert!(replace(&tmp, &path, &backup).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert!(!backup.exists());
    }

    #[test]
    fn only_media_the_deck_uses_is_extracted() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("extra.cadenza");
        {
            let mut zip = ZipWriter::new(File::create(&file).unwrap());
            let o = SimpleFileOptions::default();
            zip.start_file("deck.json", o).unwrap();
            zip.write_all(br#"{"slides": [{"elements": [{"content": {"kind": "image", "src": "used.png"}}]}]}"#)
                .unwrap();
            for name in ["used.png", "unused.png"] {
                zip.start_file(format!("assets/{name}"), o).unwrap();
                zip.write_all(name.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        let assets = dir.path().join("assets");
        read(&file, &assets).unwrap();
        assert_eq!(fs::read(assets.join("used.png")).unwrap(), b"used.png");
        assert!(!assets.join("unused.png").exists());
    }

    #[test]
    fn rejects_non_packages_and_future_versions() {
        let dir = tempfile::tempdir().unwrap();
        let junk = dir.path().join("junk.cadenza");
        fs::write(&junk, b"not a zip").unwrap();
        assert!(read(&junk, &dir.path().join("a")).is_err());
        assert!(migrate(serde_json::json!({"formatVersion": FORMAT_VERSION + 1})).is_err());
    }

    #[test]
    fn ignores_traversal_entries() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("evil.cadenza");
        {
            let mut zip = ZipWriter::new(File::create(&file).unwrap());
            let o = SimpleFileOptions::default();
            zip.start_file("deck.json", o).unwrap();
            zip.write_all(b"{}").unwrap();
            zip.start_file("assets/../../escape.txt", o).unwrap();
            zip.write_all(b"x").unwrap();
            zip.finish().unwrap();
        }
        let assets = dir.path().join("x/assets");
        read(&file, &assets).unwrap();
        assert!(!dir.path().join("escape.txt").exists());
        assert!(!dir.path().join("x/escape.txt").exists());
    }
}
