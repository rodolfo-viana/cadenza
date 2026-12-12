//! Editing operations.
//!
//! The UI never mutates the deck directly: it sends an [`Op`], Rust applies
//! it (validating and sanitizing along the way), records undo history and
//! returns the new state.

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::citations::{self, Reference};
use crate::comments;
use crate::layouts;
use crate::masters;
use crate::model::*;
use crate::sanitize;
pub use crate::sanitize::element as sanitize_element;
use crate::util::new_id;

#[cfg(test)]
#[path = "data_source_tests.rs"]
mod data_source_tests;

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Op {
    /// Adds a slide built from a layout after `after` (or at the end).
    AddSlide {
        after: Option<String>,
        layout: String,
    },
    DuplicateSlides {
        ids: Vec<String>,
    },
    DeleteSlides {
        ids: Vec<String>,
    },
    /// Moves slides so they end up before the slide currently at index `to`
    /// (`to == len` moves them to the end).
    MoveSlides {
        ids: Vec<String>,
        to: usize,
    },
    /// Inserts copies of slides (e.g. from the clipboard) after `after`.
    InsertSlides {
        after: Option<String>,
        slides: Vec<Slide>,
    },
    /// JSON merge patch applied to slide properties (not their elements).
    UpdateSlides {
        ids: Vec<String>,
        patch: Value,
    },
    AddElement {
        slide: String,
        kind: String,
        #[serde(default)]
        variant: String,
        #[serde(default)]
        props: Option<Value>,
    },
    /// Inserts copies of elements (paste), offset by `offset` pixels; a
    /// `duplicate` is named so in the undo history.
    InsertElements {
        slide: String,
        elements: Vec<Element>,
        #[serde(default)]
        offset: f64,
        #[serde(default)]
        duplicate: bool,
    },
    PaintFormat {
        slide: String,
        updates: Vec<ElementPatch>,
    },
    UpdateElements {
        slide: String,
        updates: Vec<ElementPatch>,
    },
    DeleteElements {
        slide: String,
        ids: Vec<String>,
    },
    /// Cut removes exactly the members captured in the clipboard snapshot,
    /// even if grouping changes while the native clipboard write is pending.
    CutElements {
        slide: String,
        ids: Vec<String>,
    },
    /// "front", "back", "forward" or "backward".
    ArrangeElements {
        slide: String,
        ids: Vec<String>,
        action: String,
    },
    /// "left", "hcenter", "right", "top", "vcenter", "bottom",
    /// "distribute-h" or "distribute-v".
    AlignElements {
        slide: String,
        ids: Vec<String>,
        mode: String,
        #[serde(default)]
        to_slide: bool,
    },
    /// Sets build-in order following the given element order.
    SetBuildOrder {
        slide: String,
        ids: Vec<String>,
    },
    /// Replaces text on any number of slides as one validated undo step.
    ReplaceText {
        changes: Vec<crate::textchange::TextChange>,
        #[serde(default)]
        all: bool,
    },
    GroupElements {
        slide: String,
        ids: Vec<String>,
    },
    UngroupElements {
        slide: String,
        ids: Vec<String>,
    },
    TransformGroup {
        slide: String,
        before: crate::groups::GroupFrame,
        after: crate::groups::GroupFrame,
    },
    CropImage {
        slide: String,
        id: String,
        before: ImageContent,
        crop: Option<CropRect>,
        natural_width: u32,
        natural_height: u32,
    },
    /// JSON merge patch applied to deck properties (not its slides).
    UpdateDeck {
        patch: Value,
    },
    /// Applying the theme and adopting its paragraph defaults is one undo step.
    ApplyTheme {
        theme: Box<crate::custom_theme::ThemeDef>,
        fonts: Vec<crate::webfonts::WebFont>,
        #[serde(default)]
        reset_paragraphs: bool,
    },
    /// Changes the slide size, scaling content to fit.
    ResizeDeck {
        width: u32,
        height: u32,
    },
    /// Replaces the whole deck (imports, pastes).
    ReplaceDeck {
        deck: Box<Deck>,
        /// Undo label (default "Replace Presentation").
        #[serde(default)]
        label: Option<String>,
    },
    /// Adds the references of a BibTeX file; one whose key the presentation
    /// already has replaces it.
    ImportReferences {
        bibtex: String,
    },
    /// Adds a reference, or changes the one called `key`. A changed key is
    /// changed in every citation too.
    SaveReference {
        #[serde(default)]
        key: Option<String>,
        entry: Box<Reference>,
    },
    DeleteReferences {
        keys: Vec<String>,
    },
    /// Gives the presentation a master and layouts of its own (see
    /// `masters`). Other layout operations do it when needed.
    AdoptLayouts,
    /// Adds a layout: a copy of `from`, or an empty one.
    AddLayout {
        #[serde(default)]
        from: Option<String>,
        #[serde(default)]
        name: String,
    },
    DeleteLayout {
        id: String,
    },
    /// Moves slides to another layout, keeping what they hold.
    SetSlideLayout {
        ids: Vec<String>,
        layout: String,
    },
    /// Puts objects back where and how the slide's layout has them; with no
    /// `ids`, all of them, and the placeholders the slide lost.
    ResetToLayout {
        slide: String,
        #[serde(default)]
        ids: Vec<String>,
    },
    /// A review comment on a slide, or on one of its objects.
    AddComment {
        slide: String,
        #[serde(default)]
        element: Option<String>,
        #[serde(default)]
        author: String,
        text: String,
    },
    ReplyComment {
        slide: String,
        comment: String,
        #[serde(default)]
        author: String,
        text: String,
    },
    /// Changes the text of a comment or of one of its replies.
    EditComment {
        slide: String,
        comment: String,
        #[serde(default)]
        reply: Option<String>,
        text: String,
    },
    ResolveComment {
        slide: String,
        comment: String,
        resolved: bool,
    },
    /// Deletes a comment with its replies, or one reply.
    DeleteComment {
        slide: String,
        comment: String,
        #[serde(default)]
        reply: Option<String>,
    },
}

