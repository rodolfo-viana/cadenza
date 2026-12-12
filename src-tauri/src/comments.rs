//! Review comments.
//!
//! A comment belongs to a slide and may point at one of its objects. It has
//! an author, a time, replies, and is open or resolved. Comments are part of
//! the presentation file (so a reviewer's remarks travel with it and can be
//! undone like any edit) but the renderer never reads them: they are in no
//! presentation, export or print.
//!
//! When the object a comment points at is deleted, the comment stays on the
//! slide and remembers what it was about (see [`detach_orphans`]).

use serde::{Deserialize, Serialize};

use crate::model::{Deck, Slide};
use crate::ops::n_;
use crate::util::{new_id, now_ms};

pub const MAX_TEXT: usize = 5000;
const MAX_AUTHOR: usize = 80;
const MAX_PER_SLIDE: usize = 500;
const MAX_REPLIES: usize = 200;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Comment {
    pub id: String,
    /// The object the comment is about; `None`: the slide as a whole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    pub author: String,
    /// Milliseconds since 1970 (UTC).
    pub created: u64,
    /// Plain text.
    pub text: String,
    pub resolved: bool,
    /// What the comment was about, when that object has since been deleted.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detached: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<Reply>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Reply {
    pub id: String,
    pub author: String,
    pub created: u64,
    pub text: String,
}

/// Plain text as a comment keeps it: no control characters but line breaks.
fn clean(text: &str, max: usize) -> String {
    let text: String = text.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || *c == '\n').take(max).collect();
    text.trim().to_string()
}

fn clean_author(author: &str) -> String {
    clean(&author.replace('\n', " "), MAX_AUTHOR)
}

fn body(text: &str) -> anyhow::Result<String> {
    let text = clean(text, MAX_TEXT);
    anyhow::ensure!(!text.is_empty(), n_("The comment is empty"));
    Ok(text)
}

fn find<'a>(slide: &'a mut Slide, id: &str) -> anyhow::Result<&'a mut Comment> {
    slide
        .comments
        .iter_mut()
        .find(|c| c.id == id)
        .ok_or_else(|| anyhow::anyhow!("comment not found"))
}

/// Adds a comment to a slide (about `element`, if given) and returns its id.
pub fn add(slide: &mut Slide, element: Option<String>, author: &str, text: &str) -> anyhow::Result<String> {
    anyhow::ensure!(slide.comments.len() < MAX_PER_SLIDE, n_("This slide has too many comments"));
    if let Some(id) = &element {
        anyhow::ensure!(slide.element(id).is_some(), "element not found");
    }
    let id = new_id("c");
    slide.comments.push(Comment {
        id: id.clone(),
        element,
        author: clean_author(author),
        created: now_ms(),
        text: body(text)?,
        ..Default::default()
    });
    Ok(id)
}

/// Replying to a resolved comment reopens it: the conversation goes on.
pub fn reply(slide: &mut Slide, comment: &str, author: &str, text: &str) -> anyhow::Result<String> {
    let c = find(slide, comment)?;
    anyhow::ensure!(c.replies.len() < MAX_REPLIES, n_("This comment has too many replies"));
    let id = new_id("c");
    c.replies.push(Reply {
        id: id.clone(),
        author: clean_author(author),
        created: now_ms(),
        text: body(text)?,
    });
    c.resolved = false;
    Ok(id)
}

/// Changes the text of a comment, or of one of its replies.
pub fn edit(slide: &mut Slide, comment: &str, reply: Option<&str>, text: &str) -> anyhow::Result<()> {
    let c = find(slide, comment)?;
    let text = body(text)?;
    match reply {
        Some(id) => {
            c.replies
                .iter_mut()
                .find(|r| r.id == id)
                .ok_or_else(|| anyhow::anyhow!("comment not found"))?
                .text = text
        }
        None => c.text = text,
    }
    Ok(())
}

pub fn resolve(slide: &mut Slide, comment: &str, resolved: bool) -> anyhow::Result<()> {
    find(slide, comment)?.resolved = resolved;
    Ok(())
}

/// Deletes a comment with its replies, or one reply.
pub fn delete(slide: &mut Slide, comment: &str, reply: Option<&str>) -> anyhow::Result<()> {
    match reply {
        Some(id) => {
            let c = find(slide, comment)?;
            let before = c.replies.len();
            c.replies.retain(|r| r.id != id);
            anyhow::ensure!(c.replies.len() < before, "comment not found");
        }
        None => {
            find(slide, comment)?;
            slide.comments.retain(|c| c.id != comment);
        }
    }
    Ok(())
}

/// Comments whose object is gone become comments on the slide that say what
/// they were about, instead of vanishing with it or pointing at nothing.
/// `before` is the deck as it was, where the object still has its name.
pub fn detach_orphans(before: &Deck, deck: &mut Deck) {
    for slide in deck.pages_mut() {
        if slide.comments.iter().all(|c| c.element.is_none()) {
            continue;
        }
        let old = before.page(&slide.id);
        for i in 0..slide.comments.len() {
            let Some(id) = slide.comments[i].element.clone() else { continue };
            if slide.element(&id).is_some() {
                continue;
            }
            let was = old.and_then(|s| s.element(&id));
            let comment = &mut slide.comments[i];
            comment.element = None;
            comment.detached = match was {
                Some(el) if !el.name.is_empty() => el.name.clone(),
                Some(el) => el.kind().to_string(),
                None => "object".into(),
            };
        }
    }
}

