//! Masters and layouts a presentation can edit.
//!
//! A presentation starts without layouts of its own: its slides are made
//! from the built-in ones ([`crate::layouts`]) and stand alone. Once it
//! adopts layouts ([`adopt`]), [`Deck::layouts`] holds the master and the
//! layouts as slides that are never presented:
//!
//! * the master (id [`MASTER`]) holds what every slide shows: a logo, a
//!   footer, a background;
//! * a layout holds *placeholders*, of which each slide made from it gets a
//!   copy to fill in, and other objects, which show on its slides as they
//!   are. A layout shows the master's objects unless it opts out.
//!
//! A slide's copy of a placeholder remembers where it came from
//! ([`Inherit`]) and follows it: moving or restyling the placeholder moves
//! or restyles the copies on every slide ([`propagate`]). A copy that was
//! itself moved or restyled on its slide keeps that ([`track_overrides`])
//! until it is reset ([`reset`]). The copies are real objects of the slide,
//! so a slide reads the same in every version of Cadenza; what an older
//! version leaves out is what the layout shares.

use std::collections::{HashMap, HashSet};

use crate::layouts;
use crate::model::*;
use crate::ops::n_;
use crate::util::new_id;

/// Id of the master among [`Deck::layouts`].
pub const MASTER: &str = "master";
const MAX_LAYOUTS: usize = 100;
const MAX_NAME: usize = 80;

/// The layout a slide is made from. `None` for a layout or the master, and
/// for a slide of a presentation without layouts.
pub fn layout_of<'a>(deck: &'a Deck, page: &Slide) -> Option<&'a Slide> {
    if deck.layouts.is_empty() || deck.layout(&page.id).is_some() {
        return None;
    }
    deck.layout(&page.layout).filter(|l| l.id != MASTER)
}

/// The master whose objects a slide or layout shows.
fn master_of<'a>(deck: &'a Deck, page: &Slide) -> Option<&'a Slide> {
    let follows = match layout_of(deck, page) {
        Some(layout) => layout.layout == MASTER,
        None => page.id != MASTER && page.layout == MASTER && deck.layout(&page.id).is_some(),
    };
    if follows { deck.layout(MASTER) } else { None }
}

/// What a slide or layout shows that is not its own.
pub struct Inherited<'a> {
    /// Objects of the master, then of the layout, from back to front. They
    /// lie beneath the slide's own.
    pub shared: Vec<&'a Element>,
    /// The slide's background, or the first one its layout or the master
    /// sets when the slide leaves it to them.
    pub background: &'a Background,
}

pub fn inherited<'a>(deck: &'a Deck, page: &'a Slide) -> Inherited<'a> {
    let layout = layout_of(deck, page);
    let master = master_of(deck, page);
    let mut shared: Vec<&Element> = Vec::new();
    if let Some(master) = master {
        shared.extend(master.elements.iter().filter(|e| presents(e)));
    }
    if let Some(layout) = layout {
        shared.extend(layout.elements.iter().filter(|e| !e.placeholder && presents(e)));
    }
    let background = [Some(page), layout, master]
        .into_iter()
        .flatten()
        .map(|s| &s.background)
        .find(|b| b.kind != "theme")
        .unwrap_or(&page.background);
    Inherited { shared, background }
}

/// Whether an object has something to present. Empty text boxes and
/// pictures are prompts of the editor.
fn presents(el: &Element) -> bool {
    match &el.content {
        Content::Text(t) => !t.text.is_empty() || t.references.is_some(),
        Content::Image(i) => !i.src.is_empty(),
        Content::Video(v) => !v.src.is_empty(),
        Content::Embed(e) => !e.url.is_empty(),
        _ => true,
    }
}

fn auto_height(el: &Element) -> bool {
    matches!(&el.content, Content::Text(t) if t.text.style.auto_height)
}

/// Whether two objects stand in the same place. The height of a text box
/// that fits its text is measured, not chosen.
fn same_geometry(a: &Element, b: &Element) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.rotation, b.rotation) && (auto_height(a) || near(a.h, b.h))
}

fn same_style(a: &Element, b: &Element) -> bool {
    a.style == b.style && a.opacity == b.opacity && a.content.text().map(|t| &t.style) == b.content.text().map(|t| &t.style)
}

/// Gives a slide's object what it takes from its placeholder.
fn follow(el: &mut Element, placeholder: &Element) {
    let Some(inherit) = el.inherit.clone() else { return };
    if !inherit.own_style {
        el.style = placeholder.style.clone();
        el.opacity = placeholder.opacity;
        if let (Some(text), Some(from)) = (el.content.text_mut(), placeholder.content.text()) {
            text.style = from.style.clone();
            text.placeholder = from.placeholder.clone();
        }
    }
    if !inherit.own_geometry {
        el.x = placeholder.x;
        el.y = placeholder.y;
        el.w = placeholder.w;
        el.rotation = placeholder.rotation;
        if !auto_height(el) {
            el.h = placeholder.h;
        }
    }
}

