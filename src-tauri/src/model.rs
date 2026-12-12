//! The Cadenza document model.
//!
//! A [`Deck`] is a list of [`Slide`]s, each holding absolutely positioned
//! [`Element`]s on a fixed-size canvas (like Keynote or slides.com). The model
//! is serialized as JSON inside `.cadenza` files and sent as-is to the UI.
//!
//! Every struct uses `#[serde(default)]` so that older files and partial
//! updates (JSON merge patches coming from the UI) always deserialize.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

use crate::util::new_id;

/// Version of the on-disk format. Bump when a migration becomes necessary.
pub const FORMAT_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// Deck
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Deck {
    pub format_version: u32,
    pub title: String,
    pub author: String,
    /// Theme id, see [`crate::themes`].
    pub theme: String,
    /// Logical slide size in pixels. reveal.js scales it to fit the screen.
    pub width: u32,
    pub height: u32,
    pub settings: DeckSettings,
    /// Extra CSS appended after the theme, for power users.
    pub custom_css: String,
    /// Deck-wide font overrides (empty = theme fonts).
    pub heading_font: String,
    pub body_font: String,
    /// Fonts embedded in the presentation (e.g. from Google Fonts).
    pub web_fonts: Vec<crate::webfonts::WebFont>,
    /// Alignment guides (slide coordinates).
    pub guides: Guides,
    /// A theme made with the Theme Builder, carried inside the presentation
    /// so it renders anywhere. Active when `theme` equals its id.
    pub custom_theme: Option<crate::custom_theme::ThemeDef>,
    /// Persistent, per-object interoperability losses reported by an importer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub import_issues: Vec<ImportIssue>,
    /// The works the presentation cites, see [`crate::citations`].
    #[serde(skip_serializing_if = "crate::citations::Bibliography::is_default")]
    pub bibliography: crate::citations::Bibliography,
    /// The master and the layouts slides are made from, once the presentation
    /// has layouts of its own (see [`crate::masters`]). Each is a slide that
    /// is never presented. Empty: slides come from the built-in layouts and
    /// share nothing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layouts: Vec<Slide>,
    pub slides: Vec<Slide>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportIssue {
    pub code: String,
    pub severity: IssueSeverity,
    /// One-based slide number; zero for presentation-wide issues.
    pub slide: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    pub feature: String,
    pub disposition: IssueDisposition,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum IssueSeverity {
    Warning,
    Error,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum IssueDisposition {
    Rasterized,
    Approximated,
    Placeholder,
    Omitted,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Guides {
    /// Vertical guides (x positions).
    pub x: Vec<f64>,
    /// Horizontal guides (y positions).
    pub y: Vec<f64>,
}

impl Default for Deck {
    fn default() -> Self {
        Deck {
            format_version: FORMAT_VERSION,
            title: "Untitled Presentation".into(),
            author: String::new(),
            theme: "cadenza-midnight".into(),
            width: 1280,
            height: 720,
            settings: DeckSettings::default(),
            custom_css: String::new(),
            heading_font: String::new(),
            body_font: String::new(),
            web_fonts: Vec::new(),
            guides: Guides::default(),
            custom_theme: None,
            import_issues: Vec::new(),
            bibliography: Default::default(),
            layouts: Vec::new(),
            slides: Vec::new(),
        }
    }
}

impl Deck {
    /// The custom theme, when it is the active one.
    pub fn active_custom_theme(&self) -> Option<&crate::custom_theme::ThemeDef> {
        self.custom_theme.as_ref().filter(|t| t.id == self.theme)
    }

    /// Whether the active theme is dark.
    pub fn theme_is_dark(&self) -> bool {
        match self.active_custom_theme() {
            Some(t) => t.dark,
            None => crate::themes::find(&self.theme).dark,
        }
    }

    /// Stylesheet of a built-in theme (None for custom themes, whose CSS is
    /// generated into the deck CSS).
    pub fn theme_href(&self) -> Option<&'static str> {
        if self.active_custom_theme().is_some() {
            None
        } else {
            Some(crate::themes::find(&self.theme).css)
        }
    }

    pub fn slide(&self, id: &str) -> Option<&Slide> {
        self.slides.iter().find(|s| s.id == id)
    }

    pub fn slide_mut(&mut self, id: &str) -> Option<&mut Slide> {
        self.slides.iter_mut().find(|s| s.id == id)
    }

    pub fn slide_index(&self, id: &str) -> Option<usize> {
        self.slides.iter().position(|s| s.id == id)
    }

    /// A master or layout, by id.
    pub fn layout(&self, id: &str) -> Option<&Slide> {
        self.layouts.iter().find(|s| s.id == id)
    }

    /// A slide, or a layout: both hold elements and are edited alike.
    pub fn page(&self, id: &str) -> Option<&Slide> {
        self.slide(id).or_else(|| self.layout(id))
    }

    pub fn page_mut(&mut self, id: &str) -> Option<&mut Slide> {
        self.slides.iter_mut().chain(self.layouts.iter_mut()).find(|s| s.id == id)
    }

    /// Every slide, then every layout.
    pub fn pages(&self) -> impl Iterator<Item = &Slide> {
        self.slides.iter().chain(self.layouts.iter())
    }

    pub fn pages_mut(&mut self) -> impl Iterator<Item = &mut Slide> {
        self.slides.iter_mut().chain(self.layouts.iter_mut())
    }

    /// Repairs invariants that the UI or an old file might have broken:
    /// unique ids, a non-nested first slide, sane sizes and geometry.
    pub fn normalize(&mut self) {
        self.normalize_pages();
        self.bibliography.normalize();
    }

    /// [`Self::normalize`] but for the references: enough after a change
    /// that left them as they were.
    pub fn normalize_pages(&mut self) {
        self.format_version = FORMAT_VERSION;
        self.width = self.width.clamp(320, 7680);
        self.height = self.height.clamp(240, 4320);
        let mut seen = BTreeSet::new();
        // Layouts keep their ids (slides name them); a slide gives way.
        for slide in self.layouts.iter_mut().chain(self.slides.iter_mut()) {
            if slide.id.is_empty() || !seen.insert(slide.id.clone()) {
                slide.id = new_id("s");
                seen.insert(slide.id.clone());
            }
            let mut el_seen = BTreeSet::new();
            for el in &mut slide.elements {
                if el.id.is_empty() || !el_seen.insert(el.id.clone()) {
                    el.id = new_id("e");
                    el_seen.insert(el.id.clone());
                }
                if el.link.is_empty() {
                    el.link = el.id.clone();
                }
                el.w = sanitize_len(el.w, 4.0);
                el.h = sanitize_len(el.h, 4.0);
                el.x = sanitize_coord(el.x);
                el.y = sanitize_coord(el.y);
                el.rotation = if el.rotation.is_finite() { el.rotation % 360.0 } else { 0.0 };
                el.opacity = if el.opacity.is_finite() { el.opacity.clamp(0.0, 1.0) } else { 1.0 };
                el.content_scale = if el.content_scale.is_finite() && el.content_scale > 0.0 {
                    el.content_scale.clamp(0.001, 1000.0)
                } else {
                    1.0
                };
                if let Content::Image(image) = &mut el.content
                    && image.crop.is_some_and(|c| !c.valid())
                {
                    image.crop = None;
                }
            }
            crate::groups::normalize(slide);
        }
        if let Some(first) = self.slides.first_mut() {
            first.nested = false;
        }
        crate::masters::normalize(self);
        crate::comments::normalize(self);
        let (w, h) = (self.width as f64, self.height as f64);
        let tidy = |v: &mut Vec<f64>, max: f64| {
            v.retain(|g| g.is_finite() && *g >= -max && *g <= max * 2.0);
            v.iter_mut().for_each(|g| *g = (*g * 2.0).round() / 2.0);
            v.sort_by(|a, b| a.total_cmp(b));
            v.dedup_by(|a, b| (*a - *b).abs() < 0.5);
            v.truncate(200);
        };
        tidy(&mut self.guides.x, w);
        tidy(&mut self.guides.y, h);
        let mut seen = BTreeSet::new();
        self.web_fonts
            .retain(|f| crate::webfonts::valid_family(&f.family) && seen.insert(f.family.clone()));
        if let Some(t) = &mut self.custom_theme {
            // Fonts of an applied theme live in `web_fonts` as assets.
            t.fonts.clear();
            let id = t.id.clone();
            t.normalize();
            if t.id != id && self.theme == id {
                self.theme = t.id.clone();
            }
        }
    }

    /// Names of every bundled asset currently used by the deck.
    /// The assets an audience is shown: the fonts, what the slides hold and
    /// what they take from their layout and the master. A layout no slide
    /// uses, and what a placeholder holds on its layout, are not among them.
    pub fn presented_assets(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.web_fonts.iter().flat_map(crate::webfonts::WebFont::asset_refs).collect();
        for slide in &self.slides {
            out.extend(slide.elements.iter().flat_map(Element::asset_refs).map(str::to_string));
            let inherited = crate::masters::inherited(self, slide);
            out.extend(inherited.background.asset_ref().map(str::to_string));
            out.extend(inherited.shared.into_iter().flat_map(Element::asset_refs).map(str::to_string));
        }
        out
    }

    pub fn referenced_assets(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self.web_fonts.iter().flat_map(crate::webfonts::WebFont::asset_refs).collect();
        for slide in self.pages() {
            out.extend(slide.asset_refs().into_iter().map(str::to_string));
        }
        out
    }

    /// Also keep remembered background media when it is available, so
    /// switching to a color does not discard it from saved files or copies.
    pub fn retained_assets(&self) -> BTreeSet<String> {
        let mut out = self.referenced_assets();
        for slide in self.pages() {
            for name in [&slide.background.image, &slide.background.video] {
                if crate::util::is_asset_ref(name) {
                    out.insert(name.clone());
                }
            }
        }
        out
    }

    /// Whether any slide uses a given element kind (used to decide which
    /// libraries an exported presentation needs).
    pub fn uses(&self, pred: impl Fn(&Content) -> bool) -> bool {
        self.pages().any(|s| s.elements.iter().any(|e| pred(&e.content)))
    }
}

fn sanitize_len(v: f64, min: f64) -> f64 {
    if v.is_finite() { v.clamp(min, 20000.0) } else { 100.0 }
}

fn sanitize_coord(v: f64) -> f64 {
    if v.is_finite() { v.clamp(-20000.0, 20000.0) } else { 0.0 }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DeckSettings {
    pub transition: String,
    pub transition_speed: String,
    pub background_transition: String,
    pub controls: bool,
    pub progress: bool,
    pub slide_number: bool,
    #[serde(rename = "loop")]
    pub loop_: bool,
    /// Auto-advance interval in seconds (0 = off).
    pub auto_slide: f64,
    pub keyboard: bool,
    pub overview: bool,
    pub touch: bool,
    /// "default", "linear" or "grid".
    pub navigation_mode: String,
    /// "" (normal) or "scroll" (reveal.js scroll view).
    pub view: String,
    /// highlight.js theme used for code blocks: "monokai" or "zenburn".
    pub code_theme: String,
    pub auto_animate_duration: f64,
    pub auto_animate_easing: String,
    /// Show a "fragment" step for every build even when the slide is revisited.
    pub fragment_in_url: bool,
}

impl Default for DeckSettings {
    fn default() -> Self {
        DeckSettings {
            transition: "slide".into(),
            transition_speed: "default".into(),
            background_transition: "fade".into(),
            controls: true,
            progress: true,
            slide_number: false,
            loop_: false,
            auto_slide: 0.0,
            keyboard: true,
            overview: true,
            touch: true,
            navigation_mode: "default".into(),
            view: String::new(),
            code_theme: "monokai".into(),
            auto_animate_duration: 1.0,
            auto_animate_easing: "ease".into(),
            fragment_in_url: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Slides
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Slide {
    pub id: String,
    /// A vertical sub-slide stacked below the previous top-level slide.
    pub nested: bool,
    /// Skipped during the presentation (`data-visibility="hidden"`).
    pub hidden: bool,
    /// The layout the slide was made from. In a presentation with layouts of
    /// its own it names one of [`Deck::layouts`], whose shared objects and
    /// background the slide shows. For a layout: "master" when it shows the
    /// master's, else "".
    pub layout: String,
    pub background: Background,
    /// Empty string means "use the deck default".
    pub transition: String,
    pub transition_speed: String,
    /// Magic Move: animate matching elements from the previous slide.
    pub auto_animate: bool,
    /// Per-slide auto-advance override in seconds (0 = deck default).
    pub auto_slide: f64,
    /// Speaker notes (plain text, newlines preserved).
    pub notes: String,
    /// Layouts: the name shown in the layout list.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Review comments, never presented or exported.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub comments: Vec<crate::comments::Comment>,
    pub elements: Vec<Element>,
}

impl Default for Slide {
    fn default() -> Self {
        Slide {
            id: new_id("s"),
            nested: false,
            hidden: false,
            layout: "blank".into(),
            background: Background::default(),
            transition: String::new(),
            transition_speed: String::new(),
            auto_animate: false,
            auto_slide: 0.0,
            notes: String::new(),
            name: String::new(),
            comments: Vec::new(),
            elements: Vec::new(),
        }
    }
}

impl Slide {
    pub fn element(&self, id: &str) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    pub fn element_mut(&mut self, id: &str) -> Option<&mut Element> {
        self.elements.iter_mut().find(|e| e.id == id)
    }

    /// Deep copy with fresh ids. Element `link`s are preserved so that
    /// Magic Move (reveal.js auto-animate) can match them across slides.
    /// Comments stay with the slide they were made on.
    pub fn duplicate(&self) -> Slide {
        let mut copy = self.clone();
        copy.id = new_id("s");
        copy.comments.clear();
        for el in &mut copy.elements {
            el.id = new_id("e");
        }
        crate::groups::reidentify(&mut copy.elements);
        copy
    }

    /// Names of the bundled assets this slide uses.
    pub fn asset_refs(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.background.asset_ref().into_iter().collect();
        out.extend(self.elements.iter().flat_map(Element::asset_refs));
        out
    }
}

impl Background {
    /// Name of the bundled picture or video the background shows, if any.
    pub fn asset_ref(&self) -> Option<&str> {
        let name = match self.kind.as_str() {
            "image" => self.image.as_str(),
            "video" => self.video.as_str(),
            _ => return None,
        };
        crate::util::is_asset_ref(name).then_some(name)
    }
}

impl Element {
    /// Names of the bundled assets this object shows.
    pub fn asset_refs(&self) -> Vec<&str> {
        let mut out = match &self.content {
            Content::Image(i) => vec![i.src.as_str()],
            Content::Video(v) => vec![v.src.as_str(), v.poster.as_str()],
            _ => Vec::new(),
        };
        out.retain(|s| crate::util::is_asset_ref(s));
        out
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Background {
    /// "theme", "color", "gradient", "image" or "video".
    pub kind: String,
    pub color: String,
    pub gradient: Gradient,
    /// Asset name or URL.
    pub image: String,
    /// "cover", "contain" or a CSS size.
    pub size: String,
    pub position: String,
    pub repeat: bool,
    pub opacity: f64,
    /// Asset name or URL.
    pub video: String,
    pub video_loop: bool,
    pub video_muted: bool,
}

impl Default for Background {
    fn default() -> Self {
        Background {
            kind: "theme".into(),
            color: "#1e293b".into(),
            gradient: Gradient::default(),
            image: String::new(),
            size: "cover".into(),
            position: "center".into(),
            repeat: false,
            opacity: 1.0,
            video: String::new(),
            video_loop: true,
            video_muted: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Gradient {
    /// "linear" or "radial".
    pub kind: String,
    pub from: String,
    pub to: String,
    pub angle: f64,
}

impl Default for Gradient {
    fn default() -> Self {
        Gradient {
            kind: "linear".into(),
            from: "#4f46e5".into(),
            to: "#0ea5e9".into(),
            angle: 135.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Elements
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Element {
    pub id: String,
    /// Identity used to match elements between slides for Magic Move
    /// (rendered as reveal.js `data-id`).
    pub link: String,
    /// Optional user-facing name shown in the build order list.
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Degrees, clockwise.
    pub rotation: f64,
    pub opacity: f64,
    pub locked: bool,
    /// Flat persistent editing group. Members retain their stacking and builds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<crate::groups::GroupFrame>,
    /// Uniform visual scale: preserves typography, strokes and filters when a
    /// group is resized, including after ungrouping.
    #[serde(skip_serializing_if = "is_unit_scale")]
    pub content_scale: f64,
    pub style: BoxStyle,
    pub build: Build,
    /// Click action during the presentation.
    pub action: Action,
    /// Historical input for a chart/table. Content remains authoritative;
    /// editing its cells or series never rewrites this original text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_source: Option<DataSource>,
    /// In a layout: each slide made from the layout gets a copy of its own
    /// to fill in. Other objects of a layout show on its slides as they are.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub placeholder: bool,
    /// On a slide: the layout placeholder this object was made from, whose
    /// position and style it follows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inherit: Option<Inherit>,
    pub content: Content,
}

/// The tie between a slide's object and a placeholder of its layout.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Inherit {
    /// Id of the placeholder in the slide's layout.
    pub from: String,
    /// The object was moved, resized or rotated on its slide: it keeps that
    /// when the layout changes.
    pub own_geometry: bool,
    /// The same for its style.
    pub own_style: bool,
}

impl Default for Element {
    fn default() -> Self {
        let id = new_id("e");
        Element {
            link: id.clone(),
            id,
            name: String::new(),
            x: 0.0,
            y: 0.0,
            w: 200.0,
            h: 100.0,
            rotation: 0.0,
            opacity: 1.0,
            locked: false,
            group: None,
            content_scale: 1.0,
            style: BoxStyle::default(),
            build: Build::default(),
            action: Action::default(),
            data_source: None,
            placeholder: false,
            inherit: None,
            content: Content::Text(TextContent::default()),
        }
    }
}

/// Exact delimited input and the interpretation chosen when generating data.
/// `name` is a display filename, never a filesystem path.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DataSource {
    pub text: String,
    pub name: String,
    pub delimiter: String,
    /// "csv" or the explicitly selected "pgfplots" brace/LaTeX extension.
    pub dialect: String,
    pub header: bool,
    pub transpose: bool,
    pub roles: Vec<String>,
    /// Current data has subsequently been edited independently of the source.
    pub edited: bool,
}

impl Default for DataSource {
    fn default() -> Self {
        Self {
            text: String::new(),
            name: String::new(),
            delimiter: ",".into(),
            dialect: "csv".into(),
            header: false,
            transpose: false,
            roles: vec![],
            edited: false,
        }
    }
}

fn is_unit_scale(value: &f64) -> bool {
    *value == 1.0
}

impl Element {
    pub fn kind(&self) -> &'static str {
        self.content.kind()
    }

    /// Build steps a chart takes after its build-in when it builds by
    /// series (see `chart::series_steps`).
    pub fn series_steps(&self) -> u32 {
        if self.build.effect.is_empty() || self.build.delivery != "series" {
            return 0;
        }
        match &self.content {
            Content::Chart(c) => crate::chart::series_steps(c),
            _ => 0,
        }
    }

    /// Gives the element (and its Magic Move link) a fresh identity.
    pub fn reidentify(&mut self) {
        self.id = new_id("e");
        self.link = self.id.clone();
    }
}

/// Box decoration shared by every element kind. For shapes, `fill` and the
/// border describe the shape itself rather than its bounding box.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct BoxStyle {
    pub fill: String,
    pub border_color: String,
    pub border_width: f64,
    /// "solid", "dashed" or "dotted".
    pub border_style: String,
    pub radius: f64,
    /// "none", "soft", "medium", "hard" or "glow".
    pub shadow: String,
    pub shadow_color: String,
    pub padding: f64,
}

impl Default for BoxStyle {
    fn default() -> Self {
        BoxStyle {
            fill: String::new(),
            border_color: "#94a3b8".into(),
            border_width: 0.0,
            border_style: "solid".into(),
            radius: 0.0,
            shadow: "none".into(),
            shadow_color: "rgba(0,0,0,0.35)".into(),
            padding: 0.0,
        }
    }
}

/// Build-in / build-out animations, mapped to reveal.js fragments.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct Build {
    /// reveal.js fragment style for the build-in ("" = none).
    pub effect: String,
    /// Step at which the build-in happens (1-based, `data-fragment-index`).
    pub order: u32,
    /// Fragment style for the build-out ("" = none), e.g. "fade-out".
    pub out_effect: String,
    pub out_order: u32,
    /// Charts: "series" builds the chart first, then one series (pie and
    /// donut: one slice) per step after `order`. "" = all at once.
    pub delivery: String,
    /// Motion path: points the element moves through, as offsets of its
    /// center from where it stands (the first point is `[0, 0]`). Fewer than
    /// two points = no motion path.
    pub path: Vec<[f64; 2]>,
    /// Curves through the points instead of straight segments.
    pub path_smooth: bool,
    /// Step at which the element moves along its path.
    pub path_order: u32,
    /// Seconds (0 = default).
    pub path_duration: f64,
}

impl Build {
    pub fn has_path(&self) -> bool {
        self.path.len() >= 2
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Action {
    /// "none", "url" or "slide".
    pub kind: String,
    pub url: String,
    pub slide: String,
}

impl Default for Action {
    fn default() -> Self {
        Action {
            kind: "none".into(),
            url: String::new(),
            slide: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Content {
    Text(TextContent),
    Shape(ShapeContent),
    Image(ImageContent),
    Video(VideoContent),
    Code(CodeContent),
    Math(MathContent),
    Embed(EmbedContent),
    Table(TableContent),
    Chart(ChartContent),
    Diagram(DiagramContent),
    Camera(CameraContent),
}

impl Default for Content {
    fn default() -> Self {
        Content::Text(TextContent::default())
    }
}

impl Content {
    pub fn kind(&self) -> &'static str {
        match self {
            Content::Text(_) => "text",
            Content::Shape(_) => "shape",
            Content::Image(_) => "image",
            Content::Video(_) => "video",
            Content::Code(_) => "code",
            Content::Math(_) => "math",
            Content::Embed(_) => "embed",
            Content::Table(_) => "table",
            Content::Chart(_) => "chart",
            Content::Diagram(_) => "diagram",
            Content::Camera(_) => "camera",
        }
    }

    /// The rich text carried by this element, if any.
    pub fn text(&self) -> Option<&RichText> {
        match self {
            Content::Text(t) => Some(&t.text),
            Content::Shape(s) => Some(&s.text),
            _ => None,
        }
    }

    pub fn text_mut(&mut self) -> Option<&mut RichText> {
        match self {
            Content::Text(t) => Some(&mut t.text),
            Content::Shape(s) => Some(&mut s.text),
            _ => None,
        }
    }
}

/// Sanitized rich text plus its paragraph-level style.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct RichText {
    pub html: String,
    /// Shown in the editor while `html` is empty; never presented.
    pub placeholder: String,
    pub style: TextStyle,
}

impl RichText {
    pub fn is_empty(&self) -> bool {
        let stripped = self.html.replace("<br>", "").replace("<p>", "").replace("</p>", "").replace("&nbsp;", "");
        stripped.trim().is_empty()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TextStyle {
    /// "title", "subtitle", "heading", "body", "caption" or "quote". Roles
    /// pull fonts and colors from the theme.
    pub role: String,
    /// Empty = from the theme.
    pub font_family: String,
    pub font_size: f64,
    /// 0 = from the role/theme.
    pub font_weight: u16,
    pub italic: bool,
    /// Not italic even where the role is (quotes).
    pub upright: bool,
    /// Empty = from the theme.
    pub color: String,
    /// Empty = theme; otherwise "left", "center", "right" or "justify".
    pub align: String,
    /// "top", "middle" or "bottom".
    pub valign: String,
    /// 0 = from the role.
    pub line_height: f64,
    /// In em.
    pub letter_spacing: f64,
    /// "", "none", "uppercase", "lowercase" or "capitalize".
    pub transform: String,
    /// Space after paragraphs, in em. None = theme. Old numeric values remain
    /// explicit overrides; omit inherited values so old readers can open them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paragraph_spacing: Option<f64>,
    /// Grow the box vertically to fit the text.
    pub auto_height: bool,
    /// "none", "soft", "hard" or "glow".
    pub shadow: String,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            role: "body".into(),
            font_family: String::new(),
            font_size: 32.0,
            font_weight: 0,
            italic: false,
            upright: false,
            color: String::new(),
            align: String::new(),
            valign: "top".into(),
            line_height: 0.0,
            letter_spacing: 0.0,
            transform: String::new(),
            paragraph_spacing: None,
            auto_height: true,
            shadow: "none".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct TextContent {
    #[serde(flatten)]
    pub text: RichText,
    /// The box lists references instead of holding text of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub references: Option<crate::citations::ReferenceList>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ShapeContent {
    /// See [`crate::shapes::SHAPES`].
    pub shape: String,
    /// Arrowheads for lines and arrows: "none", "arrow", "dot".
    pub start_cap: String,
    pub end_cap: String,
    pub text: RichText,
}

impl Default for ShapeContent {
    fn default() -> Self {
        let mut text = RichText::default();
        text.style.align = "center".into();
        text.style.valign = "middle".into();
        text.style.auto_height = false;
        text.style.font_size = 28.0;
        ShapeContent {
            shape: "rect".into(),
            start_cap: "none".into(),
            end_cap: "none".into(),
            text,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageContent {
    /// Asset name or URL. Empty = placeholder.
    pub src: String,
    pub alt: String,
    /// "cover", "contain" or "fill".
    pub fit: String,
    /// Focal point for "cover" in percent.
    pub focus_x: f64,
    pub focus_y: f64,
    pub flip_x: bool,
    pub flip_y: bool,
    pub grayscale: f64,
    pub blur: f64,
    pub brightness: f64,
    pub contrast: f64,
    pub saturate: f64,
    /// Intrinsic size, when known.
    pub natural_width: u32,
    pub natural_height: u32,
    /// Selected region of the original, in unflipped normalized coordinates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crop: Option<CropRect>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct CropRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl CropRect {
    pub fn valid(&self) -> bool {
        [self.x, self.y, self.w, self.h].iter().all(|v| v.is_finite())
            && self.x >= 0.0
            && self.y >= 0.0
            && self.w > 0.0
            && self.h > 0.0
            && self.x + self.w <= 1.0 + 1e-9
            && self.y + self.h <= 1.0 + 1e-9
    }
}

impl Default for ImageContent {
    fn default() -> Self {
        ImageContent {
            src: String::new(),
            alt: String::new(),
            fit: "cover".into(),
            focus_x: 50.0,
            focus_y: 50.0,
            flip_x: false,
            flip_y: false,
            grayscale: 0.0,
            blur: 0.0,
            brightness: 100.0,
            contrast: 100.0,
            saturate: 100.0,
            natural_width: 0,
            natural_height: 0,
            crop: None,
        }
    }
}

/// The presenter's camera, live during the presentation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CameraContent {
    /// Camera to show (a browser device id); "" = the system's default.
    pub device_id: String,
    /// Its name, for the inspector.
    pub device_label: String,
    /// Show the picture mirrored, like a selfie view.
    pub mirror: bool,
    /// "rect" or "circle".
    pub mask: String,
}

impl Default for CameraContent {
    fn default() -> Self {
        CameraContent {
            device_id: String::new(),
            device_label: String::new(),
            mirror: true,
            mask: "rect".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VideoContent {
    /// Asset name, direct URL, or a YouTube/Vimeo page URL.
    pub src: String,
    pub poster: String,
    pub autoplay: bool,
    pub looped: bool,
    pub muted: bool,
    pub controls: bool,
    /// "cover" or "contain".
    pub fit: String,
}

impl Default for VideoContent {
    fn default() -> Self {
        VideoContent {
            src: String::new(),
            poster: String::new(),
            autoplay: true,
            looped: false,
            muted: false,
            controls: true,
            fit: "contain".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CodeContent {
    pub code: String,
    pub language: String,
    pub line_numbers: bool,
    /// reveal.js step-by-step highlights, e.g. "1|2-3|5".
    pub highlight_steps: String,
    pub font_size: f64,
    pub title: String,
}

impl Default for CodeContent {
    fn default() -> Self {
        CodeContent {
            code: String::new(),
            language: "javascript".into(),
            line_numbers: true,
            highlight_steps: String::new(),
            font_size: 22.0,
            title: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MathContent {
    pub latex: String,
    pub font_size: f64,
    /// Empty = theme text color.
    pub color: String,
    /// Where the formula sits in its box; for a box that fits it, the side
    /// that stays put when the formula changes size.
    pub align: String,
    /// The box takes the size of the formula (the editor measures it), and
    /// resizing it scales the formula. Equations made before this kept their
    /// boxes.
    #[serde(default)]
    pub fit: bool,
}

impl Default for MathContent {
    fn default() -> Self {
        MathContent {
            latex: r"e^{i\pi} + 1 = 0".into(),
            font_size: 48.0,
            color: String::new(),
            align: "center".into(),
            fit: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EmbedContent {
    pub url: String,
    /// Keep the page interactive during the presentation.
    pub interactive: bool,
}

impl Default for EmbedContent {
    fn default() -> Self {
        EmbedContent {
            url: String::new(),
            interactive: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct TableContent {
    /// Cells as sanitized inline HTML, row-major.
    pub rows: Vec<Vec<String>>,
    pub header_row: bool,
    pub header_col: bool,
    pub striped: bool,
    pub font_size: f64,
    /// Empty = theme text color.
    pub color: String,
    pub header_fill: String,
    pub header_color: String,
    pub stripe_fill: String,
    pub grid_color: String,
    /// "left", "center" or "right".
    pub align: String,
}

impl Default for TableContent {
    fn default() -> Self {
        TableContent {
            rows: vec![
                vec!["Feature".into(), "Plan A".into(), "Plan B".into()],
                vec!["Speed".into(), "Fast".into(), "Faster".into()],
                vec!["Price".into(), "$10".into(), "$20".into()],
            ],
            header_row: true,
            header_col: false,
            striped: true,
            font_size: 26.0,
            color: String::new(),
            header_fill: "rgba(99,102,241,0.85)".into(),
            header_color: "#ffffff".into(),
            stripe_fill: "rgba(148,163,184,0.12)".into(),
            grid_color: "rgba(148,163,184,0.35)".into(),
            align: "left".into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ChartContent {
    /// One of `chart::CHART_TYPES`, e.g. "column", "stacked-bar", "pie".
    pub chart: String,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
    pub show_legend: bool,
    pub show_values: bool,
    pub show_grid: bool,
    pub font_size: f64,
    /// Empty = theme text color.
    pub color: String,
    /// Older files: stacked column, bar or area (now chart types of their own).
    pub stacked: bool,
    /// Heatmaps: the color of the highest value. Empty = theme color 1.
    pub scale_color: String,
    /// Sankey diagrams and networks: links between named nodes.
    pub links: Vec<Link>,
    /// Map charts: "world", a continent ("europe") or a country's code
    /// ("BRA") for its states or provinces (see maps.rs).
    pub map: String,
    /// World maps: "" (Equal Earth, every country in its true size) or
    /// "mercator" (the familiar web map). Continents and countries keep
    /// projections of their own.
    pub projection: String,
    /// Error bars of column, bar, line and dot charts: "" (none), "pm" (±
    /// an amount), "amounts" (how far below and above the value they reach)
    /// or "range" (where they end). The numbers are each series' `low` and
    /// `high` ("pm" reads `high`).
    pub error_bars: String,
    /// Ends of the value axis; `None` = from the data.
    pub axis_min: Option<f64>,
    pub axis_max: Option<f64>,
    /// Titles of the horizontal and the vertical axis.
    pub x_title: String,
    pub y_title: String,
    /// Dashed lines across the plot at values of the value axis.
    pub ref_lines: Vec<RefLine>,
}

impl Default for ChartContent {
    fn default() -> Self {
        ChartContent {
            chart: "column".into(),
            labels: vec!["Q1".into(), "Q2".into(), "Q3".into(), "Q4".into()],
            series: vec![
                Series {
                    name: "2025".into(),
                    values: [12.0, 19.0, 15.0, 24.0].map(Some).to_vec(),
                    ..Default::default()
                },
                Series {
                    name: "2026".into(),
                    values: [16.0, 22.0, 21.0, 31.0].map(Some).to_vec(),
                    ..Default::default()
                },
            ],
            show_legend: true,
            show_values: false,
            show_grid: true,
            font_size: 20.0,
            color: String::new(),
            stacked: false,
            scale_color: String::new(),
            links: Vec::new(),
            map: String::new(),
            projection: String::new(),
            error_bars: String::new(),
            axis_min: None,
            axis_max: None,
            x_title: String::new(),
            y_title: String::new(),
            ref_lines: Vec::new(),
        }
    }
}

/// A reference line of a chart, such as a target or a threshold.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct RefLine {
    pub value: f64,
    pub label: String,
}

/// A Mermaid diagram. The editor renders the source to SVG (light and dark
/// variants) and stores it, so presentations need no Mermaid library.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DiagramContent {
    pub source: String,
    /// "classic", "neutral", "forest", "neo", "redux" or "redux-color".
    pub style: String,
    /// "classic", "handDrawn" or "neo".
    pub look: String,
    /// "auto" (follow the theme), "light" or "dark".
    pub mode: String,
    pub svg_light: String,
    pub svg_dark: String,
    /// Inputs represented by the SVG cache; absent for legacy documents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rendered_for: Option<DiagramRenderInputs>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiagramRenderInputs {
    pub source: String,
    pub style: String,
    pub look: String,
}

impl Default for DiagramContent {
    fn default() -> Self {
        DiagramContent {
            source: "flowchart LR\n  A[Idea] --> B{Worth it?}\n  B -- Yes --> C[Build it]\n  B -- No --> D[Rethink]\n  D --> A".into(),
            style: "classic".into(),
            look: "classic".into(),
            mode: "auto".into(),
            svg_light: String::new(),
            svg_dark: String::new(),
            rendered_for: None,
        }
    }
}

/// A link of a Sankey diagram (a flow) or of a network (a connection).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub value: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Series {
    pub name: String,
    /// One per label; null where the data has no value (charts leave the
    /// point out, or draw nothing there).
    pub values: Vec<Option<f64>>,
    /// Empty = from the palette.
    pub color: String,
    /// Shape of the points of lines, dot plots and scatterplots (one of
    /// `chart::MARKERS`; empty = a dot).
    pub marker: String,
    /// Error bars, one entry per value (null: none), read as
    /// `ChartContent::error_bars` says.
    pub low: Vec<Option<f64>>,
    pub high: Vec<Option<f64>>,
}

impl Series {
    /// The value of row `i`, if it has a number.
    pub fn value(&self, i: usize) -> Option<f64> {
        self.values.get(i).copied().flatten().filter(|v| v.is_finite())
    }

    /// The values that are numbers.
    pub fn numbers(&self) -> impl Iterator<Item = f64> + '_ {
        self.values.iter().flatten().copied().filter(|v| v.is_finite())
    }

    /// The values, NaN where there is none.
    pub fn plain(&self) -> Vec<f64> {
        self.values.iter().map(|v| v.unwrap_or(f64::NAN)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn element_round_trips_through_json() {
        let el = Element {
            content: Content::Shape(ShapeContent::default()),
            ..Default::default()
        };
        let json = serde_json::to_value(&el).unwrap();
        assert_eq!(json["content"]["kind"], "shape");
        let back: Element = serde_json::from_value(json).unwrap();
        assert_eq!(back, el);
    }

    #[test]
    fn chart_values_can_be_missing() {
        let s: Series = serde_json::from_str(r#"{"name":"A","values":[1.5,null,3]}"#).unwrap();
        assert_eq!(s.values, [Some(1.5), None, Some(3.0)]);
        assert_eq!(s.value(1), None);
        assert_eq!(s.numbers().sum::<f64>(), 4.5);
        assert_eq!(serde_json::to_value(&s).unwrap()["values"], serde_json::json!([1.5, null, 3.0]));
        // Missing values compare equal, so a chart with gaps can be saved clean.
        assert_eq!(s.clone(), s);
    }

    #[test]
    fn world_maps_keep_their_projection() {
        let c: ChartContent = serde_json::from_str(r#"{"chart":"map","map":"world","projection":"mercator"}"#).unwrap();
        assert_eq!(c.projection, "mercator");
        assert_eq!(serde_json::to_value(&c).unwrap()["projection"], "mercator");
        // Files from before the choice are drawn in Equal Earth, as they were.
        let older: ChartContent = serde_json::from_str(r#"{"chart":"map","map":"world"}"#).unwrap();
        assert_eq!(older.projection, "");
    }

    #[test]
    fn text_content_is_flat() {
        let el = Element::default();
        let json = serde_json::to_value(&el).unwrap();
        assert_eq!(json["content"]["kind"], "text");
        assert!(json["content"]["style"].is_object());
        assert!(json["content"]["html"].is_string());
    }

    #[test]
    fn new_equations_fit_their_boxes_and_older_ones_keep_them() {
        assert!(MathContent::default().fit);
        let old: Element = serde_json::from_str(r#"{"content":{"kind":"math","latex":"x","fontSize":40}}"#).unwrap();
        assert!(matches!(old.content, Content::Math(ref m) if !m.fit && m.align == "center"));
    }

    #[test]
    fn partial_json_fills_defaults() {
        let deck: Deck = serde_json::from_str(r#"{"title":"x","slides":[{"elements":[{"content":{"kind":"image"}}]}]}"#).unwrap();
        assert_eq!(deck.width, 1280);
        assert_eq!(deck.slides.len(), 1);
        assert!(matches!(deck.slides[0].elements[0].content, Content::Image(_)));
    }

    #[test]
    fn normalize_fixes_ids_and_first_slide() {
        let mut deck = Deck::default();
        let mut s = Slide {
            nested: true,
            ..Default::default()
        };
        let e = Element::default();
        s.elements.push(e.clone());
        s.elements.push(e);
        deck.slides.push(s.clone());
        deck.slides.push(s);
        deck.normalize();
        assert!(!deck.slides[0].nested);
        assert_ne!(deck.slides[0].id, deck.slides[1].id);
        assert_ne!(deck.slides[0].elements[0].id, deck.slides[0].elements[1].id);
    }

    #[test]
    fn duplicate_keeps_links() {
        let mut s = Slide::default();
        s.elements.push(Element::default());
        let d = s.duplicate();
        assert_ne!(d.id, s.id);
        assert_ne!(d.elements[0].id, s.elements[0].id);
        assert_eq!(d.elements[0].link, s.elements[0].link);
    }

    #[test]
    fn rich_text_emptiness() {
        let mut t = RichText::default();
        assert!(t.is_empty());
        t.html = "<p><br></p>".into();
        assert!(t.is_empty());
        t.html = "<p>Hi</p>".into();
        assert!(!t.is_empty());
    }
}
