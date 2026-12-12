//! Version history: named checkpoints of a presentation.
//!
//! A version is the whole deck as it was when the checkpoint was made. The
//! versions travel inside the `.cadenza` file, next to the deck:
//!
//! ```text
//! versions/index.json   what there is: name, time, size, media used
//! versions/<id>.json    the deck of one version
//! ```
//!
//! so the history is as portable as the presentation and needs no service
//! or folder of its own. Media is not copied: versions name files in
//! `assets/`, which keeps every file a version uses. While a presentation
//! is open the versions live in its session folder in the same layout,
//! which is also what crash recovery finds.
//!
//! Checkpoints are made when asked for, and one more before a version is
//! restored, so restoring never loses the state it replaces. Nothing is
//! recorded on its own while editing: a file never grows behind its
//! author's back, and what was deleted from the slides is in the file only
//! if a checkpoint was asked to keep it.
//!
//! Older versions of Cadenza do not know the folder: they open the
//! presentation as it is and leave the history out when they save.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::model::Deck;
use crate::ops::n_;
use crate::util::{is_valid_asset_name, new_id, now_ms, write_atomic};

/// Folder of the versions, in the package and in the session folder.
pub const DIR: &str = "versions";
pub const INDEX: &str = "index.json";
/// The most checkpoints a presentation keeps. Past it, the author decides
/// which one goes.
pub const MAX_VERSIONS: usize = 50;
// The limit is spelled out in the message `create` gives when it is reached.
const _: () = assert!(MAX_VERSIONS == 50);
/// Besides them, the automatic versions made before a restore; of these
/// the oldest give way.
const MAX_AUTO: usize = 10;
/// The largest deck a version holds (the same as the presentation itself).
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// The most slide data all the versions of a presentation hold together.
/// It is what opening a file may write to the disk for its history.
pub const MAX_TOTAL: u64 = 512 * 1024 * 1024;
const MAX_NAME: usize = 120;

/// What the history lists about a version.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct VersionInfo {
    pub id: String,
    /// The name given to a checkpoint. For an automatic one: the name of
    /// the version whose restoring it preceded.
    pub name: String,
    /// Milliseconds since 1970 (UTC).
    pub created: u64,
    /// Made by Cadenza before restoring a version.
    pub auto: bool,
    pub slides: usize,
    /// Size of the deck's JSON.
    pub bytes: u64,
    /// The media and fonts the version uses, kept in `assets/` for it.
    pub assets: Vec<String>,
}

/// Whether `id` can name a version: "v-" and lowercase letters and digits,
/// as [`new_id`] makes them. An id names a file: nothing else is let in,
/// neither the index's own name nor two ids that differ by case only (one
/// file where names ignore case) nor a device name of Windows.
pub fn valid_id(id: &str) -> bool {
    id.len() <= 40
        && id
            .strip_prefix("v-")
            .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase()))
}

fn clean_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_NAME).collect()
}

/// Where a version's deck is kept under `root` (a session folder).
pub fn file(root: &Path, id: &str) -> PathBuf {
    root.join(DIR).join(format!("{id}.json"))
}

/// An index as read from a file: only versions that can be named, each
/// once, newest first.
pub fn tidy(list: Vec<VersionInfo>) -> Vec<VersionInfo> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out: Vec<VersionInfo> = list
        .into_iter()
        .filter(|v| valid_id(&v.id) && seen.insert(v.id.clone()))
        .map(|mut v| {
            v.name = clean_name(&v.name);
            v.assets.retain(|a| is_valid_asset_name(a));
            v.assets.sort();
            v.assets.dedup();
            v
        })
        .collect();
    out.sort_by_key(|v| std::cmp::Reverse(v.created));
    out.truncate(MAX_VERSIONS + MAX_AUTO);
    out
}

/// Parses an index; a damaged one is an empty history, not an error: the
/// presentation itself is fine.
pub fn parse_index(bytes: &[u8]) -> Vec<VersionInfo> {
    tidy(serde_json::from_slice(bytes).unwrap_or_default())
}

/// The versions of a session folder (after a crash), without those whose
/// deck is gone.
pub fn load(root: &Path) -> Vec<VersionInfo> {
    let list = fs::read(root.join(DIR).join(INDEX)).map(|b| parse_index(&b)).unwrap_or_default();
    list.into_iter().filter(|v| file(root, &v.id).is_file()).collect()
}

pub(crate) fn write_index(root: &Path, list: &[VersionInfo]) -> anyhow::Result<()> {
    fs::create_dir_all(root.join(DIR))?;
    write_atomic(&root.join(DIR).join(INDEX), &serde_json::to_vec_pretty(list)?, false).context("Cannot write the version history")?;
    Ok(())
}