/// A slide's own copy of a placeholder.
fn instantiate(placeholder: &Element) -> Element {
    let mut el = placeholder.clone();
    el.reidentify();
    el.placeholder = false;
    el.locked = false;
    el.group = None;
    el.inherit = Some(Inherit {
        from: placeholder.id.clone(),
        ..Default::default()
    });
    el
}

fn placeholders(layout: &Slide) -> impl Iterator<Item = &Element> {
    layout.elements.iter().filter(|e| e.placeholder)
}

fn role(el: &Element) -> &str {
    match &el.content {
        Content::Text(t) => &t.text.style.role,
        _ => "",
    }
}

/// The layout new slides get when none (or an unknown one) is asked for.
fn fallback(deck: &Deck) -> Option<&Slide> {
    deck.layout("blank").or_else(|| deck.layouts.iter().find(|l| l.id != MASTER))
}

/// A new slide made from a layout: one of the presentation's own, or a
/// built-in one while it has none.
pub fn new_slide(deck: &Deck, layout: &str) -> Slide {
    if deck.layouts.is_empty() {
        return layouts::new_slide(layout, deck.width, deck.height);
    }
    let Some(layout) = deck.layout(layout).filter(|l| l.id != MASTER).or_else(|| fallback(deck)) else {
        return Slide {
            layout: String::new(),
            ..Default::default()
        };
    };
    Slide {
        layout: layout.id.clone(),
        elements: placeholders(layout).map(instantiate).collect(),
        ..Default::default()
    }
}

/// Gives the presentation layouts of its own: a master and the built-in
/// layouts, with every slide tied to the layout it was made from. Slides
/// look as they did; what differs from the layout counts as the slide's own.
pub fn adopt(deck: &mut Deck) {
    if !deck.layouts.is_empty() {
        return;
    }
    deck.layouts.push(Slide {
        id: MASTER.into(),
        name: "Master".into(),
        layout: String::new(),
        ..Default::default()
    });
    for info in layouts::LAYOUTS {
        let mut elements = layouts::layout_elements(info.id, deck.width, deck.height);
        for el in &mut elements {
            el.placeholder = true;
        }
        deck.layouts.push(Slide {
            id: info.id.into(),
            name: info.name.into(),
            layout: MASTER.into(),
            elements,
            ..Default::default()
        });
    }
    let Deck { layouts, slides, .. } = deck;
    // Which object of each slide is the copy of which placeholder.
    let mut copies: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    for (s, slide) in slides.iter_mut().enumerate() {
        let layout = match layouts.iter().find(|l| l.id == slide.layout && l.id != MASTER) {
            Some(layout) => layout,
            None => {
                slide.layout = "blank".into();
                continue;
            }
        };
        let mut taken = HashSet::new();
        for p in placeholders(layout) {
            let found = slide
                .elements
                .iter()
                .position(|e| e.kind() == p.kind() && role(e) == role(p) && !taken.contains(&e.id));
            if let Some(e) = found {
                taken.insert(slide.elements[e].id.clone());
                copies.entry(p.id.clone()).or_default().push((s, e));
            }
        }
    }
    // The built-in layouts are a guess at what the slides look like. Where
    // the slides agree on something else (a theme reset their paragraphs,
    // the page changed shape, all titles were restyled), the layout is what
    // they show: or every slide would count as changed, and no later edit
    // of the layout would reach any.
    for p in layouts.iter_mut().flat_map(|l| &mut l.elements).filter(|p| p.placeholder) {
        let Some(found) = copies.get(&p.id) else { continue };
        let els: Vec<&Element> = found.iter().map(|&(s, e)| &slides[s].elements[e]).collect();
        if let Some(model) = prevailing(&els, p, same_style) {
            let model = model.clone();
            p.style = model.style.clone();
            p.opacity = model.opacity;
            if let (Some(text), Some(from)) = (p.content.text_mut(), model.content.text()) {
                // The prompt stays the layout's own.
                let prompt = std::mem::take(&mut text.placeholder);
                text.style = from.style.clone();
                text.placeholder = prompt;
            }
        }
        let els: Vec<&Element> = found.iter().map(|&(s, e)| &slides[s].elements[e]).collect();
        if let Some(model) = prevailing(&els, p, same_geometry) {
            let (x, y, w, h, rotation, fits) = (model.x, model.y, model.w, model.h, model.rotation, auto_height(model));
            (p.x, p.y, p.w, p.rotation) = (x, y, w, rotation);
            if !fits {
                p.h = h;
            }
        }
    }
    for p in layouts.iter().flat_map(placeholders) {
        for &(s, e) in copies.get(&p.id).into_iter().flatten() {
            let el = &mut slides[s].elements[e];
            el.inherit = Some(Inherit {
                from: p.id.clone(),
                own_geometry: !same_geometry(el, p),
                own_style: !same_style(el, p),
            });
        }
    }
}