impl Op {
    /// Whether what the operation changes on a slide is the author's doing
    /// there. Operations that rearrange every slide alike, or that follow a
    /// layout, are not: they make no object the slide's own.
    fn edits_slides(&self) -> bool {
        !matches!(
            self,
            Op::ResizeDeck { .. } | Op::ReplaceDeck { .. } | Op::ApplyTheme { .. } | Op::AdoptLayouts | Op::SetSlideLayout { .. } | Op::ResetToLayout { .. }
        )
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct ElementPatch {
    pub id: String,
    pub patch: Value,
}

/// Outcome of an operation, for the UI.
#[derive(Debug, Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpOutcome {
    pub label: String,
    /// Slide the UI should show after the change.
    pub slide: Option<String>,
    /// Ids of slides or elements created by the operation.
    pub created: Vec<String>,
}

/// Marks an undo label or a message that is not written straight into
/// `outcome(…)` or `bail!(…)`, so tools/i18n.py finds it for translation
/// (like `N_` in JavaScript).
pub(crate) const fn n_(label: &'static str) -> &'static str {
    label
}

/// The undo label of `Document::restore_version`.
pub const RESTORE_VERSION: &str = n_("Restore Version");

/// The undo label for inserting an element of a kind.
fn insert_label(kind: &str) -> &'static str {
    match kind {
        "text" => n_("Insert Text"),
        "image" => n_("Insert Image"),
        "video" => n_("Insert Video"),
        "shape" => n_("Insert Shape"),
        "line" => n_("Insert Line"),
        "chart" => n_("Insert Chart"),
        "table" => n_("Insert Table"),
        "code" => n_("Insert Code"),
        "math" => n_("Insert Equation"),
        "diagram" => n_("Insert Diagram"),
        "embed" => n_("Insert Web Page"),
        "camera" => n_("Insert Live Camera"),
        "references" => n_("Insert References"),
        _ => n_("Insert"),
    }
}

fn outcome(label: &str, slide: Option<String>, created: Vec<String>) -> OpOutcome {
    OpOutcome {
        label: label.into(),
        slide,
        created,
    }
}

/// RFC 7396 JSON merge patch.
pub fn merge_patch(target: &mut Value, patch: &Value) {
    match patch {
        Value::Object(p) => {
            if !target.is_object() {
                *target = Value::Object(Map::new());
            }
            let t = target.as_object_mut().expect("object");
            for (k, v) in p {
                if v.is_null() {
                    t.remove(k);
                } else {
                    merge_patch(t.entry(k.clone()).or_insert(Value::Null), v);
                }
            }
        }
        _ => *target = patch.clone(),
    }
}

fn strip(patch: &Value, keys: &[&str]) -> Value {
    let mut p = patch.clone();
    if let Value::Object(m) = &mut p {
        for k in keys {
            m.remove(*k);
        }
    }
    p
}

fn patched<T: serde::Serialize + serde::de::DeserializeOwned>(item: &T, patch: &Value) -> anyhow::Result<T> {
    let mut v = serde_json::to_value(item)?;
    merge_patch(&mut v, patch);
    Ok(serde_json::from_value(v)?)
}

/// Only data edits separate current content from its historical input.
/// Colors, markers, axes, table formatting and object geometry do not.
fn data_changed(before: &Content, after: &Content) -> bool {
    match (before, after) {
        (Content::Table(a), Content::Table(b)) => {
            a.rows != b.rows && {
                let mut plain = ammonia::Builder::default();
                // Inline formatting does not change cell data. Keep line breaks.
                plain.tags(["br"].into_iter().collect()).generic_attributes(Default::default());
                let values = |rows: &[Vec<String>]| {
                    rows.iter()
                        .map(|row| row.iter().map(|s| plain.clean(s).to_string()).collect::<Vec<_>>())
                        .collect::<Vec<_>>()
                };
                values(&a.rows) != values(&b.rows)
            }
        }
        (Content::Chart(a), Content::Chart(b)) => {
            a.labels != b.labels
                || a.links != b.links
                || a.error_bars != b.error_bars
                || a.series.len() != b.series.len()
                || a.series
                    .iter()
                    .zip(&b.series)
                    .any(|(a, b)| a.name != b.name || a.values != b.values || a.low != b.low || a.high != b.high)
        }
        _ => false,
    }
}

fn validate_data_source(el: &mut Element) -> anyhow::Result<()> {
    let Some(source) = &mut el.data_source else { return Ok(()) };
    anyhow::ensure!(
        matches!(el.content, Content::Chart(_) | Content::Table(_)),
        "Data sources belong to charts or tables"
    );
    anyhow::ensure!(source.text.len() <= 20 * 1024 * 1024, "Data file is too large (maximum 20 MB)");
    anyhow::ensure!(matches!(source.delimiter.as_str(), "," | ";" | "\t"), "Invalid data separator");
    anyhow::ensure!(matches!(source.dialect.as_str(), "csv" | "pgfplots"), "Invalid data format");
    anyhow::ensure!(
        source
            .roles
            .iter()
            .all(|r| matches!(r.as_str(), "label" | "value" | "pm" | "minus" | "plus" | "low" | "high" | "group" | "ignore")),
        "Invalid data column role"
    );
    source.name = source.name.rsplit(['/', '\\']).next().unwrap_or_default().into();
    Ok(())
}

/// A slide, or a layout: operations on what a slide holds work on both.
fn find_slide<'a>(deck: &'a mut Deck, id: &str) -> anyhow::Result<&'a mut Slide> {
    deck.page_mut(id).ok_or_else(|| anyhow::anyhow!("slide not found"))
}

/// Applies an operation. On error the deck is left unchanged.
pub fn apply(deck: &mut Deck, op: Op) -> anyhow::Result<OpOutcome> {
    apply_as(deck, op, false)
}

/// Applies a change that follows from the document rather than from its
/// author (a measured height, a cached rendering): it makes no object a
/// slide's own.
pub fn apply_derived(deck: &mut Deck, op: Op) -> anyhow::Result<OpOutcome> {
    apply_as(deck, op, true)
}

fn apply_as(deck: &mut Deck, op: Op, derived: bool) -> anyhow::Result<OpOutcome> {
    let mut work = deck.clone();
    let authored = !derived && op.edits_slides();
    let replaced = matches!(op, Op::ReplaceDeck { .. });
    let out = apply_inner(&mut work, op)?;
    if !work.layouts.is_empty() && !replaced {
        if authored {
            masters::track_overrides(deck, &mut work);
        }
        masters::propagate(deck, &mut work);
    }
    comments::detach_orphans(deck, &mut work);
    // The references were tidied when they last changed: thousands of them
    // are not gone through again for every keystroke.
    if work.bibliography == deck.bibliography {
        work.normalize_pages();
    } else {
        work.normalize();
    }
    *deck = work;
    Ok(out)
}