/// Records the deck as a new version, first in the list. An automatic
/// version that would repeat the newest one is not made.
pub fn create(root: &Path, list: &mut Vec<VersionInfo>, deck: &Deck, name: &str, auto: bool) -> anyhow::Result<Option<VersionInfo>> {
    let json = serde_json::to_vec(deck)?;
    anyhow::ensure!(
        json.len() as u64 <= MAX_BYTES,
        n_("The presentation is too large to keep as a version (maximum 64 MB).")
    );
    if auto
        && let Some(newest) = list.first()
        && fs::read(file(root, &newest.id)).is_ok_and(|bytes| bytes == json)
    {
        return Ok(None);
    }
    anyhow::ensure!(
        auto || list.iter().filter(|v| !v.auto).count() < MAX_VERSIONS,
        n_("This presentation already keeps 50 versions. Delete one to save another.")
    );
    anyhow::ensure!(
        list.iter().map(|v| v.bytes).sum::<u64>() + json.len() as u64 <= MAX_TOTAL,
        n_("The version history is too large (maximum 512 MB). Delete versions to keep another.")
    );
    let info = VersionInfo {
        id: new_id("v"),
        name: clean_name(name),
        created: now_ms(),
        auto,
        slides: deck.slides.len(),
        bytes: json.len() as u64,
        assets: deck.retained_assets().into_iter().collect(),
    };
    fs::create_dir_all(root.join(DIR))?;
    write_atomic(&file(root, &info.id), &json, false).context("Cannot keep the version")?;
    list.insert(0, info.clone());
    while list.iter().filter(|v| v.auto).count() > MAX_AUTO {
        let Some(oldest) = list.iter().rposition(|v| v.auto) else { break };
        let _ = fs::remove_file(file(root, &list.remove(oldest).id));
    }
    write_index(root, list)?;
    Ok(Some(info))
}

/// The deck of a version, checked like any deck that is opened.
pub fn read(root: &Path, list: &[VersionInfo], id: &str) -> anyhow::Result<Deck> {
    anyhow::ensure!(valid_id(id) && list.iter().any(|v| v.id == id), "version not found");
    let path = file(root, id);
    let size = fs::metadata(&path).context("The version is no longer available")?.len();
    anyhow::ensure!(size <= MAX_BYTES, "The version is unreasonably large");
    let value: serde_json::Value = serde_json::from_slice(&fs::read(&path)?).context("The version is damaged")?;
    let mut deck = crate::package::migrate(value)?;
    deck.normalize();
    crate::sanitize::deck(&mut deck);
    Ok(deck)
}

pub fn rename(root: &Path, list: &mut [VersionInfo], id: &str, name: &str) -> anyhow::Result<()> {
    let version = list.iter_mut().find(|v| v.id == id).ok_or_else(|| anyhow::anyhow!("version not found"))?;
    version.name = clean_name(name);
    // A version with a name of its own is one its author means to keep.
    version.auto = false;
    write_index(root, list)
}

/// Deletes versions; with no ids, all of them.
pub fn delete(root: &Path, list: &mut Vec<VersionInfo>, ids: &[String]) -> anyhow::Result<()> {
    let gone: Vec<VersionInfo> = list.iter().filter(|v| ids.is_empty() || ids.contains(&v.id)).cloned().collect();
    anyhow::ensure!(!gone.is_empty() || ids.is_empty(), "version not found");
    list.retain(|v| !gone.iter().any(|g| g.id == v.id));
    write_index(root, list)?;
    for version in gone {
        let _ = fs::remove_file(file(root, &version.id));
    }
    Ok(())
}