/// The object most of `els` are like (by `same`), when at least two are and
/// more than are like the placeholder itself. `None`: the placeholder stands.
fn prevailing<'a>(els: &[&'a Element], placeholder: &Element, same: fn(&Element, &Element) -> bool) -> Option<&'a Element> {
    let like_placeholder = els.iter().filter(|e| same(e, placeholder)).count();
    let mut best: Option<(&Element, usize)> = None;
    let mut counted: Vec<&Element> = Vec::new();
    for &el in els {
        if same(el, placeholder) || counted.iter().any(|c| same(c, el)) {
            continue;
        }
        counted.push(el);
        let n = els.iter().filter(|e| same(e, el)).count();
        if best.is_none_or(|(_, most)| n > most) {
            best = Some((el, n));
        }
    }
    best.filter(|&(_, n)| n >= 2 && n > like_placeholder).map(|(el, _)| el)
}

/// A new layout: a copy of `from`, or an empty one that shows the master.
/// Returns its id.
pub fn add_layout(deck: &mut Deck, from: Option<&str>, name: &str) -> anyhow::Result<String> {
    adopt(deck);
    anyhow::ensure!(deck.layouts.len() < MAX_LAYOUTS, n_("This presentation has too many layouts"));
    let mut layout = match from {
        Some(id) => {
            anyhow::ensure!(id != MASTER, "The master cannot be duplicated");
            let mut copy = deck.layout(id).ok_or_else(|| anyhow::anyhow!("layout not found"))?.clone();
            for el in &mut copy.elements {
                el.reidentify();
            }
            crate::groups::reidentify(&mut copy.elements);
            copy.comments.clear();
            copy
        }
        None => Slide {
            layout: MASTER.into(),
            ..Default::default()
        },
    };
    layout.id = new_id("l");
    layout.name = name.trim().chars().take(MAX_NAME).collect();
    let id = layout.id.clone();
    let at = from
        .and_then(|id| deck.layouts.iter().position(|l| l.id == id))
        .map_or(deck.layouts.len(), |i| i + 1);
    deck.layouts.insert(at, layout);
    Ok(id)
}

/// Deletes a layout no slide uses. The master stays.
pub fn delete_layout(deck: &mut Deck, id: &str) -> anyhow::Result<()> {
    anyhow::ensure!(id != MASTER, "The master cannot be deleted");
    anyhow::ensure!(deck.layout(id).is_some(), "layout not found");
    anyhow::ensure!(
        !deck.slides.iter().any(|s| s.layout == id),
        n_("Slides use this layout. Give them another layout first.")
    );
    anyhow::ensure!(
        deck.layouts.iter().filter(|l| l.id != MASTER).count() > 1,
        n_("A presentation needs at least one layout")
    );
    deck.layouts.retain(|l| l.id != id);
    Ok(())
}

/// Moves a slide to another layout. What its placeholders hold goes to the
/// matching placeholders of the new layout (a title stays a title), which
/// place it; placeholders left over stay on the slide if they hold
/// something. Style the slide gave its objects is kept.
pub fn set_layout(deck: &mut Deck, slide_id: &str, layout_id: &str) -> anyhow::Result<()> {
    adopt(deck);
    anyhow::ensure!(layout_id != MASTER, "layout not found");
    let layout = deck.layout(layout_id).ok_or_else(|| anyhow::anyhow!("layout not found"))?.clone();
    let slide = deck.slide_mut(slide_id).ok_or_else(|| anyhow::anyhow!("slide not found"))?;
    // Already there: what the slide changed stays changed (Reset to Layout
    // is what gives it back).
    if slide.layout == layout.id {
        return Ok(());
    }
    let before = slide.elements.clone();
    let mut free: Vec<String> = slide.elements.iter().filter(|e| e.inherit.is_some()).map(|e| e.id.clone()).collect();
    let mut added = Vec::new();
    // A title goes to a title; then what is left to anything of its kind.
    let mut matched: HashMap<String, String> = HashMap::new();
    for exact in [true, false] {
        for p in placeholders(&layout).filter(|p| !matched.contains_key(&p.id)).collect::<Vec<_>>() {
            let found = free
                .iter()
                .position(|id| slide.element(id).is_some_and(|e| e.kind() == p.kind() && (!exact || role(e) == role(p))));
            if let Some(i) = found {
                matched.insert(p.id.clone(), free.remove(i));
            }
        }
    }
    for p in placeholders(&layout) {
        match matched.get(&p.id).and_then(|id| slide.element_mut(id)) {
            Some(el) => {
                let own_style = el.inherit.as_ref().is_some_and(|i| i.own_style);
                el.inherit = Some(Inherit {
                    from: p.id.clone(),
                    own_geometry: false,
                    own_style,
                });
                follow(el, p);
            }
            None => added.push(instantiate(p)),
        }
    }
    // Placeholders of the old layout the new one has no place for.
    slide.elements.retain(|e| !free.contains(&e.id) || presents(e));
    for el in &mut slide.elements {
        if free.contains(&el.id) {
            el.inherit = None;
        }
    }
    slide.elements.extend(added);
    slide.layout = layout.id.clone();
    crate::groups::reconcile(slide, &before);
    Ok(())
}