/// Unique ids and bounded sizes, also for files written by hand.
pub fn normalize(deck: &mut Deck) {
    for slide in deck.pages_mut() {
        if slide.comments.is_empty() {
            continue;
        }
        slide.comments.truncate(MAX_PER_SLIDE);
        let mut seen = std::collections::BTreeSet::new();
        let mut fresh = |id: &mut String| {
            if id.is_empty() || !seen.insert(id.clone()) {
                *id = new_id("c");
                seen.insert(id.clone());
            }
        };
        for c in &mut slide.comments {
            fresh(&mut c.id);
            c.author = clean_author(&c.author);
            c.text = clean(&c.text, MAX_TEXT);
            c.detached = clean(&c.detached.replace('\n', " "), 200);
            c.replies.truncate(MAX_REPLIES);
            for r in &mut c.replies {
                fresh(&mut r.id);
                r.author = clean_author(&r.author);
                r.text = clean(&r.text, MAX_TEXT);
            }
        }
    }
}

/// How many comments of a deck are still open.
pub fn open_count(deck: &Deck) -> usize {
    deck.pages().flat_map(|s| &s.comments).filter(|c| !c.resolved).count()
}

/// A copy of the deck without its comments, for what leaves the editor.
pub fn strip(deck: &mut Deck) {
    for slide in deck.pages_mut() {
        slide.comments.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Element;

    fn slide() -> Slide {
        let mut s = Slide::default();
        s.elements.push(Element {
            name: "Chart".into(),
            ..Default::default()
        });
        s.elements.push(Element::default());
        s
    }

    #[test]
    fn comments_have_authors_replies_and_a_state() {
        let mut s = slide();
        let el = s.elements[0].id.clone();
        let id = add(&mut s, Some(el.clone()), "  Ana\nMaria ", " Is this the\r\nright axis?\u{7} ").unwrap();
        let c = &s.comments[0];
        assert_eq!(
            (c.author.as_str(), c.text.as_str(), c.element.as_deref()),
            ("Ana Maria", "Is this the\nright axis?", Some(el.as_str()))
        );
        assert!(c.created > 1_600_000_000_000);
        resolve(&mut s, &id, true).unwrap();
        let reply_id = reply(&mut s, &id, "Rui", "It should be logarithmic.").unwrap();
        assert!(!s.comments[0].resolved, "a reply reopens the comment");
        edit(&mut s, &id, Some(&reply_id), "Fixed.").unwrap();
        edit(&mut s, &id, None, "Right axis?").unwrap();
        assert_eq!((s.comments[0].text.as_str(), s.comments[0].replies[0].text.as_str()), ("Right axis?", "Fixed."));
        delete(&mut s, &id, Some(&reply_id)).unwrap();
        assert!(s.comments[0].replies.is_empty());
        delete(&mut s, &id, None).unwrap();
        assert!(s.comments.is_empty());
    }

    #[test]
    fn invalid_requests_are_refused() {
        let mut s = slide();
        assert!(add(&mut s, None, "A", "  \n ").is_err());
        assert!(add(&mut s, Some("nope".into()), "A", "Text").is_err());
        assert!(reply(&mut s, "nope", "A", "Text").is_err());
        let id = add(&mut s, None, "A", "Text").unwrap();
        assert!(edit(&mut s, &id, Some("nope"), "Text").is_err());
        assert!(edit(&mut s, &id, None, "").is_err());
        assert!(delete(&mut s, &id, Some("nope")).is_err());
        assert!(delete(&mut s, "nope", None).is_err());
        assert_eq!(s.comments.len(), 1);
        let long = add(&mut s, None, &"n".repeat(500), &"x".repeat(MAX_TEXT + 50)).unwrap();
        let c = s.comments.iter().find(|c| c.id == long).unwrap();
        assert_eq!((c.author.chars().count(), c.text.chars().count()), (MAX_AUTHOR, MAX_TEXT));
    }

    #[test]
    fn a_comment_outlives_its_object_and_says_what_it_was_about() {
        let mut before = Deck::default();
        before.slides.push(slide());
        let (named, unnamed) = (before.slides[0].elements[0].id.clone(), before.slides[0].elements[1].id.clone());
        add(&mut before.slides[0], Some(named), "A", "About the chart").unwrap();
        add(&mut before.slides[0], Some(unnamed.clone()), "A", "About the text").unwrap();
        add(&mut before.slides[0], None, "A", "About the slide").unwrap();
        let mut after = before.clone();
        after.slides[0].elements.remove(0);
        detach_orphans(&before, &mut after);
        let c = &after.slides[0].comments;
        assert_eq!((c[0].element.as_deref(), c[0].detached.as_str()), (None, "Chart"));
        assert_eq!((c[1].element.as_deref(), c[1].detached.as_str()), (Some(unnamed.as_str()), ""));
        assert_eq!((c[2].element.as_deref(), c[2].detached.as_str()), (None, ""));
        after.slides[0].elements.clear();
        detach_orphans(&before, &mut after);
        assert_eq!(after.slides[0].comments[1].detached, "text");
    }

    #[test]
    fn comments_are_optional_in_files_and_copies_start_without_them() {
        let mut s = slide();
        assert!(serde_json::to_value(&s).unwrap().get("comments").is_none());
        let id = add(&mut s, None, "A", "Text").unwrap();
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["comments"][0]["id"], id);
        assert!(json["comments"][0].get("replies").is_none());
        assert_eq!(serde_json::from_value::<Slide>(json).unwrap(), s);
        assert!(s.duplicate().comments.is_empty());

        let mut deck = Deck::default();
        s.comments.push(s.comments[0].clone());
        deck.slides.push(s);
        deck.normalize();
        assert_ne!(deck.slides[0].comments[0].id, deck.slides[0].comments[1].id);
        assert_eq!(open_count(&deck), 2);
        strip(&mut deck);
        assert_eq!(open_count(&deck), 0);
    }
}