fn apply_inner(deck: &mut Deck, op: Op) -> anyhow::Result<OpOutcome> {
    match op {
        Op::PaintFormat { slide, updates } => {
            for update in &updates {
                let el = find_slide(deck, &slide)?
                    .element(&update.id)
                    .ok_or_else(|| anyhow::anyhow!("element not found"))?;
                anyhow::ensure!(!el.locked, "The object is locked");
                crate::formatting::validate(el, &update.patch)?;
            }
            let mut result = apply_inner(deck, Op::UpdateElements { slide, updates })?;
            result.label = n_("Paint Format").into();
            Ok(result)
        }
        Op::GroupElements { slide, ids } => {
            let created = crate::groups::group(find_slide(deck, &slide)?, &ids)?;
            Ok(outcome("Group", Some(slide), created))
        }
        Op::UngroupElements { slide, ids } => {
            crate::groups::ungroup(find_slide(deck, &slide)?, &ids);
            Ok(outcome("Ungroup", Some(slide), vec![]))
        }
        Op::TransformGroup { slide, before, after } => {
            crate::groups::transform(find_slide(deck, &slide)?, &before, &after)?;
            Ok(outcome("Transform Group", Some(slide), vec![]))
        }
        Op::CropImage {
            slide,
            id,
            before,
            crop,
            natural_width,
            natural_height,
        } => {
            anyhow::ensure!(crop.is_none_or(|c| c.valid()), "Invalid crop rectangle");
            anyhow::ensure!(natural_width > 0 && natural_height > 0, "Image dimensions are unavailable");
            let el = find_slide(deck, &slide)?.element_mut(&id).ok_or_else(|| anyhow::anyhow!("element not found"))?;
            anyhow::ensure!(!el.locked, "The image is locked");
            let Content::Image(image) = &mut el.content else {
                anyhow::bail!("Not an image")
            };
            anyhow::ensure!(*image == before, "The image changed. Open Crop again.");
            image.crop = crop;
            image.natural_width = natural_width;
            image.natural_height = natural_height;
            Ok(outcome("Crop Image", Some(slide), vec![]))
        }
        Op::ReplaceText { changes, all } => {
            let slide = changes.first().map(|change| change.slide.clone());
            let tables: Vec<_> = changes
                .iter()
                .filter_map(|change| {
                    let el = deck.page(&change.slide)?.element(change.element.as_deref()?)?;
                    el.data_source.as_ref().filter(|_| matches!(el.content, Content::Table(_)))?;
                    Some((change.slide.clone(), el.id.clone(), el.content.clone()))
                })
                .collect();
            crate::textchange::apply(deck, changes)?;
            for (sid, eid, before) in tables {
                if let Some(el) = deck.page_mut(&sid).and_then(|s| s.element_mut(&eid))
                    && data_changed(&before, &el.content)
                    && let Some(source) = &mut el.data_source
                {
                    source.edited = true;
                }
            }
            Ok(outcome(if all { n_("Replace All") } else { n_("Replace Text") }, slide, vec![]))
        }
        Op::AddSlide { after, layout } => {
            let slide = masters::new_slide(deck, &layout);
            let id = slide.id.clone();
            let idx = after.and_then(|a| deck.slide_index(&a)).map(|i| i + 1).unwrap_or(deck.slides.len());
            // A slide inserted inside a vertical stack joins the stack.
            let mut slide = slide;
            slide.nested = idx > 0 && idx < deck.slides.len() && deck.slides[idx].nested;
            deck.slides.insert(idx, slide);
            Ok(outcome("New Slide", Some(id.clone()), vec![id]))
        }
        Op::DuplicateSlides { ids } => {
            let mut created = Vec::new();
            let mut last = None;
            // Insert each copy right after the last selected slide, in order.
            let positions: Vec<usize> = ids.iter().filter_map(|id| deck.slide_index(id)).collect();
            let Some(&insert_after) = positions.iter().max() else {
                anyhow::bail!("nothing to duplicate")
            };
            let mut sorted = positions.clone();
            sorted.sort_unstable();
            let copies: Vec<Slide> = sorted.iter().map(|&i| deck.slides[i].duplicate()).collect();
            for (k, copy) in copies.into_iter().enumerate() {
                created.push(copy.id.clone());
                last = Some(copy.id.clone());
                deck.slides.insert(insert_after + 1 + k, copy);
            }
            Ok(outcome("Duplicate Slide", last, created))
        }
        Op::DeleteSlides { ids } => {
            let first = ids.iter().filter_map(|id| deck.slide_index(id)).min();
            deck.slides.retain(|s| !ids.contains(&s.id));
            if deck.slides.is_empty() {
                deck.slides.push(masters::new_slide(deck, "blank"));
            }
            let next = first.map(|i| i.min(deck.slides.len() - 1)).map(|i| deck.slides[i].id.clone());
            Ok(outcome(if ids.len() > 1 { n_("Delete Slides") } else { n_("Delete Slide") }, next, vec![]))
        }
        Op::MoveSlides { ids, to } => {
            let to = to.min(deck.slides.len());
            let before = deck.slides[..to].iter().filter(|s| ids.contains(&s.id)).count();
            let moving: Vec<Slide> = deck.slides.iter().filter(|s| ids.contains(&s.id)).cloned().collect();
            if moving.is_empty() {
                anyhow::bail!("nothing to move");
            }
            deck.slides.retain(|s| !ids.contains(&s.id));
            let at = (to - before).min(deck.slides.len());
            let hint = moving.first().map(|s| s.id.clone());
            for (k, s) in moving.into_iter().enumerate() {
                deck.slides.insert(at + k, s);
            }
            Ok(outcome("Move Slides", hint, vec![]))
        }
        Op::InsertSlides { after, slides } => {
            let start = after.and_then(|a| deck.slide_index(&a)).map(|i| i + 1).unwrap_or(deck.slides.len());
            let mut created = Vec::new();
            for (offset, mut s) in slides.into_iter().enumerate() {
                s.id = new_id("s");
                // Comments belong to the slide they were made on.
                s.comments.clear();
                for el in &mut s.elements {
                    el.id = new_id("e");
                    sanitize_element(el);
                    validate_data_source(el)?;
                }
                created.push(s.id.clone());
                deck.slides.insert(start + offset, s);
            }
            Ok(outcome("Paste Slides", created.last().cloned(), created))
        }
        Op::UpdateSlides { ids, patch } => {
            let patch = strip(&patch, &["id", "elements", "comments"]);
            // A slide changes layout with SetSlideLayout, which moves its
            // content along; a layout says here whether it shows the master.
            let slide_patch = strip(&patch, &["layout", "name"]);
            let layouts = ids.iter().filter(|id| deck.layout(id).is_some()).count();
            for id in &ids {
                let patch = if deck.layout(id).is_some() { &patch } else { &slide_patch };
                let slide = find_slide(deck, id)?;
                let elements = std::mem::take(&mut slide.elements);
                let comments = std::mem::take(&mut slide.comments);
                let mut updated: Slide = patched(slide, patch)?;
                updated.id = id.clone();
                updated.elements = elements;
                updated.comments = comments;
                *slide = updated;
            }
            let label = if layouts > 0 { n_("Change Layout") } else { n_("Change Slide") };
            Ok(outcome(label, ids.first().cloned(), vec![]))
        }
        Op::AddElement { slide, kind, variant, props } => {
            let mut el = layouts::new_element(&kind, &variant, deck.width, deck.height);
            let props_given = props.is_some();
            if let Some(p) = props {
                el = patched(&el, &strip(&p, &["id", "link"]))?;
            }
            sanitize_element(&mut el);
            validate_data_source(&mut el)?;
            let id = el.id.clone();
            let placed = props_given;
            let s = find_slide(deck, &slide)?;
            // A reference list goes where the slide still asks for its text:
            // the empty body box gives it its place, and goes.
            if kind == "references" && !placed {
                let blank = s.elements.iter().position(|e| {
                    !e.locked && matches!(&e.content, Content::Text(t) if t.references.is_none() && t.text.is_empty() && t.text.style.role == "body")
                });
                if let Some(i) = blank {
                    let blank = s.elements.remove(i);
                    (el.x, el.y, el.w) = (blank.x, blank.y, blank.w);
                }
            }
            s.elements.push(el);
            Ok(outcome(insert_label(&kind), Some(slide), vec![id]))
        }
        Op::InsertElements {
            slide,
            mut elements,
            offset,
            duplicate,
        } => {
            crate::groups::reidentify(&mut elements);
            let s = find_slide(deck, &slide)?;
            let existing_links: Vec<String> = s.elements.iter().map(|e| e.link.clone()).collect();
            let mut created = Vec::new();
            for mut el in elements {
                let keep_link = !existing_links.contains(&el.link) && !el.link.is_empty();
                let link = el.link.clone();
                el.reidentify();
                if keep_link {
                    // Pasting onto another slide keeps the Magic Move link.
                    el.link = link;
                }
                if let Some(g) = &mut el.group {
                    g.x += offset;
                    g.y += offset;
                }
                el.x += offset;
                el.y += offset;
                // A copy is an object of its own, not a second filling of
                // the placeholder the original came from.
                el.inherit = None;
                sanitize_element(&mut el);
                validate_data_source(&mut el)?;
                created.push(el.id.clone());
                s.elements.push(el);
            }
            Ok(outcome(if duplicate { n_("Duplicate") } else { n_("Paste") }, Some(slide), created))
        }
        Op::UpdateElements { slide, updates } => {
            let s = find_slide(deck, &slide)?;
            let before = s.elements.clone();
            let mut label = n_("Change");
            for u in &updates {
                if ["x", "y", "w", "h", "rotation"].iter().any(|key| u.patch.get(key).is_some())
                    && let Some(group) = s.element(&u.id).and_then(|el| el.group.as_ref())
                {
                    anyhow::ensure!(
                        !s.elements.iter().any(|el| el.group.as_ref().is_some_and(|g| g.id == group.id) && el.locked),
                        "The group contains locked objects"
                    );
                }
                let el = s.element_mut(&u.id).ok_or_else(|| anyhow::anyhow!("element not found"))?;
                let mut patch = strip(&u.patch, &["id", "group", "contentScale", "inherit"]);
                if let Some(Value::Object(c)) = patch.get_mut("content") {
                    c.remove("kind");
                }
                if let Value::Object(m) = &patch {
                    if m.keys().all(|k| matches!(k.as_str(), "x" | "y")) {
                        label = n_("Move");
                    } else if m.keys().all(|k| matches!(k.as_str(), "x" | "y" | "w" | "h")) {
                        label = n_("Resize");
                    } else if m.contains_key("content") {
                        label = n_("Edit");
                    }
                }
                let mut updated = patched(el, &patch)?;
                updated.id = u.id.clone();
                if let (Content::Image(old), Content::Image(new)) = (&el.content, &mut updated.content) {
                    if old.src != new.src {
                        new.crop = None;
                        if patch.pointer("/content/naturalWidth").is_none() {
                            new.natural_width = 0;
                        }
                        if patch.pointer("/content/naturalHeight").is_none() {
                            new.natural_height = 0;
                        }
                    }
                    anyhow::ensure!(new.crop.is_none_or(|c| c.valid()), "Invalid crop rectangle");
                }
                if updated.group.is_some() {
                    crate::groups::validate_geometry(&updated)?;
                }
                sanitize_element(&mut updated);
                if patch.get("dataSource").is_none()
                    && data_changed(&el.content, &updated.content)
                    && let Some(source) = &mut updated.data_source
                {
                    source.edited = true;
                }
                validate_data_source(&mut updated)?;
                *el = updated;
            }
            crate::groups::reconcile(s, &before);
            Ok(outcome(label, Some(slide), vec![]))
        }
        Op::DeleteElements { slide, ids } => {
            let s = find_slide(deck, &slide)?;
            let ids = crate::groups::expand(s, &ids);
            s.elements.retain(|e| !ids.contains(&e.id));
            Ok(outcome("Delete", Some(slide), vec![]))
        }
        Op::CutElements { slide, ids } => {
            let s = find_slide(deck, &slide)?;
            s.elements.retain(|e| !ids.contains(&e.id));
            Ok(outcome("Cut", Some(slide), vec![]))
        }
        Op::ArrangeElements { slide, ids, action } => {
            let s = find_slide(deck, &slide)?;
            let ids = crate::groups::expand(s, &ids);
            arrange(&mut s.elements, &ids, &action);
            Ok(outcome("Arrange", Some(slide), vec![]))
        }
        Op::AlignElements { slide, ids, mode, to_slide } => {
            let (w, h) = (deck.width as f64, deck.height as f64);
            let s = find_slide(deck, &slide)?;
            let ids = crate::groups::expand(s, &ids);
            // Align each group as one rigid unit, not each of its children.
            let mut units = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for e in &s.elements {
                if !ids.contains(&e.id) {
                    continue;
                }
                if let Some(g) = &e.group {
                    if seen.insert(g.id.clone()) {
                        units.push(Element {
                            id: g.id.clone(),
                            x: g.x,
                            y: g.y,
                            w: g.w,
                            h: g.h,
                            rotation: g.rotation,
                            locked: s
                                .elements
                                .iter()
                                .any(|member| member.group.as_ref().is_some_and(|other| other.id == g.id) && member.locked),
                            ..Element::default()
                        });
                    }
                } else {
                    units.push(e.clone());
                }
            }
            let original = units.clone();
            let unit_ids = units.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
            align(&mut units, &unit_ids, &mode, to_slide, w, h);
            let before = s.elements.clone();
            for e in &mut s.elements {
                let id = e.group.as_ref().map_or(e.id.as_str(), |g| &g.id);
                if let Some(i) = original.iter().position(|o| o.id == id) {
                    e.x += units[i].x - original[i].x;
                    e.y += units[i].y - original[i].y;
                }
            }
            crate::groups::reconcile(s, &before);
            Ok(outcome("Align", Some(slide), vec![]))
        }
        Op::SetBuildOrder { slide, ids } => {
            // Build events in play order: "ID" is an element's build-in,
            // "ID#path" its motion path. A chart built by series takes one
            // more step per series.
            let s = find_slide(deck, &slide)?;
            let mut step = 1;
            for token in &ids {
                let (id, is_path) = match token.strip_suffix("#path") {
                    Some(id) => (id, true),
                    None => (token.as_str(), false),
                };
                if let Some(el) = s.element_mut(id) {
                    if is_path {
                        el.build.path_order = step;
                        step += 1;
                    } else {
                        el.build.order = step;
                        step += 1 + el.series_steps();
                    }
                }
            }
            Ok(outcome("Reorder Builds", Some(slide), vec![]))
        }
        Op::UpdateDeck { patch } => {
            let mut patch = strip(&patch, &["slides", "layouts", "formatVersion", "width", "height"]);
            // Of the references, only how they are cited is a document
            // setting; the entries have operations of their own.
            if let Some(bibliography) = patch.get_mut("bibliography") {
                *bibliography = match bibliography.get("style") {
                    Some(style) => serde_json::json!({ "style": style }),
                    None => Value::Object(Map::new()),
                };
            }
            let slides = std::mem::take(&mut deck.slides);
            let layouts = std::mem::take(&mut deck.layouts);
            let entries = std::mem::take(&mut deck.bibliography.entries);
            let mut updated: Deck = patched(deck, &patch)?;
            updated.slides = slides;
            updated.layouts = layouts;
            updated.bibliography.entries = entries;
            let only = |key: &str| patch.as_object().is_some_and(|m| m.len() == 1 && m.contains_key(key));
            let label = if patch.get("theme").is_some() {
                n_("Change Theme")
            } else if only("bibliography") {
                n_("Change Citation Style")
            } else {
                n_("Change Document")
            };
            *deck = updated;
            Ok(outcome(label, None, vec![]))
        }
        Op::ApplyTheme {
            mut theme,
            fonts,
            reset_paragraphs,
        } => {
            theme.normalize();
            deck.theme = theme.id.clone();
            deck.custom_theme = Some(*theme);
            deck.web_fonts = fonts;
            if reset_paragraphs {
                for slide in deck.pages_mut() {
                    for el in &mut slide.elements {
                        if let Content::Text(text) = &mut el.content {
                            text.text.style.align.clear();
                            text.text.style.line_height = 0.0;
                            text.text.style.paragraph_spacing = None;
                        }
                    }
                }
            }
            Ok(outcome("Change Theme", None, vec![]))
        }
        Op::ResizeDeck { width, height } => {
            let (ow, oh) = (deck.width as f64, deck.height as f64);
            let (nw, nh) = (width.clamp(320, 7680) as f64, height.clamp(240, 4320) as f64);
            let (sx, sy) = (nw / ow, nh / oh);
            let s = sx.min(sy);
            for slide in deck.pages_mut() {
                let before = slide.elements.clone();
                for el in &mut slide.elements {
                    let (cx, cy) = ((el.x + el.w / 2.0) * sx, (el.y + el.h / 2.0) * sy);
                    el.w *= s;
                    el.h *= s;
                    el.x = cx - el.w / 2.0;
                    el.y = cy - el.h / 2.0;
                    // Motion paths lead to the same places on the slide.
                    for p in &mut el.build.path {
                        p[0] *= sx;
                        p[1] *= sy;
                    }
                    scale_fonts(&mut el.content, s);
                }
                crate::groups::reconcile(slide, &before);
            }
            deck.width = nw as u32;
            deck.height = nh as u32;
            Ok(outcome("Change Slide Size", None, vec![]))
        }
        Op::ReplaceDeck { deck: new, label } => {
            *deck = *new;
            for slide in deck.pages_mut() {
                for el in &mut slide.elements {
                    sanitize_element(el);
                    validate_data_source(el)?;
                }
            }
            // Imports start at the first slide; labelled replacements
            // (pastes) leave the view where it is, also when undone.
            let slide = if label.is_some() { None } else { deck.slides.first().map(|s| s.id.clone()) };
            Ok(outcome(label.as_deref().unwrap_or(n_("Replace Presentation")), slide, vec![]))
        }
        Op::ImportReferences { bibtex } => {
            let entries = crate::bibtex::parse(&bibtex)?;
            anyhow::ensure!(!entries.is_empty(), n_("No references were found in the BibTeX text"));
            let mut created = Vec::new();
            for mut entry in entries {
                entry.key = citations::clean_key(&entry.key);
                if entry.key.is_empty() {
                    entry.key = deck.bibliography.free_key(&entry.suggested_key());
                }
                created.push(entry.key.clone());
                deck.bibliography.upsert(entry);
            }
            anyhow::ensure!(
                deck.bibliography.entries.len() <= citations::MAX_ENTRIES,
                n_("This presentation has too many references")
            );
            Ok(outcome("Import References", None, created))
        }
        Op::SaveReference { key, entry } => {
            let mut entry = *entry;
            let wanted = match (citations::clean_key(&entry.key), &key) {
                // A key that was erased stays what it was.
                (k, Some(old)) if k.is_empty() => old.clone(),
                (k, None) if k.is_empty() => entry.suggested_key(),
                (k, _) => k,
            };
            match key {
                Some(old) => {
                    anyhow::ensure!(deck.bibliography.find(&old).is_some(), "reference not found");
                    anyhow::ensure!(
                        wanted == old || deck.bibliography.find(&wanted).is_none(),
                        n_("Another reference already has this key")
                    );
                    // While the old key is still known, so that "@old" in
                    // running text is read as the citation it is.
                    citations::rename_key(deck, &old, &wanted);
                    entry.key = wanted.clone();
                    if let Some(slot) = deck.bibliography.entries.iter_mut().find(|e| e.key == old) {
                        *slot = entry;
                    }
                    Ok(outcome("Edit Reference", None, vec![wanted]))
                }
                None => {
                    anyhow::ensure!(
                        deck.bibliography.entries.len() < citations::MAX_ENTRIES,
                        n_("This presentation has too many references")
                    );
                    entry.key = deck.bibliography.free_key(&wanted);
                    let key = entry.key.clone();
                    deck.bibliography.entries.push(entry);
                    Ok(outcome("Add Reference", None, vec![key]))
                }
            }
        }
        Op::DeleteReferences { keys } => {
            let before = deck.bibliography.entries.len();
            deck.bibliography.entries.retain(|e| !keys.contains(&e.key));
            anyhow::ensure!(deck.bibliography.entries.len() < before, "reference not found");
            Ok(outcome(
                if keys.len() > 1 { n_("Delete References") } else { n_("Delete Reference") },
                None,
                vec![],
            ))
        }
        Op::AdoptLayouts => {
            masters::adopt(deck);
            Ok(outcome("Edit Layouts", None, vec![]))
        }
        Op::AddLayout { from, name } => {
            let id = masters::add_layout(deck, from.as_deref(), &name)?;
            Ok(outcome(
                if from.is_some() { n_("Duplicate Layout") } else { n_("New Layout") },
                Some(id.clone()),
                vec![id],
            ))
        }
        Op::DeleteLayout { id } => {
            let at = deck.layouts.iter().position(|l| l.id == id);
            masters::delete_layout(deck, &id)?;
            let next = at.map(|i| i.min(deck.layouts.len() - 1)).map(|i| deck.layouts[i].id.clone());
            Ok(outcome("Delete Layout", next, vec![]))
        }
        Op::SetSlideLayout { ids, layout } => {
            anyhow::ensure!(!ids.is_empty(), "slide not found");
            for id in &ids {
                masters::set_layout(deck, id, &layout)?;
            }
            Ok(outcome("Change Layout", ids.first().cloned(), vec![]))
        }
        Op::ResetToLayout { slide, ids } => {
            masters::reset(deck, &slide, &ids)?;
            Ok(outcome("Reset to Layout", Some(slide), vec![]))
        }
        Op::AddComment { slide, element, author, text } => {
            let id = comments::add(find_slide(deck, &slide)?, element, &author, &text)?;
            Ok(outcome("Add Comment", Some(slide), vec![id]))
        }
        Op::ReplyComment { slide, comment, author, text } => {
            let id = comments::reply(find_slide(deck, &slide)?, &comment, &author, &text)?;
            Ok(outcome("Reply to Comment", Some(slide), vec![id]))
        }
        Op::EditComment { slide, comment, reply, text } => {
            comments::edit(find_slide(deck, &slide)?, &comment, reply.as_deref(), &text)?;
            Ok(outcome("Edit Comment", Some(slide), vec![]))
        }
        Op::ResolveComment { slide, comment, resolved } => {
            comments::resolve(find_slide(deck, &slide)?, &comment, resolved)?;
            Ok(outcome(
                if resolved { n_("Resolve Comment") } else { n_("Reopen Comment") },
                Some(slide),
                vec![],
            ))
        }
        Op::DeleteComment { slide, comment, reply } => {
            comments::delete(find_slide(deck, &slide)?, &comment, reply.as_deref())?;
            Ok(outcome("Delete Comment", Some(slide), vec![]))
        }
    }
}

