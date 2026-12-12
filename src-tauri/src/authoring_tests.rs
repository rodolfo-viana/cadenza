//! References, layouts, comments and versions through the same operations,
//! document, package and renderer the editor uses.
use std::path::Path;

use crate::{
    document::Document,
    layouts,
    model::*,
    ops::{self, Op},
    package,
    render::{self, Ctx, Mode},
};
use serde_json::{Value, json};

const BIB: &str = r#"
@article{vaswani2017, author = {Vaswani, Ashish and Shazeer, Noam and others}, title = {Attention is all you need},
  journal = {NeurIPS}, year = 2017}
@inproceedings{devlin2019, author = {Jacob Devlin and Ming-Wei Chang}, title = {{BERT}}, booktitle = {NAACL}, year = {2019}}
"#;

fn op(value: Value) -> Op {
    serde_json::from_value(value).unwrap()
}

fn apply(d: &mut Deck, value: Value) -> anyhow::Result<ops::OpOutcome> {
    ops::apply(d, op(value))
}

fn ctx(mode: Mode) -> Ctx<'static> {
    Ctx {
        mode,
        asset_url: &|name: &str| format!("assets/{name}"),
        youtube_host: None,
        cache: Default::default(),
    }
}

fn deck() -> Deck {
    let mut d = Deck::default();
    for layout in ["title", "title-content", "title-content"] {
        d.slides.push(layouts::new_slide(layout, d.width, d.height));
    }
    d
}

fn set_text(d: &mut Deck, slide: usize, element: usize, html: &str) {
    let (s, e) = (d.slides[slide].id.clone(), d.slides[slide].elements[element].id.clone());
    apply(
        d,
        json!({"op": "updateElements", "slide": s, "updates": [{"id": e, "patch": {"content": {"html": html}}}]}),
    )
    .unwrap();
}

fn new_doc(root: &Path) -> Document {
    Document::new(root, layouts::starter_deck("black", 1280, 720)).unwrap()
}

// -- references ---------------------------------------------------------------