/// Every asset the versions use.
pub fn assets(list: &[VersionInfo]) -> std::collections::BTreeSet<String> {
    list.iter().flat_map(|v| v.assets.iter().cloned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn deck(title: &str) -> Deck {
        let mut d = crate::layouts::starter_deck("black", 1280, 720);
        d.title = title.into();
        d
    }

    #[test]
    fn only_ids_made_here_name_a_version() {
        assert!(valid_id(&new_id("v")));
        // The index's own file, names that differ by case, devices of Windows, paths.
        for id in ["index", "INDEX", "v-INDEX", "V-abc", "v-", "con", "NUL", "v-../x", "v-a.b", "", "v-é"] {
            assert!(!valid_id(id), "{id}");
        }
        assert!(!valid_id(&format!("v-{}", "a".repeat(40))));
        let listed: Vec<VersionInfo> = ["index", "v-abc", "V-ABC", "v-abc"]
            .iter()
            .map(|id| VersionInfo {
                id: id.to_string(),
                ..Default::default()
            })
            .collect();
        assert_eq!(tidy(listed).iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["v-abc"]);
    }

    #[test]
    fn the_history_as_a_whole_has_a_size_limit() {
        let dir = tempfile::tempdir().unwrap();
        // As if the versions kept already filled the allowance.
        let mut list = vec![VersionInfo {
            id: "v-full".into(),
            bytes: MAX_TOTAL - 10,
            ..Default::default()
        }];
        for auto in [false, true] {
            let error = create(dir.path(), &mut list, &deck("One"), "More", auto).unwrap_err().to_string();
            assert!(error.contains("too large"), "{error}");
        }
        assert_eq!(list.len(), 1);
        list[0].bytes = 10;
        assert!(create(dir.path(), &mut list, &deck("One"), "More", false).unwrap().is_some());
    }

    #[test]
    fn versions_are_listed_newest_first_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut list = Vec::new();
        let first = create(dir.path(), &mut list, &deck("One"), "  First   draft ", false).unwrap().unwrap();
        let mut two = deck("Two");
        two.slides.push(Slide {
            background: Background {
                kind: "image".into(),
                image: "0123456789abcdef0123.png".into(),
                ..Default::default()
            },
            ..Default::default()
        });
        let second = create(dir.path(), &mut list, &two, "", false).unwrap().unwrap();
        assert_eq!(list.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), [second.id.as_str(), first.id.as_str()]);
        assert_eq!((first.name.as_str(), first.slides, first.auto), ("First draft", 1, false));
        assert_eq!(second.assets, ["0123456789abcdef0123.png"]);
        assert_eq!(read(dir.path(), &list, &first.id).unwrap().title, "One");
        assert_eq!(read(dir.path(), &list, &second.id).unwrap().slides.len(), 2);
        // What a crash leaves is what there was.
        assert_eq!(load(dir.path()), list);
        assert_eq!(assets(&list).len(), 1);

        rename(dir.path(), &mut list, &first.id, "Submitted").unwrap();
        delete(dir.path(), &mut list, std::slice::from_ref(&second.id)).unwrap();
        assert_eq!(load(dir.path()).iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["Submitted"]);
        assert!(!file(dir.path(), &second.id).exists());
        assert!(read(dir.path(), &list, &second.id).is_err());
        assert!(delete(dir.path(), &mut list, &["v-nope".into()]).is_err());
        delete(dir.path(), &mut list, &[]).unwrap();
        assert!(list.is_empty() && load(dir.path()).is_empty());
    }

    #[test]
    fn automatic_versions_do_not_repeat_and_give_way() {
        let dir = tempfile::tempdir().unwrap();
        let mut list = Vec::new();
        let same = deck("A");
        assert!(create(dir.path(), &mut list, &same, "x", true).unwrap().is_some());
        assert!(create(dir.path(), &mut list, &same, "x", true).unwrap().is_none(), "nothing changed");
        for i in 0..MAX_AUTO + 3 {
            create(dir.path(), &mut list, &deck(&format!("auto {i}")), "", true).unwrap();
        }
        assert_eq!(list.iter().filter(|v| v.auto).count(), MAX_AUTO);
        let kept = create(dir.path(), &mut list, &deck("named"), "Keep me", false).unwrap().unwrap();
        for i in 1..MAX_VERSIONS {
            create(dir.path(), &mut list, &deck(&format!("n {i}")), "n", false).unwrap();
        }
        // Full: the author decides what goes…
        let error = create(dir.path(), &mut list, &deck("too many"), "x", false).unwrap_err();
        assert!(error.to_string().contains("Delete one"), "{error}");
        // …but a restore still keeps what it replaces.
        assert!(create(dir.path(), &mut list, &deck("before restore"), "", true).unwrap().is_some());
        assert_eq!(list.len(), MAX_VERSIONS + MAX_AUTO);
        assert!(list.iter().any(|v| v.id == kept.id));
        // Every listed version still has its deck.
        assert!(list.iter().all(|v| file(dir.path(), &v.id).is_file()));
        assert_eq!(fs::read_dir(dir.path().join(DIR)).unwrap().count(), list.len() + 1);
    }

    #[test]
    fn a_damaged_history_is_an_empty_one() {
        assert!(parse_index(b"not json").is_empty());
        let list = parse_index(
            br#"[{"id":"v-1","name":"  A  ","created":5,"assets":["../etc/passwd","aaaaaaaaaaaaaaaaaaaa.png"]},
                {"id":"../../x","created":9},{"id":"v-1","created":7},{"id":"v-2","created":8,"future":true}]"#,
        );
        assert_eq!(
            list.iter().map(|v| (v.id.as_str(), v.name.as_str())).collect::<Vec<_>>(),
            [("v-2", ""), ("v-1", "A")]
        );
        assert_eq!(list[1].assets, ["aaaaaaaaaaaaaaaaaaaa.png"]);
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join(DIR)).unwrap();
        fs::write(dir.path().join(DIR).join(INDEX), serde_json::to_vec(&list).unwrap()).unwrap();
        assert!(load(dir.path()).is_empty(), "no decks, no versions");
        fs::write(file(dir.path(), "v-1"), b"{broken").unwrap();
        let listed = load(dir.path());
        assert_eq!(listed.len(), 1);
        assert!(read(dir.path(), &listed, "v-1").unwrap_err().to_string().contains("damaged"));
    }
}