/// Font sizes follow the slide size, including the sizes of parts of a text.
fn scale_fonts(content: &mut Content, s: f64) {
    if let Some(t) = content.text_mut() {
        t.style.font_size = (t.style.font_size * s).round().max(4.0);
        t.html = sanitize::scale_font_sizes(&t.html, s);
    }
    match content {
        Content::Code(c) => c.font_size = (c.font_size * s).round().max(4.0),
        Content::Math(m) => m.font_size = (m.font_size * s).round().max(4.0),
        Content::Table(t) => {
            t.font_size = (t.font_size * s).round().max(4.0);
            for cell in t.rows.iter_mut().flatten() {
                *cell = sanitize::scale_font_sizes(cell, s);
            }
        }
        Content::Chart(c) => c.font_size = (c.font_size * s).round().max(4.0),
        _ => {}
    }
}

/// Z-order changes. The element list is back-to-front.
pub fn arrange(elements: &mut Vec<Element>, ids: &[String], action: &str) {
    let selected = |e: &Element| ids.contains(&e.id);
    match action {
        "front" => {
            let (mut sel, rest): (Vec<_>, Vec<_>) = elements.drain(..).partition(|e| selected(e));
            elements.extend(rest);
            elements.append(&mut sel);
        }
        "back" => {
            let (sel, mut rest): (Vec<_>, Vec<_>) = elements.drain(..).partition(|e| selected(e));
            elements.extend(sel);
            elements.append(&mut rest);
        }
        "forward" => {
            for i in (0..elements.len().saturating_sub(1)).rev() {
                if selected(&elements[i]) && !selected(&elements[i + 1]) {
                    elements.swap(i, i + 1);
                }
            }
        }
        "backward" => {
            for i in 1..elements.len() {
                if selected(&elements[i]) && !selected(&elements[i - 1]) {
                    elements.swap(i, i - 1);
                }
            }
        }
        _ => {}
    }
}