/// Puts objects of a slide back where and how their layout has them. With
/// no ids: every object that came from the layout, and the placeholders the
/// slide lost come back.
pub fn reset(deck: &mut Deck, slide_id: &str, ids: &[String]) -> anyhow::Result<()> {
    let layout = deck
        .slide(slide_id)
        .and_then(|s| layout_of(deck, s))
        .ok_or_else(|| anyhow::anyhow!("The slide has no layout"))?
        .clone();
    let slide = deck.slide_mut(slide_id).ok_or_else(|| anyhow::anyhow!("slide not found"))?;
    let before = slide.elements.clone();
    for el in &mut slide.elements {
        if !ids.is_empty() && !ids.contains(&el.id) {
            continue;
        }
        let Some(inherit) = &mut el.inherit else { continue };
        let Some(p) = layout.element(&inherit.from) else { continue };
        inherit.own_geometry = false;
        inherit.own_style = false;
        follow(el, p);
    }
    if ids.is_empty() {
        let present: HashSet<&str> = slide.elements.iter().filter_map(|e| e.inherit.as_ref()).map(|i| i.from.as_str()).collect();
        let missing: Vec<Element> = placeholders(&layout).filter(|p| !present.contains(p.id.as_str())).map(instantiate).collect();
        slide.elements.extend(missing);
    }
    crate::groups::reconcile(slide, &before);
    Ok(())
}

/// After an edit of slides: an object that was moved or restyled on its
/// slide keeps that from now on, whatever its layout does.
pub fn track_overrides(before: &Deck, after: &mut Deck) {
    for slide in &mut after.slides {
        let Some(old) = before.slide(&slide.id) else { continue };
        if old.elements == slide.elements {
            continue;
        }
        for el in &mut slide.elements {
            if el.inherit.is_none() {
                continue;
            }
            let Some(was) = old.element(&el.id).filter(|e| e.inherit.is_some()) else {
                continue;
            };
            let (moved, restyled) = (!same_geometry(el, was), !same_style(el, was));
            if let Some(inherit) = &mut el.inherit {
                inherit.own_geometry |= moved;
                inherit.own_style |= restyled;
            }
        }
    }
}

/// After an edit of layouts: slides follow the placeholders that changed.
/// A placeholder that is gone (deleted, or no longer one) lets go of its
/// copies; those that hold nothing go with it.
pub fn propagate(before: &Deck, after: &mut Deck) {
    if before.layouts == after.layouts {
        return;
    }
    let Deck { layouts, slides, .. } = after;
    for layout in layouts.iter().filter(|l| before.layout(&l.id) != Some(*l)) {
        let old = before.layout(&layout.id);
        for slide in slides.iter_mut().filter(|s| s.layout == layout.id) {
            let snapshot = slide.elements.clone();
            let mut gone = Vec::new();
            for el in &mut slide.elements {
                let Some(inherit) = &el.inherit else { continue };
                match layout.element(&inherit.from).filter(|p| p.placeholder) {
                    Some(p) => {
                        if old.and_then(|o| o.element(&p.id)) != Some(p) {
                            follow(el, p);
                        }
                    }
                    None => {
                        el.inherit = None;
                        if !presents(el) {
                            gone.push(el.id.clone());
                        }
                    }
                }
            }
            slide.elements.retain(|e| !gone.contains(&e.id));
            if slide.elements != snapshot {
                crate::groups::reconcile(slide, &snapshot);
            }
        }
    }
}

