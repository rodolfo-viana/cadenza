//! Emits a document view with references, layouts, comments and a version
//! for tools/test_authoring.html (no app window): what the editor receives
//! from Rust, rendered by the production renderer.
//!
//!     cargo run --manifest-path src-tauri/Cargo.toml --example authoring_fixture > tools/fixtures/authoring-view.json
use cadenza_lib::{
    document::Document,
    layouts,
    ops::{Op, OpOutcome},
};
use serde_json::{Value, json};

const BIB: &str = r#"
@article{vaswani2017, author = {Vaswani, Ashish and Shazeer, Noam and others}, title = {Attention is all you need},
  journal = {Advances in Neural Information Processing Systems}, volume = {30}, year = 2017}
@inproceedings{devlin2019, author = {Jacob Devlin and Ming-Wei Chang and Kenton Lee and Kristina Toutanova},
  title = {{BERT}: Pre-training of Deep Bidirectional Transformers for Language Understanding},
  booktitle = {Proceedings of NAACL-HLT}, pages = {4171--4186}, year = {2019}, doi = {10.18653/v1/N19-1423}}
@book{knuth1984, author = {Donald E. Knuth}, title = {The {\TeX}book}, publisher = {Addison-Wesley}, year = {1984}}
"#;

fn apply(doc: &mut Document, value: Value) -> OpOutcome {
    let op: Op = serde_json::from_value(value).expect("a valid operation");
    doc.apply(op, None).expect("the operation applies")
}

fn main() {
    let sessions = tempfile::tempdir().expect("a temporary session directory");
    let mut doc = Document::new(sessions.path(), layouts::starter_deck("black", 1280, 720)).expect("a new document");
    let first = doc.deck.slides[0].id.clone();
    apply(
        &mut doc,
        json!({"op": "updateDeck", "patch": {"title": "Authoring fixture", "author": "Ana Silva"}}),
    );
    let second = apply(&mut doc, json!({"op": "addSlide", "after": first, "layout": "title-content"}))
        .slide
        .expect("the new slide");

    apply(&mut doc, json!({"op": "importReferences", "bibtex": BIB}));
    apply(&mut doc, json!({"op": "adoptLayouts"}));

    // The master carries an object every slide shows.
    let logo = apply(&mut doc, json!({"op": "addElement", "slide": "master", "kind": "shape", "variant": "ellipse"})).created[0].clone();
    apply(
        &mut doc,
        json!({"op": "updateElements", "slide": "master", "updates": [{"id": logo, "patch": {"x": 1160.0, "y": 24.0, "w": 80.0, "h": 80.0, "name": "Logo"}}]}),
    );

    // A slide that cites two works, one of them twice, and one unknown key.
    let slide = doc.deck.slide(&second).expect("the second slide").clone();
    let (title, body) = (slide.elements[0].id.clone(), slide.elements[1].id.clone());
    apply(
        &mut doc,
        json!({"op": "updateElements", "slide": second, "updates": [
            {"id": title, "patch": {"content": {"html": "<p>Related work</p>"}, "x": 120.0}},
            {"id": body, "patch": {"content": {"html": "<p>Transformers [@vaswani2017, p. 3] were followed by @devlin2019.</p><p>Both build on attention [@vaswani2017; @devlin2019] and on [@missing2020].</p>"}}},
        ]}),
    );
    let third = apply(&mut doc, json!({"op": "addSlide", "after": second, "layout": "blank"}))
        .slide
        .expect("the third slide");
    apply(&mut doc, json!({"op": "addElement", "slide": third, "kind": "references"}));

    // Review comments: on an object, on the slide, and one already resolved.
    let on_body = apply(
        &mut doc,
        json!({"op": "addComment", "slide": second, "element": body, "author": "Rui Costa", "text": "Is page 3 the right one?"}),
    )
    .created[0]
        .clone();
    apply(
        &mut doc,
        json!({"op": "replyComment", "slide": second, "comment": on_body, "author": "Ana Silva", "text": "Yes, the figure is there."}),
    );
    apply(
        &mut doc,
        json!({"op": "addComment", "slide": second, "author": "Rui Costa", "text": "This slide is dense."}),
    );
    let done = apply(
        &mut doc,
        json!({"op": "addComment", "slide": second, "author": "Rui Costa", "text": "Typo in the title."}),
    )
    .created[0]
        .clone();
    apply(&mut doc, json!({"op": "resolveComment", "slide": second, "comment": done, "resolved": true}));

    doc.save_version("Sent to reviewers").expect("a saved version");
    println!("{}", serde_json::to_string(&doc.view(true, None)).expect("a serializable view"));
}