/// Alignment and distribution of unlocked elements (bounding boxes).
pub fn align(elements: &mut [Element], ids: &[String], mode: &str, to_slide: bool, sw: f64, sh: f64) {
    let mut targets: Vec<&mut Element> = elements.iter_mut().filter(|e| ids.contains(&e.id) && !e.locked).collect();
    if targets.is_empty() {
        return;
    }
    let use_slide = to_slide || targets.len() == 1;
    let (l, t, r, b) = if use_slide {
        (0.0, 0.0, sw, sh)
    } else {
        targets.iter().fold((f64::MAX, f64::MAX, f64::MIN, f64::MIN), |(l, t, r, b), e| {
            (l.min(e.x), t.min(e.y), r.max(e.x + e.w), b.max(e.y + e.h))
        })
    };
    match mode {
        "left" => targets.iter_mut().for_each(|e| e.x = l),
        "hcenter" => targets.iter_mut().for_each(|e| e.x = ((l + r) / 2.0 - e.w / 2.0).round()),
        "right" => targets.iter_mut().for_each(|e| e.x = r - e.w),
        "top" => targets.iter_mut().for_each(|e| e.y = t),
        "vcenter" => targets.iter_mut().for_each(|e| e.y = ((t + b) / 2.0 - e.h / 2.0).round()),
        "bottom" => targets.iter_mut().for_each(|e| e.y = b - e.h),
        "distribute-h" if targets.len() > 2 || use_slide => {
            targets.sort_by(|a, b| a.x.total_cmp(&b.x));
            let total: f64 = targets.iter().map(|e| e.w).sum();
            let gap = ((r - l) - total) / (targets.len() as f64 - 1.0).max(1.0);
            let mut x = l;
            if targets.len() == 1 {
                targets[0].x = ((l + r) / 2.0 - targets[0].w / 2.0).round();
            } else {
                for e in targets.iter_mut() {
                    e.x = x.round();
                    x += e.w + gap;
                }
            }
        }
        "distribute-v" if targets.len() > 2 || use_slide => {
            targets.sort_by(|a, b| a.y.total_cmp(&b.y));
            let total: f64 = targets.iter().map(|e| e.h).sum();
            let gap = ((b - t) - total) / (targets.len() as f64 - 1.0).max(1.0);
            let mut y = t;
            if targets.len() == 1 {
                targets[0].y = ((t + b) / 2.0 - targets[0].h / 2.0).round();
            } else {
                for e in targets.iter_mut() {
                    e.y = y.round();
                    y += e.h + gap;
                }
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Undo history
// ---------------------------------------------------------------------------

struct Entry {
    deck: Deck,
    label: String,
    slide: Option<String>,
}

/// Snapshot-based undo/redo. Decks are small, so whole-deck snapshots are
/// simple and robust. Consecutive operations sharing a coalescing key (e.g.
/// typing in one text box, dragging a color slider) collapse into one step.
#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    last_key: Option<(String, std::time::Instant)>,
}

const MAX_HISTORY: usize = 300;
const COALESCE_WINDOW: std::time::Duration = std::time::Duration::from_millis(2500);

impl History {
    pub fn record(&mut self, before: Deck, after: &Deck, out: &OpOutcome, coalesce: Option<&str>) {
        let now = std::time::Instant::now();
        let merge = match (coalesce, &self.last_key) {
            (Some(k), Some((last, at))) => k == last && now.duration_since(*at) < COALESCE_WINDOW,
            _ => false,
        };
        self.last_key = coalesce.map(|k| (k.to_string(), now));
        self.redo.clear();
        if merge && !self.undo.is_empty() {
            // A step that ends where it began (a letter typed and deleted)
            // would make an undo that changes nothing.
            if self.undo.last().is_some_and(|e| e.deck == *after) {
                self.undo.pop();
                self.last_key = None;
            }
            return;
        }
        self.undo.push(Entry {
            deck: before,
            label: out.label.clone(),
            slide: out.slide.clone(),
        });
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
    }

    /// Breaks coalescing so the next change starts a new undo step.
    pub fn seal(&mut self) {
        self.last_key = None;
    }

    pub fn undo(&mut self, current: &mut Deck) -> Option<OpOutcome> {
        let e = self.undo.pop()?;
        self.last_key = None;
        let out = OpOutcome {
            label: e.label.clone(),
            slide: e.slide.clone(),
            created: vec![],
        };
        let prev = std::mem::replace(current, e.deck);
        self.redo.push(Entry {
            deck: prev,
            label: e.label,
            slide: e.slide,
        });
        Some(out)
    }

    pub fn redo(&mut self, current: &mut Deck) -> Option<OpOutcome> {
        let e = self.redo.pop()?;
        self.last_key = None;
        let out = OpOutcome {
            label: e.label.clone(),
            slide: e.slide.clone(),
            created: vec![],
        };
        let next = std::mem::replace(current, e.deck);
        self.undo.push(Entry {
            deck: next,
            label: e.label,
            slide: e.slide,
        });
        Some(out)
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|e| e.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|e| e.label.as_str())
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.last_key = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn deck3() -> Deck {
        let mut d = Deck::default();
        for _ in 0..3 {
            d.slides.push(layouts::new_slide("title-content", d.width, d.height));
        }
        d
    }

    fn ids(d: &Deck) -> Vec<String> {
        d.slides.iter().map(|s| s.id.clone()).collect()
    }

    #[test]
    fn theme_application_preserves_overrides_and_reset_is_one_undo_step() {
        let mut d = deck3();
        for slide in &mut d.slides {
            let text = slide.elements[1].content.text_mut().unwrap();
            text.style.align = "right".into();
            text.style.line_height = 1.7;
            text.style.paragraph_spacing = Some(0.0);
            text.html = "<p><strong>Keep inline formatting</strong></p>".into();
        }
        let before = d.clone();
        let mut theme = crate::custom_theme::ThemeDef::default();
        theme.paragraphs.space_after = 0.9;
        theme.lists[0].spacing = Some(0.7);
        apply(
            &mut d,
            Op::ApplyTheme {
                theme: Box::new(theme.clone()),
                fonts: vec![],
                reset_paragraphs: false,
            },
        )
        .unwrap();
        assert_eq!(d.slides, before.slides, "applying a theme preserves explicit formatting");
        theme.lists[0].spacing = None;
        let preserved = d.clone();
        let out = apply(
            &mut d,
            Op::ApplyTheme {
                theme: Box::new(theme),
                fonts: vec![],
                reset_paragraphs: true,
            },
        )
        .unwrap();
        assert_eq!(
            d.custom_theme.as_ref().unwrap().lists[0].spacing,
            None,
            "automatic replaces an explicit list gap"
        );
        for (slide, old) in d.slides.iter().zip(&before.slides) {
            let text = slide.elements[1].content.text().unwrap();
            let previous = old.elements[1].content.text().unwrap();
            assert_eq!(text.style.align, "");
            assert_eq!(text.style.line_height, 0.0);
            assert_eq!(text.style.paragraph_spacing, None);
            assert_eq!(text.style.font_size, previous.style.font_size);
            assert_eq!(text.html, previous.html);
        }
        let reset = d.clone();
        let mut history = History::default();
        history.record(preserved.clone(), &d, &out, None);
        history.undo(&mut d).unwrap();
        assert_eq!(d, preserved);
        assert!(history.undo(&mut d).is_none());
        history.redo(&mut d).unwrap();
        assert_eq!(d, reset);
        assert_eq!(serde_json::from_str::<Deck>(&serde_json::to_string(&d).unwrap()).unwrap(), d);
    }

    #[test]
    fn a_text_box_can_reset_an_explicit_zero_paragraph_gap() {
        let mut d = deck3();
        let slide = d.slides[0].id.clone();
        let id = d.slides[0].elements[1].id.clone();
        d.slides[0].elements[1].content.text_mut().unwrap().style.paragraph_spacing = Some(0.0);
        apply(
            &mut d,
            Op::UpdateElements {
                slide,
                updates: vec![ElementPatch {
                    id,
                    patch: json!({"content":{"style":{"paragraphSpacing":null,"align":"","lineHeight":0}}}),
                }],
            },
        )
        .unwrap();
        assert_eq!(d.slides[0].elements[1].content.text().unwrap().style.paragraph_spacing, None);
    }

    #[test]
    fn merge_patch_follows_rfc7396() {
        let mut v = json!({"a": 1, "b": {"c": 2, "d": 3}});
        merge_patch(&mut v, &json!({"a": null, "b": {"c": 9}, "e": [1]}));
        assert_eq!(v, json!({"b": {"c": 9, "d": 3}, "e": [1]}));
    }

    #[test]
    fn add_slide_after() {
        let mut d = deck3();
        let before = ids(&d);
        let out = apply(
            &mut d,
            Op::AddSlide {
                after: Some(before[0].clone()),
                layout: "blank".into(),
            },
        )
        .unwrap();
        assert_eq!(d.slides.len(), 4);
        assert_eq!(d.slides[1].id, out.created[0]);
    }

    #[test]
    fn move_slides_to_end_and_start() {
        let mut d = deck3();
        let s = ids(&d);
        apply(
            &mut d,
            Op::MoveSlides {
                ids: vec![s[0].clone()],
                to: 3,
            },
        )
        .unwrap();
        assert_eq!(ids(&d), vec![s[1].clone(), s[2].clone(), s[0].clone()]);
        apply(
            &mut d,
            Op::MoveSlides {
                ids: vec![s[0].clone()],
                to: 0,
            },
        )
        .unwrap();
        assert_eq!(ids(&d), s);
        // Moving two slides between others.
        apply(
            &mut d,
            Op::MoveSlides {
                ids: vec![s[0].clone(), s[1].clone()],
                to: 3,
            },
        )
        .unwrap();
        assert_eq!(ids(&d), vec![s[2].clone(), s[0].clone(), s[1].clone()]);
    }

    #[test]
    fn delete_all_leaves_one_slide() {
        let mut d = deck3();
        let s = ids(&d);
        apply(&mut d, Op::DeleteSlides { ids: s }).unwrap();
        assert_eq!(d.slides.len(), 1);
    }

    #[test]
    fn update_element_sanitizes_and_keeps_id() {
        let mut d = deck3();
        let sid = d.slides[0].id.clone();
        let eid = d.slides[0].elements[0].id.clone();
        apply(
            &mut d,
            Op::UpdateElements {
                slide: sid.clone(),
                updates: vec![ElementPatch {
                    id: eid.clone(),
                    patch: json!({"id": "hacked", "x": 10, "content": {"kind": "image", "html": "<p>ok<script>x</script></p>"}}),
                }],
            },
        )
        .unwrap();
        let el = &d.slides[0].elements[0];
        assert_eq!(el.id, eid);
        assert_eq!(el.x, 10.0);
        assert_eq!(el.kind(), "text");
        assert_eq!(el.content.text().unwrap().html, "<p>ok</p>");
    }

    #[test]
    fn failed_op_leaves_deck_untouched() {
        let mut d = deck3();
        let snapshot = d.clone();
        assert!(
            apply(
                &mut d,
                Op::DeleteElements {
                    slide: "missing".into(),
                    ids: vec![]
                }
            )
            .is_err()
        );
        assert_eq!(d, snapshot);
    }

    #[test]
    fn build_order_gives_chart_series_and_paths_their_steps() {
        let mut d = deck3();
        let sid = d.slides[0].id.clone();
        let chart = Element {
            content: Content::Chart(ChartContent::default()),
            build: Build {
                effect: "cz-wipe-up".into(),
                delivery: "series".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let series = chart.series_steps();
        assert!(series > 1);
        let mover = Element {
            build: Build {
                effect: "fade-in".into(),
                path: vec![[0.0, 0.0], [100.0, 50.0]],
                ..Default::default()
            },
            ..Default::default()
        };
        let (c, m) = (chart.id.clone(), mover.id.clone());
        d.slides[0].elements.extend([chart, mover]);
        let order = vec![m.clone(), c.clone(), format!("{m}#path")];
        apply(&mut d, Op::SetBuildOrder { slide: sid, ids: order }).unwrap();
        let s = &d.slides[0];
        let (chart, mover) = (s.elements.iter().find(|e| e.id == c).unwrap(), s.elements.iter().find(|e| e.id == m).unwrap());
        assert_eq!(mover.build.order, 1);
        assert_eq!(chart.build.order, 2);
        assert_eq!(mover.build.path_order, 3 + series, "the path comes after every series step");
    }

    #[test]
    fn duplicates_and_pastes_are_named_apart() {
        let mut d = deck3();
        let slide = d.slides[0].id.clone();
        let elements = d.slides[0].elements.clone();
        let insert = |d: &mut Deck, duplicate: bool| {
            let op = Op::InsertElements {
                slide: slide.clone(),
                elements: elements.clone(),
                offset: 24.0,
                duplicate,
            };
            apply(d, op).unwrap().label
        };
        assert_eq!(insert(&mut d, true), "Duplicate");
        assert_eq!(insert(&mut d, false), "Paste");
        // Pastes sent without the flag (older pages) are pastes.
        let op: Op = serde_json::from_value(json!({"op": "insertElements", "slide": slide, "elements": []})).unwrap();
        assert_eq!(apply(&mut d, op).unwrap().label, "Paste");
    }

    #[test]
    fn arrange_orders() {
        let mut els: Vec<Element> = (0..4).map(|_| Element::default()).collect();
        let order = |els: &Vec<Element>| els.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
        let orig = order(&els);
        arrange(&mut els, &[orig[1].clone()], "front");
        assert_eq!(order(&els).last(), Some(&orig[1]));
        arrange(&mut els, &[orig[1].clone()], "back");
        assert_eq!(order(&els).first(), Some(&orig[1]));
        arrange(&mut els, &[orig[1].clone()], "forward");
        assert_eq!(order(&els)[1], orig[1]);
    }

    #[test]
    fn align_and_distribute() {
        let mut els: Vec<Element> = (0..3)
            .map(|i| Element {
                x: i as f64 * 100.0 + 7.0,
                y: i as f64 * 10.0,
                w: 50.0,
                h: 50.0,
                ..Default::default()
            })
            .collect();
        let ids: Vec<String> = els.iter().map(|e| e.id.clone()).collect();
        align(&mut els, &ids, "top", false, 1280.0, 720.0);
        assert!(els.iter().all(|e| e.y == 0.0));
        align(&mut els, &ids, "distribute-h", true, 1280.0, 720.0);
        assert_eq!(els[0].x, 0.0);
        assert_eq!(els[2].x + els[2].w, 1280.0);
    }

    #[test]
    fn history_undo_redo_and_coalesce() {
        let mut d = deck3();
        let mut h = History::default();
        let sid = d.slides[0].id.clone();
        let eid = d.slides[0].elements[0].id.clone();
        let original = d.clone();
        for x in [1, 2, 3] {
            let before = d.clone();
            let out = apply(
                &mut d,
                Op::UpdateElements {
                    slide: sid.clone(),
                    updates: vec![ElementPatch {
                        id: eid.clone(),
                        patch: json!({"x": x}),
                    }],
                },
            )
            .unwrap();
            h.record(before.clone(), &d, &out, Some("drag"));
        }
        assert_eq!(d.slides[0].elements[0].x, 3.0);
        h.undo(&mut d).unwrap();
        assert_eq!(d, original);
        assert!(h.undo(&mut d).is_none());
        h.redo(&mut d).unwrap();
        assert_eq!(d.slides[0].elements[0].x, 3.0);
    }

    #[test]
    fn a_merged_step_back_where_it_began_is_dropped() {
        let mut d = deck3();
        let mut h = History::default();
        let sid = d.slides[0].id.clone();
        let eid = d.slides[0].elements[0].id.clone();
        let step = |d: &mut Deck, h: &mut History, x: f64, key: &str| {
            let before = d.clone();
            let patch = ElementPatch {
                id: eid.clone(),
                patch: json!({ "x": x }),
            };
            let out = apply(
                d,
                Op::UpdateElements {
                    slide: sid.clone(),
                    updates: vec![patch],
                },
            )
            .unwrap();
            h.record(before.clone(), d, &out, Some(key));
        };
        step(&mut d, &mut h, 50.0, "move");
        let moved = d.clone();
        step(&mut d, &mut h, 7.0, "text");
        step(&mut d, &mut h, 50.0, "text");
        assert_eq!(h.undo.len(), 1, "the typing step undid itself");
        // Later typing starts a new step instead of joining the move.
        step(&mut d, &mut h, 9.0, "text");
        h.undo(&mut d).unwrap();
        assert_eq!(d, moved);
        h.undo(&mut d).unwrap();
        assert_eq!(d.slides[0].elements[0].x, deck3().slides[0].elements[0].x);
    }

    #[test]
    fn resize_deck_scales_content() {
        let mut d = deck3();
        apply(&mut d, Op::ResizeDeck { width: 1024, height: 768 }).unwrap();
        assert_eq!((d.width, d.height), (1024, 768));
        for s in &d.slides {
            for e in &s.elements {
                assert!(e.x >= -1.0 && e.x + e.w <= 1025.0);
            }
        }
    }

    #[test]
    fn resizing_scales_parts_of_texts_and_motion_paths() {
        let mut d = deck3();
        let mut text = RichText {
            html: r#"<p>Big <span style="color: #f00; font-size: 80px">part</span> and font-size: 80px as words</p>"#.into(),
            ..Default::default()
        };
        text.style.font_size = 40.0;
        let el = &mut d.slides[0].elements[0];
        el.content = Content::Text(TextContent { text, references: None });
        el.build.path = vec![[0.0, 0.0], [200.0, -100.0]];
        d.slides[0].elements[1].content = Content::Table(TableContent {
            rows: vec![vec![r#"<span style="font-size:30px">x</span>"#.into()]],
            font_size: 24.0,
            ..Default::default()
        });
        apply(&mut d, Op::ResizeDeck { width: 640, height: 360 }).unwrap();
        let els = &d.slides[0].elements;
        let Content::Text(t) = &els[0].content else { panic!() };
        assert_eq!(t.text.style.font_size, 20.0);
        assert!(t.text.html.contains("font-size:40px\">part"), "{}", t.text.html);
        assert!(t.text.html.contains("and font-size: 80px as words"), "text stays as written: {}", t.text.html);
        assert_eq!(els[0].build.path, vec![[0.0, 0.0], [100.0, -50.0]]);
        let Content::Table(table) = &els[1].content else { panic!() };
        assert_eq!(table.font_size, 12.0);
        assert!(table.rows[0][0].contains("font-size:15px"), "{}", table.rows[0][0]);
    }
}