/// Keeps what ties slides to layouts valid, also in files written by hand
/// and for slides pasted from another presentation.
pub fn normalize(deck: &mut Deck) {
    if deck.layouts.is_empty() {
        for el in deck.slides.iter_mut().flat_map(|s| &mut s.elements) {
            el.placeholder = false;
            el.inherit = None;
        }
        return;
    }
    deck.layouts.truncate(MAX_LAYOUTS);
    let has_master = deck.layouts.iter().any(|l| l.id == MASTER);
    for layout in &mut deck.layouts {
        let is_master = layout.id == MASTER;
        layout.layout = if has_master && !is_master && layout.layout == MASTER {
            MASTER.into()
        } else {
            String::new()
        };
        layout.nested = false;
        layout.hidden = false;
        layout.name = layout.name.trim().chars().take(MAX_NAME).collect();
        if layout.name.is_empty() {
            layout.name = if is_master { "Master".into() } else { "Layout".into() };
        }
        for el in &mut layout.elements {
            el.inherit = None;
            // Everything on the master shows on every slide.
            el.placeholder &= !is_master;
        }
    }
    // A slide pasted from another presentation, of a layout this one does
    // not have: it takes the plain layout here, and with it the master.
    let plain = fallback(deck).map(|l| l.id.clone());
    let Deck { layouts, slides, .. } = deck;
    let known: HashMap<&str, HashSet<&str>> = layouts
        .iter()
        .filter(|l| l.id != MASTER)
        .map(|l| (l.id.as_str(), placeholders(l).map(|p| p.id.as_str()).collect()))
        .collect();
    for slide in slides {
        slide.name.clear();
        if !known.contains_key(slide.layout.as_str())
            && let Some(plain) = &plain
        {
            slide.layout = plain.clone();
        }
        let ids = known.get(slide.layout.as_str());
        for el in &mut slide.elements {
            el.placeholder = false;
            if el.inherit.as_ref().is_some_and(|i| !ids.is_some_and(|ids| ids.contains(i.from.as_str()))) {
                el.inherit = None;
            }
        }
    }
}

