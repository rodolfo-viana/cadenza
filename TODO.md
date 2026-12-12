# Next improvements

Planning checklist for the next working session, following the 0.3.5 Theme Builder work. These are the features selected for follow-up; the current implementation is noted where it already covers part of the request.

## Editable slide masters and layouts

Implemented with one master per presentation and one level of inheritance (layout → slide).

- [x] Create, edit, duplicate and reuse custom layouts, with placeholders and shared elements such as logos and footers. The master is edited but not duplicated: a presentation has one.
- [x] Define inheritance for position, dimensions and styles, with explicit per-slide overrides and a way to restore inherited values.
- [x] Apply layout changes to existing slides while preserving their content and intentional overrides.
- [x] Include reusable layouts in presentation files and preserve compatibility with existing files.
- [ ] Include reusable layouts in `.cadenza-theme` files.
- [ ] Carry a slide's master and shared objects along when it is pasted into another presentation.
- [ ] Support more than one master in a presentation.
- [x] Verify, in automated tests, that changing a shared object or a placeholder updates the intended slides, survives saving/reopening, works in the show and in exports and can be undone.
- [x] Exercise layout mode in the native application on Linux.
- [ ] Exercise layout mode in the native application on Windows.

## References and citations

Implemented with two built-in styles, numbered and author–year.

- [x] Keep a list of references in the presentation, imported from and exported to BibTeX, or typed in a form.
- [x] Cite in any text with Pandoc's syntax (`[@key]`) or a picker, numbered in order of citation or as author–year.
- [x] Insert a reference list that Cadenza writes from the citations, and report citations without a reference.
- [ ] Support CSL styles (APA, ABNT, IEEE and journal formats).
- [ ] Look references up by DOI, and flow a long reference list across slides by itself.
- [ ] Read a large BibTeX file off the main thread, with progress.

## Format painter

Available in version 0.3.6, from the toolbar brush or with Ctrl+Alt+C (copy formatting) and Ctrl+Alt+V (apply it). Selected characters give their character formatting; a text box or shape gives its text and paragraph defaults; any object gives its fill, border, corners, shadow and padding; an image also gives its adjustments to another image.

- [x] Copy and apply text or object formatting without replacing content, geometry, links or animations.
- [x] Define clearly which properties are copied for text selections, text boxes and other object types.
- [x] Support one-time application and repeated application, with a visible active state and Escape to cancel.
- [x] Make each application undoable and accessible through the keyboard.

## Find and replace

Implemented for text boxes, shape text, table cells and optional speaker notes (Ctrl+F or Ctrl+H). Code, equations, chart labels and diagram source are not searched.

- [x] Find text across slides, show matches and navigate to the matching slide and text box.
- [x] Replace one match or all matches, preserving surrounding rich-text formatting.
- [x] Provide case matching and clear scope controls; decide whether speaker notes are included.
- [x] Show the number of replacements and make Replace All a single Undo step.

## Persistent object groups

Implemented as flat groups with proportional visual scaling and Alt-click member selection (Ctrl+G to group, Ctrl+Shift+G to ungroup). Grouping groups merges them into one; nested groups and group-level animations are not part of the model.

- [x] Group and ungroup objects while preserving their positions, styles and relative stacking order.
- [x] Move, resize and rotate a group; define how to select and edit an individual member.
- [x] Preserve groups through duplication, copy/paste, saving/reopening and exports.
- [x] Specify interactions with locking, animation and stacking; start with a clear, bounded grouping model.

## Comments

Implemented as a Comments tab in the inspector with pins on the canvas.

- [x] Anchor comments to slides or objects, with author, timestamp, replies and resolve/reopen actions.
- [x] Store comments in the presentation and preserve them when sharing the editable file.
- [x] Keep comments out of the audience view and presentation exports.
- [x] Handle deletion of a commented object explicitly so feedback is not silently lost.
- [x] Exercise the review workflow in the native application on Linux.
- [ ] Exercise the review workflow in the native application on Windows.

## Persistent version history

Implemented as named versions kept inside the presentation file.

- [x] Add named checkpoints and a history view with timestamps and previews.
- [x] Restore an earlier version as a new current version while retaining the state it replaces.
- [x] Preserve the media and fonts referenced by each retained version.
- [x] Decide storage location, portability, retention and size limits: inside the `.cadenza` file, written on Save; 50 named and 10 automatic versions; 64 MB of slide data per version.
- [ ] Typeset equations and highlight code in the history's preview.
- [ ] Read a version's slides from the file only when it is previewed or restored, instead of extracting the whole history when the file is opened.
- [ ] Offer saving a copy without history and comments, for sharing.
- [x] Exercise saving, reopening and restoring in the native application on Linux.
- [ ] Exercise saving, reopening and restoring in the native application on Windows.

## Visual image cropping and framing

Implemented as a visual source-region editor. Existing Fill, Fit, Stretch and numerical focus controls remain available and fit the cropped region into the slide's frame. The original image is never rewritten.

- [x] Drag crop handles and reposition the selected source region, with a visible preview of the original image and an unchanged slide frame.
- [x] Support aspect-ratio constraints and resetting the crop without modifying the original asset.
- [x] Keep existing image settings compatible and preserve the crop in saved files and exports.
- [x] Verify the Linux interaction, including Apply/Undo/Redo and keyboard controls.
- [x] Verify the interaction on Windows/WebView2, including ratio, drag, reset and Apply/Undo/Redo: done on 2026-11-14 in the native application on Windows 11 (WebView2 157).

## Stacking order: bring forward and send backward

This feature already exists: **Bring to Front**, **Bring Forward**, **Send Backward** and **Send to Back** are in the command registry, canvas context menu and Format inspector. The follow-up is to make these controls easier to discover and use.

- [ ] Review placement, icons and labels so the difference between moving one layer and moving to the front/back is clear.
- [ ] Evaluate an object/layers list for selecting obscured elements and seeing their order.
- [ ] Verify multiple selections, relative order, locking and Undo/Redo, and integrate the behavior with persistent groups.
- [ ] Document the menu paths and keyboard shortcuts.

## Verification for each implementation

Use the existing Rust operations and shared renderer so editing, presenting and exporting remain consistent.

- [ ] Cover changed behavior with focused tests, including old-file compatibility where the document model changes.
- [x] Exercise these four editing tools in the actual app on Linux and the Windows VM, including save/reopen and Undo/Redo.
- [ ] Update interface translations, documentation and relevant screenshots.