#[test]
fn citations_render_alike_in_the_editor_the_show_and_the_reference_list() {
    let mut d = deck();
    set_text(
        &mut d,
        1,
        1,
        "<p>Transformers [@vaswani2017] and @devlin2019 with $x@y$ and <code>[@devlin2019]</code>.</p>",
    );
    // Without references the text is shown as typed.
    let plain = render::sections(&d, &ctx(Mode::Show));
    assert!(plain.contains("Transformers [@vaswani2017] and @devlin2019"), "{plain}");

    let out = apply(&mut d, json!({"op": "importReferences", "bibtex": BIB})).unwrap();
    assert_eq!(out.created, ["vaswani2017", "devlin2019"]);
    let slide = d.slides[2].id.clone();
    let out = apply(&mut d, json!({"op": "addElement", "slide": slide, "kind": "references"})).unwrap();
    assert_eq!(out.label, "Insert References");
    for mode in [Mode::Editor, Mode::Show, Mode::Export] {
        let html = match mode {
            Mode::Editor => d.slides.iter().map(|s| render::slide_for_editor(&d, s, &ctx(mode)).html).collect::<String>(),
            _ => render::sections(&d, &ctx(mode)),
        };
        assert!(html.contains(r#"Transformers <span class="cz-cite" data-keys="vaswani2017">[1]</span> and <span class="cz-cite" data-keys="devlin2019">Devlin &amp; Chang [2]</span>"#), "{html}");
        assert!(html.contains(r#"<code>[@devlin2019]</code>"#), "code is left alone: {html}");
        assert!(html.contains(r#"data-latex="x@y""#), "math is left alone: {html}");
        assert!(
            html.contains(r#"<span class="cz-ref-n">[1]</span>A. Vaswani, N. Shazeer et al. Attention is all you need. <i>NeurIPS</i>. 2017.</p>"#),
            "{html}"
        );
        assert!(html.contains(r#"<span class="cz-ref-n">[2]</span>J. Devlin, M.-W. Chang. BERT."#), "{html}");
    }
    apply(
        &mut d,
        json!({"op": "updateDeck", "patch": {"bibliography": {"style": "author-year", "entries": []}}}),
    )
    .unwrap();
    assert_eq!(d.bibliography.entries.len(), 2, "the style is a setting; the entries are not");
    let html = render::sections(&d, &ctx(Mode::Show));
    assert!(
        html.contains("(Vaswani et al., 2017)</span> and <span class=\"cz-cite\" data-keys=\"devlin2019\">Devlin &amp; Chang (2019)"),
        "{html}"
    );
    assert!(
        html.contains(r#"<div class="cz-refs cz-refs-author"><p class="cz-ref">Devlin, J., Chang, M.-W. (2019)."#),
        "{html}"
    );
}

#[test]
fn a_reference_list_takes_the_place_of_the_empty_body_box() {
    let mut d = deck();
    apply(&mut d, json!({"op": "adoptLayouts"})).unwrap();
    let slide = d.slides[1].id.clone();
    let body = d.slides[1].elements[1].clone();
    assert!(matches!(&body.content, Content::Text(t) if t.text.is_empty() && t.text.style.role == "body"));
    // The body still asks for text: the list goes there, and the prompt does not stay behind it.
    let out = apply(&mut d, json!({"op": "addElement", "slide": slide, "kind": "references"})).unwrap();
    let s = &d.slides[1];
    assert_eq!(s.elements.len(), 2);
    assert!(s.element(&body.id).is_none());
    let list = s.element(&out.created[0]).unwrap();
    assert_eq!((list.x, list.y, list.w), (body.x, body.y, body.w));
    assert!(matches!(&list.content, Content::Text(t) if t.references.is_some()));
    assert!(list.inherit.is_none(), "the list is the slide's own");
    // Reset to Layout brings the body box back, as for any placeholder a slide lost.
    apply(&mut d, json!({"op": "resetToLayout", "slide": slide, "ids": []})).unwrap();
    assert_eq!(d.slides[1].elements.len(), 3);

    // A body with text keeps its place, and so does one when the list is given its own.
    set_text(&mut d, 2, 1, "<p>Kept</p>");
    let third = d.slides[2].id.clone();
    apply(&mut d, json!({"op": "addElement", "slide": third, "kind": "references"})).unwrap();
    assert_eq!(d.slides[2].elements.len(), 3);
    let first = d.slides[0].id.clone();
    let count = d.slides[0].elements.len();
    apply(
        &mut d,
        json!({"op": "addElement", "slide": first, "kind": "references", "props": {"x": 10, "y": 10}}),
    )
    .unwrap();
    assert_eq!(d.slides[0].elements.len(), count + 1);
}

#[test]
fn an_empty_reference_list_is_a_prompt_in_the_editor_and_nothing_in_the_show() {
    let mut d = deck();
    apply(&mut d, json!({"op": "importReferences", "bibtex": BIB})).unwrap();
    let slide = d.slides[1].id.clone();
    apply(&mut d, json!({"op": "addElement", "slide": slide, "kind": "references"})).unwrap();
    let editor = render::slide_for_editor(&d, &d.slides[1], &ctx(Mode::Editor)).html;
    assert!(editor.contains("cz-reference-list cz-empty") && editor.contains("cz-placeholder"), "{editor}");
    assert!(!render::sections(&d, &ctx(Mode::Show)).contains("cz-reference-list"));
    // Listing every reference needs no citation.
    let list = d.slides[1].elements.last().unwrap().id.clone();
    apply(
        &mut d,
        json!({"op": "updateElements", "slide": slide, "updates": [{"id": list, "patch": {"content": {"references": {"scope": "all"}}}}]}),
    )
    .unwrap();
    assert!(render::sections(&d, &ctx(Mode::Show)).contains("cz-ref-n\">[2]</span>"));
}

#[test]
fn renaming_or_deleting_a_reference_keeps_citations_honest() {
    let mut d = deck();
    apply(&mut d, json!({"op": "importReferences", "bibtex": BIB})).unwrap();
    set_text(&mut d, 1, 1, "<p>[@vaswani2017, p. 3; @devlin2019] and @vaswani2017</p>");
    let before = d.clone();
    let mut entry = serde_json::to_value(d.bibliography.find("vaswani2017").unwrap()).unwrap();
    entry["key"] = json!("attention");
    entry["year"] = json!("2018");
    let out = apply(&mut d, json!({"op": "saveReference", "key": "vaswani2017", "entry": entry})).unwrap();
    assert_eq!((out.label.as_str(), out.created.as_slice()), ("Edit Reference", &["attention".to_string()][..]));
    assert_eq!(
        d.slides[1].elements[1].content.text().unwrap().html,
        "<p>[@attention, p. 3; @devlin2019] and @attention</p>"
    );
    assert_eq!(d.bibliography.find("attention").unwrap().year, "2018");
    // A key that is taken is refused, and nothing changes.
    entry["key"] = json!("devlin2019");
    let unchanged = d.clone();
    assert!(apply(&mut d, json!({"op": "saveReference", "key": "attention", "entry": entry})).is_err());
    assert_eq!(d, unchanged);
    // One undo step is the whole rename (history keeps whole decks).
    assert_ne!(d, before);

    // A new reference without a key gets one from its author and year.
    let out = apply(
        &mut d,
        json!({"op": "saveReference", "entry": {"authors": [{"family": "Devlin", "given": "J."}], "year": "2019", "title": "Another"}}),
    )
    .unwrap();
    assert_eq!(out.created, ["devlin2019a"]);
    apply(&mut d, json!({"op": "deleteReferences", "keys": ["attention"]})).unwrap();
    let html = render::sections(&d, &ctx(Mode::Show));
    assert!(
        html.contains(r#"<span class="cz-cite cz-cite-missing" data-keys="attention devlin2019">[attention?, p. 3; 1]</span>"#),
        "{html}"
    );
    assert!(apply(&mut d, json!({"op": "deleteReferences", "keys": ["nope"]})).is_err());
    assert!(apply(&mut d, json!({"op": "importReferences", "bibtex": "no entries here"})).is_err());
}

#[test]
fn imports_replace_references_with_the_same_key() {
    let mut d = deck();
    apply(&mut d, json!({"op": "importReferences", "bibtex": BIB})).unwrap();
    apply(
        &mut d,
        json!({"op": "importReferences", "bibtex": "@book{devlin2019, title = {Replaced}, year = 2020}\n@misc{new, title = {New}}"}),
    )
    .unwrap();
    let titles: Vec<&str> = d.bibliography.entries.iter().map(|e| e.title.as_str()).collect();
    assert_eq!(titles, ["Attention is all you need", "Replaced", "New"]);
    // What is exported reads back the same.
    let again = crate::bibtex::parse(&crate::bibtex::write(&d.bibliography.entries)).unwrap();
    assert_eq!(again, d.bibliography.entries);
}

// -- layouts ------------------------------------------------------------------

#[test]
fn shared_objects_show_on_every_slide_but_belong_to_the_layout() {
    let mut d = deck();
    apply(&mut d, json!({"op": "adoptLayouts"})).unwrap();
    let out = apply(
        &mut d,
        json!({"op": "addElement", "slide": "master", "kind": "shape", "variant": "ellipse", "props": {"name": "Logo"}}),
    )
    .unwrap();
    let logo = out.created[0].clone();
    apply(
        &mut d,
        json!({"op": "updateElements", "slide": "master", "updates": [{"id": logo, "patch": {"build": {"effect": "fade-in", "order": 1}}}]}),
    )
    .unwrap();
    apply(
        &mut d,
        json!({"op": "updateSlides", "ids": ["master"], "patch": {"background": {"kind": "color", "color": "#102030"}}}),
    )
    .unwrap();
    set_text(&mut d, 0, 0, "<p>Title</p>");

    let editor = render::slide_for_editor(&d, &d.slides[0], &ctx(Mode::Editor));
    assert!(
        editor.html.contains(&format!(r#"class="cz-el cz-shape cz-shared" data-cz-shared="{logo}""#)),
        "{}",
        editor.html
    );
    assert!(!editor.html.contains(&format!(r#"data-cz-id="{logo}""#)));
    assert!(editor.html.starts_with(r#"<div class="cz-bg" style="background:#102030">"#), "{}", editor.html);
    assert_eq!(editor.classes, "has-dark-background");
    // On the master itself it is an object like any other.
    let master = render::slide_for_editor(&d, d.layout("master").unwrap(), &ctx(Mode::Editor));
    assert!(master.html.contains(&format!(r#"data-cz-id="{logo}""#)));

    let show = render::sections(&d, &ctx(Mode::Show));
    assert_eq!(
        show.matches(r#"class="cz-el cz-shape""#).count(),
        3,
        "the logo, on each of three slides: {show}"
    );
    assert_eq!(show.matches(r##"data-background-color="#102030""##).count(), 3);
    assert!(!show.contains("fragment"), "what a layout shares takes no part in a slide's builds");
    assert!(!show.contains(r#"id="master""#), "layouts are not slides of the show");
    // Undo takes a layout edit back from every slide at once.
    let before = d.clone();
    apply(&mut d, json!({"op": "deleteElements", "slide": "master", "ids": [logo]})).unwrap();
    assert!(!render::sections(&d, &ctx(Mode::Show)).contains("cz-shape"));
    assert_eq!(render::sections(&before, &ctx(Mode::Show)), show);
}

#[test]
fn layouts_survive_saving_and_resizing_and_measured_heights_are_no_override() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = new_doc(dir.path());
    doc.apply(op(json!({"op": "adoptLayouts"})), None).unwrap();
    assert!(doc.is_dirty() && doc.history.undo_label() == Some("Edit Layouts"));
    let slide = doc.deck.slides[0].id.clone();
    let title = doc.deck.slides[0].elements[0].id.clone();
    // The editor reports the measured height of a text box: not an edit.
    doc.apply_untracked(op(
        json!({"op": "updateElements", "slide": slide, "updates": [{"id": title, "patch": {"h": 97}}]}),
    ))
    .unwrap();
    assert_eq!(doc.deck.slides[0].elements[0].inherit.as_ref().map(|i| i.own_geometry), Some(false));
    let placeholder = doc.deck.layout("title").unwrap().elements[0].id.clone();
    doc.apply(
        op(json!({"op": "updateElements", "slide": "title", "updates": [{"id": placeholder, "patch": {"x": 200, "content": {"style": {"align": "left"}}}}]})),
        None,
    )
    .unwrap();
    assert_eq!(doc.deck.slides[0].elements[0].x, 200.0);
    doc.apply(op(json!({"op": "resizeDeck", "width": 1920, "height": 1080})), None).unwrap();
    assert_eq!(doc.deck.slides[0].elements[0].x, doc.deck.layout("title").unwrap().elements[0].x);
    assert_eq!(
        doc.deck.slides[0].elements[0].inherit.as_ref().map(|i| (i.own_geometry, i.own_style)),
        Some((false, false))
    );

    let file = dir.path().join("layouts.cadenza");
    doc.save(&file).unwrap();
    let reopened = Document::open(dir.path(), &file).unwrap();
    assert_eq!(reopened.deck, doc.deck);
    // The editor is sent the layouts' renderings too.
    let mut reopened = reopened;
    let view = reopened.view(true, None);
    assert!(view.slides.contains_key("master") && view.slides.contains_key("title"));
    assert_eq!(view.slides.len(), 1 + reopened.deck.layouts.len());
}

#[test]
fn a_layout_edit_is_one_undo_step_for_every_slide_and_reaches_exports() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = new_doc(dir.path());
    let first = doc.deck.slides[0].id.clone();
    doc.apply(op(json!({"op": "addSlide", "after": first, "layout": "title"})), None).unwrap();
    doc.apply(op(json!({"op": "adoptLayouts"})), None).unwrap();
    let placeholder = doc.deck.layout("title").unwrap().elements[0].id.clone();
    let tops = |doc: &Document| doc.deck.slides.iter().map(|s| s.elements[0].y).collect::<Vec<_>>();
    let before = tops(&doc);
    assert_ne!(before, [40.0, 40.0]);

    // Moving the placeholder moves the title of both slides.
    doc.apply(
        op(json!({"op": "updateElements", "slide": "title", "updates": [{"id": placeholder, "patch": {"y": 40}}]})),
        None,
    )
    .unwrap();
    assert_eq!(tops(&doc), [40.0, 40.0]);
    let logo = doc
        .apply(op(json!({"op": "addElement", "slide": "master", "kind": "shape", "variant": "ellipse"})), None)
        .unwrap()
        .created[0]
        .clone();
    for mode in [Mode::Show, Mode::Export] {
        let html = render::sections(&doc.deck, &ctx(mode));
        assert_eq!(html.matches(r#"class="cz-el cz-shape""#).count(), 2, "the logo on both slides: {html}");
    }

    // Each edit of a layout is one step back, on every slide at once.
    assert_eq!(doc.undo().map(|o| o.label), Some("Insert Shape".to_string()));
    assert!(!render::sections(&doc.deck, &ctx(Mode::Export)).contains("cz-shape"));
    doc.undo();
    assert_eq!(tops(&doc), before);
    doc.redo();
    assert_eq!(tops(&doc), [40.0, 40.0]);
    doc.redo();
    assert!(doc.deck.layout("master").unwrap().element(&logo).is_some());
    assert_eq!(render::sections(&doc.deck, &ctx(Mode::Show)).matches(r#"class="cz-el cz-shape""#).count(), 2);
}

#[test]
fn missing_layout_media_names_the_slides_that_show_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut d = deck();
    apply(&mut d, json!({"op": "adoptLayouts"})).unwrap();
    let image = json!({"content": {"src": "0123456789abcdef0123.png"}});
    apply(&mut d, json!({"op": "addElement", "slide": "title", "kind": "image", "props": image})).unwrap();
    apply(&mut d, json!({"op": "addElement", "slide": "quote", "kind": "image", "props": image})).unwrap();
    let missing = package::MissingMedia::find(&d, dir.path()).unwrap();
    assert_eq!((missing.slides.as_slice(), missing.layouts.as_slice()), (&[1][..], &["Quote".to_string()][..]));
    assert!(missing.to_string().contains("in these layouts: Quote."), "{missing}");
    apply(&mut d, json!({"op": "addElement", "slide": "master", "kind": "image", "props": image})).unwrap();
    assert_eq!(package::MissingMedia::find(&d, dir.path()).unwrap().slides, [1, 2, 3]);
    std::fs::write(dir.path().join("0123456789abcdef0123.png"), b"png").unwrap();
    assert!(package::MissingMedia::find(&d, dir.path()).is_none());
    assert!(d.referenced_assets().contains("0123456789abcdef0123.png"));
    // What a placeholder holds is seen on its layout only: no slide is named
    // for it, the layout is, and no audience is shown it.
    let picture = json!({"content": {"src": "0123456789abcdef0456.png"}});
    let made = apply(&mut d, json!({"op": "addElement", "slide": "title", "kind": "image", "props": picture})).unwrap();
    let patch = json!({"placeholder": true});
    apply(
        &mut d,
        json!({"op": "updateElements", "slide": "title", "updates": [{"id": made.created[0], "patch": patch}]}),
    )
    .unwrap();
    let missing = package::MissingMedia::find(&d, dir.path()).unwrap();
    assert_eq!((missing.slides.len(), missing.layouts.as_slice()), (0, &["Title".to_string()][..]));
    assert!(d.referenced_assets().contains("0123456789abcdef0456.png") && !d.presented_assets().contains("0123456789abcdef0456.png"));
    assert!(d.presented_assets().contains("0123456789abcdef0123.png"));
}

// -- comments -----------------------------------------------------------------

#[test]
fn comments_are_edits_that_never_reach_an_audience() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = new_doc(dir.path());
    let slide = doc.deck.slides[0].id.clone();
    let title = doc.deck.slides[0].elements[0].id.clone();
    let out = doc
        .apply(
            op(json!({"op": "addComment", "slide": slide, "element": title, "author": "Ana", "text": "SECRET-REMARK"})),
            None,
        )
        .unwrap();
    let id = out.created[0].clone();
    doc.apply(
        op(json!({"op": "replyComment", "slide": slide, "comment": id, "author": "Rui", "text": "SECRET-REPLY"})),
        None,
    )
    .unwrap();
    doc.apply(op(json!({"op": "resolveComment", "slide": slide, "comment": id, "resolved": true})), None)
        .unwrap();
    assert_eq!(doc.history.undo_label(), Some("Resolve Comment"));
    assert!(doc.deck.slides[0].comments[0].resolved);

    for mode in [Mode::Editor, Mode::Show, Mode::Export] {
        let c = ctx(mode);
        let html = format!(
            "{}{}",
            render::sections(&doc.deck, &c),
            render::slide_for_editor(&doc.deck, &doc.deck.slides[0], &c).html
        );
        assert!(!html.contains("SECRET"), "{html}");
    }
    let html = render::document(&doc.deck, &ctx(Mode::Export), &NoLibs);
    assert!(!html.contains("SECRET") && !html.contains("Ana"), "exports carry no comments");

    // Deleting the object keeps the comment, on the slide.
    doc.apply(op(json!({"op": "deleteElements", "slide": slide, "ids": [title]})), None).unwrap();
    let c = &doc.deck.slides[0].comments[0];
    assert_eq!((c.element.as_deref(), c.detached.as_str(), c.replies.len()), (None, "Title", 1));
    doc.undo();
    assert_eq!(doc.deck.slides[0].comments[0].element.as_deref(), Some(title.as_str()));

    // They are saved with the presentation; copies of the slide start clean.
    let file = dir.path().join("review.cadenza");
    doc.save(&file).unwrap();
    let mut reopened = Document::open(dir.path(), &file).unwrap();
    assert_eq!(reopened.deck.slides[0].comments, doc.deck.slides[0].comments);
    let out = reopened.apply(op(json!({"op": "duplicateSlides", "ids": [slide]})), None).unwrap();
    assert!(reopened.deck.slide(&out.created[0]).unwrap().comments.is_empty());
    // A slide's properties can change without touching its comments.
    reopened
        .apply(op(json!({"op": "updateSlides", "ids": [slide], "patch": {"notes": "n", "comments": []}})), None)
        .unwrap();
    assert_eq!(reopened.deck.slides[0].comments.len(), 1);
}

struct NoLibs;

impl render::LibLinker for NoLibs {
    fn stylesheet(&self, _path: &str) -> String {
        String::new()
    }
    fn script(&self, _path: &str) -> String {
        String::new()
    }
}

// -- versions -----------------------------------------------------------------

#[test]
fn versions_travel_with_the_file_and_restoring_keeps_what_it_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = new_doc(dir.path());
    let image = doc.import_bytes(b"\x89PNG first version", "png").unwrap().name;
    let slide = doc.deck.slides[0].id.clone();
    doc.apply(
        op(json!({"op": "addElement", "slide": slide, "kind": "image", "props": {"content": {"src": image}}})),
        None,
    )
    .unwrap();
    doc.apply(op(json!({"op": "updateDeck", "patch": {"title": "Draft"}})), None).unwrap();
    let file = dir.path().join("talk.cadenza");
    doc.save(&file).unwrap();
    assert!(!doc.is_dirty());

    doc.save_version("First draft").unwrap();
    assert!(doc.is_dirty(), "the history is part of the file");
    let first = doc.versions[0].id.clone();
    // The image goes; the title changes.
    let picture = doc.deck.slides[0].elements.last().unwrap().id.clone();
    doc.apply(op(json!({"op": "deleteElements", "slide": slide, "ids": [picture]})), None).unwrap();
    doc.apply(op(json!({"op": "updateDeck", "patch": {"title": "Final"}})), None).unwrap();
    doc.save(&file).unwrap();
    assert!(!doc.is_dirty());

    // Reopened elsewhere: the version, with the media only it uses.
    let mut reopened = Document::open(dir.path(), &file).unwrap();
    assert_eq!(
        reopened.versions.iter().map(|v| (v.name.as_str(), v.auto)).collect::<Vec<_>>(),
        [("First draft", false)]
    );
    assert!(reopened.assets_dir().join(&image).is_file());
    assert_eq!(reopened.version_deck(&first).unwrap().title, "Draft");
    assert!(!reopened.is_dirty());

    let out = reopened.restore_version(&first).unwrap();
    assert_eq!(out.label, "Restore Version");
    assert_eq!((reopened.deck.title.as_str(), reopened.deck.slides[0].elements.len()), ("Draft", 3));
    assert_eq!(
        reopened.versions.iter().map(|v| (v.name.as_str(), v.auto)).collect::<Vec<_>>(),
        [("First draft", true), ("First draft", false)]
    );
    assert_eq!(reopened.version_deck(&reopened.versions[0].id).unwrap().title, "Final");
    reopened.undo();
    assert_eq!(reopened.deck.title, "Final");
    reopened.redo();
    let view = reopened.view(false, None);
    assert_eq!((view.versions.len(), view.dirty), (2, true));
    reopened.save(&file).unwrap();

    // Renaming keeps an automatic version; deleting all leaves a plain file.
    let auto = reopened.versions[0].id.clone();
    reopened.rename_version(&auto, "Before going back").unwrap();
    assert!(!reopened.versions[0].auto);
    reopened.delete_versions(&[]).unwrap();
    reopened.save(&file).unwrap();
    let names: Vec<String> = {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&file).unwrap()).unwrap();
        (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().unwrap().to_string()).collect()
    };
    assert!(!names.iter().any(|n| n.starts_with("versions/")), "{names:?}");
    assert!(Document::open(dir.path(), &file).unwrap().versions.is_empty());
}

/// Rewrites a package with `edit` given each entry's name and bytes; `None`
/// drops the entry. `extra` entries are added.
fn rewrite_package(file: &Path, edit: impl Fn(&str, Vec<u8>) -> Option<Vec<u8>>, extra: &[(&str, &[u8])]) {
    use std::io::{Read, Write};
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().to_string();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            if let Some(bytes) = edit(&name, bytes) {
                entries.push((name, bytes));
            }
        }
    }
    entries.extend(extra.iter().map(|(name, bytes)| (name.to_string(), bytes.to_vec())));
    let mut zip = zip::ZipWriter::new(std::fs::File::create(file).unwrap());
    for (name, bytes) in entries {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn a_history_that_cannot_be_read_is_reported_and_never_stops_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = new_doc(dir.path());
    doc.save_version("Kept").unwrap();
    doc.save_version("Damaged").unwrap();
    let (damaged, kept) = (doc.versions[0].id.clone(), doc.versions[1].id.clone());
    let file = dir.path().join("talk.cadenza");
    doc.save(&file).unwrap();
    assert_eq!(doc.view(false, None).versions_lost, 0);

    // A version named like the index itself (once, that made every later
    // save fail and let a delete erase the index), one whose slides are
    // gone from the file, and one that is fine.
    let damaged_entry = format!("versions/{damaged}.json");
    rewrite_package(
        &file,
        |name, bytes| match name {
            "versions/index.json" => {
                let mut list: Vec<Value> = serde_json::from_slice(&bytes).unwrap();
                list.push(json!({"id": "index", "name": "Trap", "created": 1}));
                list.push(json!({"id": "INDEX", "name": "Trap", "created": 2}));
                Some(serde_json::to_vec(&list).unwrap())
            }
            name if name == damaged_entry => None,
            _ => Some(bytes),
        },
        &[],
    );
    let mut reopened = Document::open(dir.path(), &file).unwrap();
    assert_eq!(reopened.versions.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), [kept.as_str()]);
    // The one that was listed and could not be read is counted for whoever
    // opens the file; names that are no version's are not versions at all.
    let view = reopened.view(true, None);
    assert_eq!(view.versions_lost, 1);
    assert!(serde_json::to_value(&view).unwrap()["versionsLost"] == json!(1));
    assert_eq!(reopened.version_deck(&kept).unwrap().title, doc.deck.title);
    assert!(reopened.version_deck("index").is_err());
    // Saving works, as do new versions and deleting; the note goes with the save.
    reopened.save_version("After").unwrap();
    reopened.save(&file).unwrap();
    assert_eq!(reopened.view(false, None).versions_lost, 0);
    let mut again = Document::open(dir.path(), &file).unwrap();
    assert_eq!(again.versions.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["After", "Kept"]);
    assert_eq!(again.view(false, None).versions_lost, 0);
    assert!(!serde_json::to_string(&again.view(false, None)).unwrap().contains("versionsLost"));
}

#[test]
fn layouts_take_what_their_slides_agree_on() {
    // A theme reset every paragraph: no slide looks like the built-in
    // layouts any more, and all of a kind look alike.
    let mut d = deck();
    let last = d.slides[2].id.clone();
    apply(&mut d, json!({"op": "addSlide", "after": last, "layout": "quote"})).unwrap();
    ops::apply(
        &mut d,
        Op::ApplyTheme {
            theme: Box::default(),
            fonts: vec![],
            reset_paragraphs: true,
        },
    )
    .unwrap();
    // One title was moved and recolored by hand.
    let (s, e) = (d.slides[2].id.clone(), d.slides[2].elements[0].id.clone());
    let own = json!({"x": 300, "content": {"style": {"color": "#ff0000"}}});
    apply(&mut d, json!({"op": "updateElements", "slide": s, "updates": [{"id": e, "patch": own}]})).unwrap();
    let before = d.slides.clone();
    apply(&mut d, json!({"op": "adoptLayouts"})).unwrap();
    // Slides look as they did.
    for (was, now) in before.iter().zip(&d.slides) {
        let bare: Vec<Element> = now
            .elements
            .iter()
            .cloned()
            .map(|mut e| {
                e.inherit = None;
                e
            })
            .collect();
        assert_eq!(bare, was.elements);
    }
    // The two that agree follow the layout; the one changed by hand keeps what is its own.
    let owns = |slide: &Slide| slide.elements[0].inherit.as_ref().map(|i| (i.own_geometry, i.own_style));
    assert_eq!([owns(&d.slides[1]), owns(&d.slides[2])], [Some((false, false)), Some((true, true))]);
    // A layout with a single slide keeps the built-in look: one slide is no agreement.
    assert_eq!(owns(&d.slides[0]).map(|o| o.1), Some(true));
    let placeholder = d.layout("title-content").unwrap().elements[0].clone();
    assert_eq!(placeholder.content.text().unwrap().style, d.slides[1].elements[0].content.text().unwrap().style);
    assert_eq!(placeholder.content.text().unwrap().placeholder, "Slide title", "the prompt is the layout's");
    // And an edit of the layout reaches the slides that follow it.
    apply(
        &mut d,
        json!({"op": "updateElements", "slide": "title-content", "updates": [{"id": placeholder.id, "patch": {"y": 12}}]}),
    )
    .unwrap();
    assert_eq!([d.slides[1].elements[0].y, d.slides[2].elements[0].y], [12.0, before[2].elements[0].y]);

    // Changing to the layout a slide already has changes nothing of its own.
    let kept = d.slides[2].clone();
    apply(&mut d, json!({"op": "setSlideLayout", "ids": [kept.id], "layout": "title-content"})).unwrap();
    assert_eq!(d.slides[2], kept);
}

#[test]
fn an_operation_that_leaves_the_references_alone_does_not_go_through_them() {
    let mut d = deck();
    let many: String = (0..300).map(|i| format!("@misc{{k{i}, title={{Work {i}}}, year={{2020}}}}\n")).collect();
    apply(&mut d, json!({"op": "importReferences", "bibtex": many})).unwrap();
    assert_eq!(d.bibliography.entries.len(), 300);
    // Were they tidied again, this hand-made state would be repaired.
    d.bibliography.entries[0].kind = "NOT TIDY".into();
    set_text(&mut d, 1, 1, "<p>[@k1]</p>");
    assert_eq!(d.bibliography.entries[0].kind, "NOT TIDY");
    // An operation on the references tidies them all.
    apply(&mut d, json!({"op": "deleteReferences", "keys": ["k299"]})).unwrap();
    assert_eq!((d.bibliography.entries.len(), d.bibliography.entries[0].kind.as_str()), (299, "misc"));
    // Erasing the key of a reference being edited keeps its key.
    let mut entry = serde_json::to_value(&d.bibliography.entries[1]).unwrap();
    entry["key"] = json!("");
    entry["title"] = json!("Renamed work");
    apply(&mut d, json!({"op": "saveReference", "key": "k1", "entry": entry})).unwrap();
    assert_eq!(
        (d.bibliography.entries[1].key.as_str(), d.bibliography.entries[1].title.as_str()),
        ("k1", "Renamed work")
    );
}

#[test]
fn versions_survive_a_crash_and_old_readers_ignore_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut doc = new_doc(dir.path());
    doc.save_version("Checkpoint").unwrap();
    doc.apply(op(json!({"op": "updateDeck", "patch": {"title": "Later"}})), None).unwrap();
    doc.maybe_write_recovery(true).unwrap();
    let session = doc.id.clone();
    // The session folder is all a crash leaves.
    let recovered = Document::recover(dir.path(), &session).unwrap();
    assert_eq!((recovered.deck.title.as_str(), recovered.versions.len()), ("Later", 1));
    assert_eq!(recovered.version_deck(&recovered.versions[0].id).unwrap().title, "Untitled Presentation");

    // A reader that knows nothing of versions (the plain package reader)
    // opens the same file.
    let file = dir.path().join("history.cadenza");
    let mut recovered = recovered;
    recovered.save(&file).unwrap();
    let assets = dir.path().join("plain-assets");
    assert_eq!(package::read(&file, &assets).unwrap().title, "Later");
    assert!(!dir.path().join("plain-assets").join("versions").exists());
}

#[test]
fn a_file_from_before_these_features_opens_unchanged_and_is_written_the_same_way() {
    // What 0.3.7 wrote: no layouts, bibliography, comments, placeholders.
    let old = json!({
        "formatVersion": 1, "title": "Old", "theme": "black", "width": 1280, "height": 720,
        "slides": [{"id": "s-1", "layout": "title-content", "elements": [
            {"id": "e-1", "content": {"kind": "text", "html": "<p>See [@smith2020] and @smith2020</p>", "style": {"role": "title"}}},
            {"id": "e-2", "content": {"kind": "table", "rows": [["[@a; @b]"]]}}
        ]}]
    });
    let mut d: Deck = serde_json::from_value(old).unwrap();
    d.normalize();
    assert!(d.layouts.is_empty() && d.bibliography.is_default() && d.slides[0].comments.is_empty());
    // Text that looks like a citation stays text.
    let html = render::sections(&d, &ctx(Mode::Show));
    assert!(
        html.contains("See [@smith2020] and @smith2020") && html.contains("[@a; @b]") && !html.contains("cz-cite"),
        "{html}"
    );
    let written = serde_json::to_value(&d).unwrap();
    for field in ["layouts", "bibliography"] {
        assert!(written.get(field).is_none(), "{field}");
    }
    let slide = &written["slides"][0];
    assert!(slide.get("comments").is_none() && slide.get("name").is_none());
    for field in ["placeholder", "inherit"] {
        assert!(slide["elements"][0].get(field).is_none(), "{field}");
    }
    assert!(slide["elements"][0]["content"].get("references").is_none());
}