/// The deck as slides that stand alone: each with the objects and the
/// background it shows, and no layouts. For formats that have no layouts of
/// ours to follow (PowerPoint export).
pub fn flatten(deck: &Deck) -> Deck {
    let mut out = deck.clone();
    if deck.layouts.is_empty() {
        return out;
    }
    for (slide, source) in out.slides.iter_mut().zip(&deck.slides) {
        let inherited = inherited(deck, source);
        slide.background = inherited.background.clone();
        let mut elements: Vec<Element> = inherited
            .shared
            .into_iter()
            .map(|e| {
                let mut copy = e.clone();
                copy.id = new_id("e");
                copy.placeholder = false;
                copy.build = Build::default();
                copy.group = None;
                copy
            })
            .collect();
        elements.append(&mut slide.elements);
        slide.elements = elements;
    }
    out.layouts.clear();
    for el in out.slides.iter_mut().flat_map(|s| &mut s.elements) {
        el.inherit = None;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{self, Op};
    use serde_json::json;

    fn deck() -> Deck {
        let mut d = Deck::default();
        for layout in ["title", "title-content", "two-column"] {
            d.slides.push(layouts::new_slide(layout, d.width, d.height));
        }
        d
    }

    fn op(value: serde_json::Value) -> Op {
        serde_json::from_value(value).unwrap()
    }

    fn text(el: &mut Element, html: &str) {
        el.content.text_mut().unwrap().html = html.into();
    }

    #[test]
    fn adopting_layouts_changes_no_slide_and_ties_each_to_its_layout() {
        let mut d = deck();
        d.slides[1].elements[0].x += 40.0;
        d.slides[1].elements[1].content.text_mut().unwrap().style.color = "#ff0000".into();
        d.slides[2].layout = "something else".into();
        let before = d.clone();
        ops::apply(&mut d, op(json!({"op": "adoptLayouts"}))).unwrap();
        assert_eq!(d.layouts[0].id, MASTER);
        assert_eq!(d.layouts.len(), layouts::LAYOUTS.len() + 1);
        assert!(d.layouts[1..].iter().all(|l| l.layout == MASTER && l.elements.iter().all(|e| e.placeholder)));
        // Slides are as they were, but for what ties them to their layouts.
        let mut untied = d.clone();
        untied.layouts.clear();
        untied.normalize();
        untied.slides[2].layout = "something else".into();
        assert_eq!(untied, before);
        let flags = |s: &Slide| {
            s.elements
                .iter()
                .map(|e| e.inherit.as_ref().map(|i| (i.own_geometry, i.own_style)))
                .collect::<Vec<_>>()
        };
        assert_eq!(flags(&d.slides[0]), [Some((false, false)), Some((false, false))]);
        assert_eq!(flags(&d.slides[1]), [Some((true, false)), Some((false, true))]);
        assert_eq!((d.slides[2].layout.as_str(), flags(&d.slides[2])), ("blank", vec![None, None, None]));
        // Adopting again changes nothing.
        let once = d.clone();
        ops::apply(&mut d, op(json!({"op": "adoptLayouts"}))).unwrap();
        assert_eq!(d, once);
    }

    #[test]
    fn placeholder_changes_reach_slides_that_have_not_overridden_them() {
        let mut d = deck();
        d.slides.push(layouts::new_slide("title-content", d.width, d.height));
        adopt(&mut d);
        let layout = d.layout("title-content").unwrap().clone();
        let title = layout.elements[0].id.clone();
        // The second slide's title is moved by hand; the last one's recolored.
        let (s1, s3) = (d.slides[1].id.clone(), d.slides[3].id.clone());
        let t1 = d.slides[1].elements[0].id.clone();
        let t3 = d.slides[3].elements[0].id.clone();
        ops::apply(
            &mut d,
            op(json!({"op": "updateElements", "slide": s1, "updates": [{"id": t1, "patch": {"x": 300}}]})),
        )
        .unwrap();
        ops::apply(
            &mut d,
            op(json!({"op": "updateElements", "slide": s3, "updates": [{"id": t3, "patch": {"content": {"style": {"color": "#00ff00"}}}}]})),
        )
        .unwrap();
        assert_eq!(
            d.slides[1].elements[0].inherit.as_ref().map(|i| (i.own_geometry, i.own_style)),
            Some((true, false))
        );
        assert_eq!(
            d.slides[3].elements[0].inherit.as_ref().map(|i| (i.own_geometry, i.own_style)),
            Some((false, true))
        );
        // Typing in a placeholder is no override.
        let body = d.slides[3].elements[1].id.clone();
        ops::apply(
            &mut d,
            op(json!({"op": "updateElements", "slide": s3, "updates": [{"id": body, "patch": {"content": {"html": "<p>Text</p>"}}}]})),
        )
        .unwrap();
        assert_eq!(
            d.slides[3].elements[1].inherit.as_ref().map(|i| (i.own_geometry, i.own_style)),
            Some((false, false))
        );

        ops::apply(
            &mut d,
            op(json!({"op": "updateElements", "slide": "title-content", "updates": [
                {"id": title, "patch": {"x": 10, "y": 20, "content": {"style": {"color": "#0000ff", "fontSize": 70}, "placeholder": "Headline"}}}
            ]})),
        )
        .unwrap();
        let look = |s: &Slide| {
            let t = s.elements[0].content.text().unwrap();
            (
                s.elements[0].x,
                s.elements[0].y,
                t.style.color.clone(),
                t.style.font_size,
                t.placeholder.clone(),
            )
        };
        assert_eq!(look(&d.slides[1]), (300.0, layout.elements[0].y, "#0000ff".into(), 70.0, "Headline".into()));
        assert_eq!(look(&d.slides[3]).0, 10.0);
        assert_eq!(
            (look(&d.slides[3]).2.as_str(), look(&d.slides[3]).3),
            ("#00ff00", layout.elements[0].content.text().unwrap().style.font_size)
        );
        // Other layouts' slides are untouched, and one undo step takes it all back.
        assert_eq!(d.slides[0].elements[0].x, layouts::new_slide("title", d.width, d.height).elements[0].x);
    }

    #[test]
    fn resetting_gives_an_object_back_to_its_layout() {
        let mut d = deck();
        adopt(&mut d);
        let slide = d.slides[1].id.clone();
        let (title, body) = (d.slides[1].elements[0].id.clone(), d.slides[1].elements[1].id.clone());
        ops::apply(
            &mut d,
            op(json!({"op": "updateElements", "slide": slide, "updates": [{"id": title, "patch": {"x": 300, "opacity": 0.5}}]})),
        )
        .unwrap();
        ops::apply(&mut d, op(json!({"op": "deleteElements", "slide": slide, "ids": [body]}))).unwrap();
        ops::apply(&mut d, op(json!({"op": "resetToLayout", "slide": slide, "ids": [title]}))).unwrap();
        let layout = d.layout("title-content").unwrap().clone();
        assert_eq!((d.slides[1].elements[0].x, d.slides[1].elements[0].opacity), (layout.elements[0].x, 1.0));
        assert_eq!(d.slides[1].elements.len(), 1, "resetting one object brings none back");
        ops::apply(&mut d, op(json!({"op": "resetToLayout", "slide": slide, "ids": []}))).unwrap();
        assert_eq!(d.slides[1].elements.len(), 2);
        assert_eq!(d.slides[1].elements[1].inherit.as_ref().unwrap().from, layout.elements[1].id);
        assert!(ops::apply(&mut d, op(json!({"op": "resetToLayout", "slide": "title-content", "ids": []}))).is_err());
    }

    #[test]
    fn changing_layout_keeps_content_and_places_it_anew() {
        let mut d = deck();
        let slide = d.slides[1].id.clone();
        text(&mut d.slides[1].elements[0], "<p>My title</p>");
        text(&mut d.slides[1].elements[1], "<p>My text</p>");
        d.slides[1].elements[1].content.text_mut().unwrap().style.color = "#ff0000".into();
        // Without layouts of its own yet, the presentation adopts them first.
        ops::apply(&mut d, op(json!({"op": "setSlideLayout", "ids": [slide], "layout": "two-column"}))).unwrap();
        let layout = d.layout("two-column").unwrap().clone();
        let s = &d.slides[1];
        assert_eq!(s.layout, "two-column");
        let html: Vec<&str> = s.elements.iter().map(|e| e.content.text().unwrap().html.as_str()).collect();
        assert_eq!(html, ["<p>My title</p>", "<p>My text</p>", ""]);
        assert_eq!((s.elements[1].x, s.elements[1].w), (layout.elements[1].x, layout.elements[1].w));
        assert_eq!(s.elements[1].content.text().unwrap().style.color, "#ff0000", "the slide's own style is kept");
        assert_eq!(s.elements[2].inherit.as_ref().unwrap().from, layout.elements[2].id);

        // To a layout with fewer placeholders: filled ones stay, empty ones go.
        ops::apply(&mut d, op(json!({"op": "setSlideLayout", "ids": [slide], "layout": "title-only"}))).unwrap();
        let s = &d.slides[1];
        let html: Vec<&str> = s.elements.iter().map(|e| e.content.text().unwrap().html.as_str()).collect();
        assert_eq!(html, ["<p>My title</p>", "<p>My text</p>"]);
        assert!(s.elements[0].inherit.is_some() && s.elements[1].inherit.is_none());
        assert!(ops::apply(&mut d, op(json!({"op": "setSlideLayout", "ids": [slide], "layout": "master"}))).is_err());
        assert!(ops::apply(&mut d, op(json!({"op": "setSlideLayout", "ids": [slide], "layout": "nope"}))).is_err());
    }

    #[test]
    fn new_slides_come_from_the_presentations_layouts() {
        let mut d = deck();
        adopt(&mut d);
        let p = d.layout("title-only").unwrap().elements[0].id.clone();
        ops::apply(
            &mut d,
            op(json!({"op": "updateElements", "slide": "title-only", "updates": [{"id": p, "patch": {"y": 300}}]})),
        )
        .unwrap();
        let out = ops::apply(&mut d, op(json!({"op": "addSlide", "after": null, "layout": "title-only"}))).unwrap();
        let slide = d.slide(&out.created[0]).unwrap();
        assert_eq!((slide.layout.as_str(), slide.elements[0].y), ("title-only", 300.0));
        assert!(!slide.elements[0].placeholder && slide.elements[0].inherit.as_ref().unwrap().from == p);
        // A layout of its own, copied from another.
        let out = ops::apply(&mut d, op(json!({"op": "addLayout", "from": "title-only", "name": " Cover "}))).unwrap();
        let id = out.created[0].clone();
        let copy = d.layout(&id).unwrap();
        assert_eq!((copy.name.as_str(), copy.elements.len(), copy.elements[0].placeholder), ("Cover", 1, true));
        assert_ne!(copy.elements[0].id, p);
        let position = d.layouts.iter().position(|l| l.id == id).unwrap();
        assert_eq!(d.layouts[position - 1].id, "title-only");
        let out = ops::apply(&mut d, op(json!({"op": "addSlide", "after": null, "layout": id}))).unwrap();
        assert!(ops::apply(&mut d, op(json!({"op": "deleteLayout", "id": id}))).is_err(), "in use");
        ops::apply(&mut d, op(json!({"op": "deleteSlides", "ids": out.created}))).unwrap();
        ops::apply(&mut d, op(json!({"op": "deleteLayout", "id": id}))).unwrap();
        assert!(d.layout(&id).is_none());
        assert!(ops::apply(&mut d, op(json!({"op": "deleteLayout", "id": "master"}))).is_err());
    }

    #[test]
    fn slides_show_what_master_and_layout_share() {
        let mut d = deck();
        adopt(&mut d);
        let logo = Element {
            name: "Logo".into(),
            content: Content::Shape(ShapeContent::default()),
            ..Default::default()
        };
        let band = Element {
            name: "Band".into(),
            content: Content::Shape(ShapeContent::default()),
            ..Default::default()
        };
        let prompt = Element::default();
        d.layouts[0].elements.push(logo.clone());
        d.layouts[0].background.kind = "color".into();
        d.layouts[0].background.color = "#111111".into();
        let i = d.layouts.iter().position(|l| l.id == "title-content").unwrap();
        d.layouts[i].elements.insert(0, band.clone());
        d.layouts[i].elements.push(prompt);
        d.normalize();
        let shared = |s: &Slide| inherited(&d, s).shared.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(shared(&d.slides[1]), ["Logo", "Band"], "an empty text box is only a prompt");
        assert_eq!(shared(&d.slides[0]), ["Logo"]);
        assert_eq!(shared(&d.layouts[i]), ["Logo"]);
        assert!(shared(&d.layouts[0]).is_empty());
        assert_eq!(inherited(&d, &d.slides[1]).background.color, "#111111");
        // A slide's or a layout's own background wins; a layout can leave the master.
        let mut own = d.clone();
        own.layouts[i].background.kind = "gradient".into();
        own.layouts[i].layout = String::new();
        own.normalize();
        assert_eq!(inherited(&own, &own.slides[1]).background.kind, "gradient");
        assert_eq!(inherited(&own, &own.slides[1]).shared.len(), 1);
        own.slides[1].background.kind = "color".into();
        assert_eq!(inherited(&own, &own.slides[1]).background.kind, "color");

        let flat = flatten(&d);
        assert!(flat.layouts.is_empty());
        let names: Vec<&str> = flat.slides[1].elements.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Logo", "Band", "Title", "Text"]);
        assert_eq!(flat.slides[1].background.color, "#111111");
        assert!(flat.slides.iter().flat_map(|s| &s.elements).all(|e| e.inherit.is_none() && !e.placeholder));
        let mut ids: Vec<&str> = flat.slides[1].elements.iter().map(|e| e.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn a_placeholder_that_goes_lets_go_of_its_copies() {
        let mut d = deck();
        adopt(&mut d);
        text(&mut d.slides[2].elements[1], "<p>Kept</p>");
        let layout = d.layout("two-column").unwrap().clone();
        let ids: Vec<String> = layout.elements[1..].iter().map(|e| e.id.clone()).collect();
        ops::apply(&mut d, op(json!({"op": "deleteElements", "slide": "two-column", "ids": ids}))).unwrap();
        let s = &d.slides[2];
        assert_eq!(s.elements.len(), 2, "the empty copy went with its placeholder");
        assert!(s.elements[0].inherit.is_some() && s.elements[1].inherit.is_none());
        assert_eq!(s.elements[1].content.text().unwrap().html, "<p>Kept</p>");
        // The same when a placeholder becomes an object every slide shows.
        let title = layout.elements[0].id.clone();
        ops::apply(
            &mut d,
            op(json!({"op": "updateElements", "slide": "two-column", "updates": [{"id": title, "patch": {"placeholder": false}}]})),
        )
        .unwrap();
        assert_eq!(d.slides[2].elements.len(), 1);
        assert!(d.slides[2].elements[0].inherit.is_none());
    }

    #[test]
    fn older_readers_and_foreign_slides_are_safe() {
        // A presentation without layouts writes none of the new fields.
        let d = deck();
        let json = serde_json::to_string(&d).unwrap();
        for field in ["layouts", "inherit", "placeholder\":true", "\"name\":\"\"", "bibliography", "comments"] {
            assert!(!json.contains(field), "{field}");
        }
        // Pasted from a presentation with other layouts: ties that lead nowhere are cut.
        let mut d = deck();
        adopt(&mut d);
        // A logo on the master, to see who shows it.
        ops::apply(
            &mut d,
            op(json!({"op": "addElement", "slide": "master", "kind": "shape", "variant": "ellipse"})),
        )
        .unwrap();
        let mut foreign = d.slides[1].duplicate();
        foreign.elements[0].inherit.as_mut().unwrap().from = "e-elsewhere".into();
        foreign.elements[1].placeholder = true;
        foreign.name = "Not a layout".into();
        d.slides.push(foreign);
        let mut stray = d.slides[0].duplicate();
        stray.layout = "gone".into();
        d.slides.push(stray);
        d.normalize();
        assert!(d.slides[3].elements[0].inherit.is_none() && d.slides[3].elements[1].inherit.is_some());
        assert!(!d.slides[3].elements[1].placeholder && d.slides[3].name.is_empty());
        // A layout this presentation does not have: the slide keeps its
        // objects as its own and takes the plain layout, master included.
        assert!(d.slides[4].elements.iter().all(|e| e.inherit.is_none()));
        assert_eq!(d.slides[4].layout, "blank");
        assert_eq!(inherited(&d, &d.slides[4]).shared.len(), 1);
        assert!(ops::apply(&mut d.clone(), op(json!({"op": "resetToLayout", "slide": d.slides[4].id, "ids": []}))).is_ok());
        // Round trip.
        let back: Deck = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(back, d);
    }
}
