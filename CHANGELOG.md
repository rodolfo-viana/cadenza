# Changelog

Notable changes to Cadenza. Each version's section is also shown on its GitHub release page.

## Unreleased

References and citations, an editable master with layouts, review comments and a version history kept in the presentation file.

### New

- Keep a list of references in the presentation: import and export BibTeX, paste entries or type them in a form. Cite in any text with `[@key]` or the citation picker (Ctrl+Shift+K), numbered in order of citation or as author–year, and insert a reference list that Cadenza writes from the citations. Citations without a reference are marked and reported.
- Edit the master and the layouts of a presentation. Objects on the master show on every slide; a layout's placeholders give each slide its own box, which follows the placeholder's position, size and style until it is changed on the slide. Reset to Layout restores it, and slides can be moved to another layout with their content.
- Comment on slides and objects in the inspector's Comments tab, with replies and resolve/reopen. Comments are saved in the presentation and are never shown in a presentation, an export or a print.
- Save named versions of a presentation and browse, preview and restore them later. Versions are kept inside the `.cadenza` file with the media they use; restoring keeps what it replaces and can be undone.

### Changes

- The file format version is unchanged: earlier presentations open as before. Cadenza 0.3.7 and earlier open presentations that use these features, but drop the references, layouts, comments and version history when they save them.
- Translate the new interface to Brazilian and European Portuguese. Other languages show it in English until translated.
- New app icon, also shown on the welcome screen and in the media browser's bar.

### Fixes

- The translation tooling reads the interface strings of Rust files that declare a test module at the top, such as the undo labels of operations; they were being left out of the translation manifest.
- PowerPoint export leaves out text boxes, images and videos that were left empty, as a presentation does. Their editor prompts ("Slide title", "Double-click to choose an image") were being written into the file as pictures.

### Verification

- Add Rust tests for the BibTeX reader, citations, layouts, comments and versions through the same operations, package format and renderer the editor uses, Node tests of the interface logic, and a browser regression page that shows a document rendered by Rust in the real interface. The Linux application was then driven end to end in an isolated profile (references, citations, layouts, comments, versions, recovery after a crash, the HTML, website, BibTeX and PowerPoint exports, and presenting). The Windows application has not been exercised with these features.
- Two independent reviews of the backend and of the interface were run before release, and their findings fixed with regression tests: bounded reading of hostile BibTeX and citation text, version ids that cannot collide with the history's index, comments kept out of the clipboard, exports unaffected by media that only an unused layout holds, and edits in progress ended before a version is restored or a citation key renamed.

## 0.3.7 — 2026-12-10

Cadenza 0.3.7 fixes the inspector's Document tab, which stopped the editor window from updating in 0.3.6, and has a new app icon.

### Fixes

- Opening the inspector's Document tab no longer stops the window from updating. In 0.3.6 the tab failed to open and the window kept showing stale content: later edits were applied without being drawn, and dialogs such as the unsaved changes prompt did not appear.
- The Document tab's PowerPoint import details button reopens the conversion report of an imported presentation.

### Changes

- New app icon, also shown on the welcome screen and in the media browser's bar.
- Update the Rust dependencies roxmltree, zip and ureq.

### Security

- Update the cookie crate to 0.18.3 for [GHSA-8wcq-xq25-7fhm](https://github.com/advisories/GHSA-8wcq-xq25-7fhm), in which private cookie nonces can repeat in processes that fork. Cadenza was not exposed: it builds the crate without private cookies.

### Verification

- Add browser regression tests that render every inspector tab and reopen the import report from the Document tab. Both fixes were checked in the native Linux application.

## 0.3.6 — 2026-11-17

Cadenza 0.3.6 adds PowerPoint import/export and new editing tools for text, images, diagrams and equations, with fixes verified in the native Linux and Windows applications.

### New

- Import and export PowerPoint `.pptx` presentations, retaining editable content where supported and showing explicit conversion reports for approximated, rasterized or omitted features. Keep a `.cadenza` copy for full-fidelity editing.
- Find and replace across slide text, shape text and table cells, optionally including speaker notes, with one-step Undo for Replace All.
- Copy formatting between objects or selected characters with Format Painter, including a Keep applying mode.
- Crop images visually with free or fixed aspect ratios while retaining the original asset; group objects for persistent move, resize and rotation with individual member editing.
- Edit equations visually with MathLive and an on-screen math keyboard, or continue using LaTeX source. Both editing and rendering work offline.
- Build diagrams from editable blocks and connections, with galleries for common structures and a Mermaid source tab that preserves advanced or invalid source.
- Inspect and reapply the original CSV stored with charts and tables without overwriting it when editing displayed data.
- Configure and replay a slide's incoming transition directly in the inspector.

### Fixes

- Save, close and presentation requests now remain tied to the document that initiated them, including while a dialog, rendering operation or native response is pending.
- Closing a window uses the same checked document-closing flow as closing a presentation.
- Starting a presentation no longer marks other editor windows as presenting, and Last reaches the final vertical subslide and its final build.
- Format Painter preserves transparent/default fills across text and shapes.
- PDF export waits for a decoded video frame before replacing the video with a still, including when WebKit omits frame callbacks for offscreen media.
- Harden browser regression transports and assertions against prototype pollution and misleading HTML or URLs.

### Security

- Update Rust dependencies and the KaTeX/Mermaid distributions for known security advisories, including their bundled DOMPurify. Six advisories remain, none with a compatible fix: glib 0.18 (RUSTSEC-2024-0429), which Tauri's GTK 3 stack requires and for which no call path from Cadenza was found, and maintenance notices for chrono, proc-macro-error, zvariant, zvariant_derive and zbus_names.

### Verification

- Expand regression coverage for editing, diagrams, equations, transitions, PDF/PPTX conversion and presentation navigation. Windows CI now runs the JavaScript and Edge browser suites as well as Rust checks.
- Verify native saving, reopening, crash recovery, presentation and HTML/PDF/PPTX exports on Linux and Windows. PowerPoint conversion remains subject to the documented interoperability limits.

## 0.3.5 — 2026-11-14

The Theme Builder now has separate Theme, Typography, Paragraphs, Lists and Colors sections, with previews of paragraphs and all nine list levels.

- Set paragraph alignment, line spacing, space before/after, left/right indents and first-line or hanging indents.
- Customize bullets, numbering, indentation, item spacing, marker color and marker size at each list level, or start from Classic, Outline and Minimal presets.
- Set body font weight and heading line spacing. Settings travel with theme files, presentations and reveal.js exports.
- Existing text boxes retain explicit formatting. Choose to adopt theme paragraph settings across a presentation in one undoable action, or reset a selected text box from the Format panel.
- Saving a theme commits the field being edited. Failed application keeps the builder open, and late preview responses cannot replace a newer preview.
- Changing a media search, provider or tab discards earlier results, previews and errors immediately.
- Update Rust dependencies, including rustls 0.23.46 for four Dependabot advisories, and refresh the pinned CI actions.

## 0.3.4 — 2026-10-22

World maps can use the Mercator projection, and menus, dialogs and the inspector work from the keyboard. Unsaved work, saved files and exports are kept safer, and this version fixes many problems found in test passes on Linux and Windows.

### New

- World maps have a Projection setting: Equal Earth, as before (every country in its true size), or Mercator, the familiar web map.
- Menus work from the keyboard: the arrow keys open and leave submenus (mirrored in Arabic), and the focus goes back where it was when a menu closes.
- Dialogs start at their first field, keep Tab inside and give the focus back when they close. Escape in a menu inside a dialog closes just the menu.
- The toolbar's Shape picker works from the keyboard: arrow keys, Home and End, Enter to insert, Escape to close.
- Clicking a label in the inspector puts the cursor in its field, and menus and dialogs say what they are to screen readers.

### Changes

- A presentation's custom CSS styles only its slides in the editor, so a rule in someone else's presentation can't hide or restyle Cadenza's own controls. Shows and exports use it as before.
- To export a website again, pick the earlier export's index.html: its files are replaced and any others in the folder are kept. An export that fails leaves the earlier one as it was.
- Exporting a presentation whose media or font files are missing is refused, as saving is, instead of leaving them out.
- A large video or a download that arrives after you moved to another slide, or while you type, goes to the slide it was picked for without taking you there, and a note says where.
- Large images and videos are copied a piece at a time, so they no longer fill memory or hold up other windows.
- Picking a Google font embeds every script it covers (Arabic, Devanagari, Bengali…) and every part of Chinese, Japanese and Korean fonts, so text in those scripts uses the font.
- Chart labels show small values with two significant digits and tiny or huge ones in scientific notation, instead of 0 or long strings of digits. Slices under half a percent show their share.
- Pie and donut value labels that would cover one another are left out.
- Open Recent tells presentations with the same name apart by their folders.

### Fixes

- Titles, headings and quotes were set in the body font (Paper's and Forest's serif headings, Mono's monospace), and customizing a built-in theme started from the default fonts.
- Values near the limits of floating point (such as 1e308) in a chart crashed Cadenza.
- Focusing a toggle switch could scroll the whole window away; on Windows, nothing brought it back.
- Tab in the inspector moved the selection on the canvas instead of going to the next control.
- A rename typed in the toolbar was lost on Save, and an inspector edit that couldn't be applied let Save write the old value.
- Adding or removing table rows or columns while typing in a cell put the table back as it was.
- Fast arrow-key nudges moved objects less than the keys pressed.
- A diagram whose style changed while it was being drawn showed its old source, and a click on Look or Colors right after typing in the source was lost.
- A recovery snapshot that couldn't be written (full disk) was taken for written, so installing an update could reopen older work.
- With two windows open after a crash, the same unsaved work could be recovered twice, or discarded while open in the other window, which deleted its media.
- A recovery snapshot Cadenza couldn't read was deleted at once; it is now kept for 30 days.
- Where a file system refuses to save over a file, saving deleted the old file before the new one was in place.
- On systems without a keychain, a damaged API key file was replaced by one holding only the key being saved.
- Installing an update could lose text still being typed in a window.
- Markdown import cut code short at "---", "--" or "Note:" inside a code block, and kept only the first image of a slide (none on slides with code).
- A map row labeled "-99" or "99" was colored as Somaliland or Norway.
- The data grid of a scatterplot made with Chart from Data was empty, and Add Row replaced its points with zeros. Error bars could come from another row than their value.
- Parliament charts with more than 2,000 seats labeled each party with its number of dots instead of its seats, and small parties could lose their dot.
- Links that merely mention youtube.com or vimeo.com were taken for videos, when pasted or copied from the browser.
- YouTube links of the /embed/ kind were refused as private or removed, and links typed without https:// in the Media Library did nothing.
- A Media Library photo that finished downloading closed a dialog opened meanwhile, and its credit line ended the text being typed or went missing.
- On Linux, the YouTube browser could crash on video pages when WebKit's DMA-BUF renderer was turned off (a common workaround on NVIDIA).
- On Windows, a Web Page printed or saved as PDF lost its page's background.
- On Linux, a name typed with its extension in an export's save dialog ("talk.html") got it twice, and so did Theme Builder exports.
- The presenter display's timer started again by itself after Pause, and long notes jumped back to the top during a slide's builds.
- `\vec` drew its arrow under the letter in the editor.
- In the light interface theme, submenus were white text on white.
- In Arabic, keyboard shortcuts were shown reordered, with mirrored brackets.
- Long inspector labels (in Portuguese, for example) were cut off.
- Undo and Redo named actions in English in every language, and Duplicate showed as "Undo Paste".
- Unsaved work found after a crash was listed as "Untitled Presentation" in English.
- The Shape picker ignored Escape, and the next click elsewhere only closed it.
- A disabled menu item could be run by pointing at it and pressing Enter.
- Dragging slides, resizing the notes or scrubbing a number could get stuck when the system cancelled the gesture.


## 0.3.3 — 2026-10-17

Cadenza now installs new versions itself, charts get error bars, dot plots and Chart from Data, and text boxes fit their text exactly. There is no macOS version any longer.

### New

- Updates: when Cadenza starts, it looks for a newer version and offers to download and install it. Cadenza then restarts and reopens the presentations you had open, unsaved changes included. Skip This Version and Not Now put it off, Check for Updates… in the main menu looks again, and Settings can turn the check off. Versions up to 0.3.2 can't do this yet, so install this one by hand.
- Chart from Data (Chart > From Data…, or Edit as CSV… on a chart): paste cells from a spreadsheet or open a CSV file, see a preview of every chart the data makes, and insert one. It reads commas, semicolons or tabs, decimal commas and pgfplots tables, and guesses what each column holds (labels, values, error bars, groups), which you can change.
- Error bars on column, bar, line and dot charts: ± an amount, − and + amounts, or lower and upper ends.
- Dot plots: a point per category for each series, on an axis that follows the data instead of starting at zero.
- Point shapes for lines, dot plots and scatterplots: circle, ring, square, triangle or diamond, filled or open.
- Charts can have ends of the value axis of your own, axis titles and dashed reference lines with a label.
- Equation boxes fit their formula, and dragging a corner scales the formula. Equations in older presentations keep their boxes until you turn on Fit box to equation.

### Changes

- No more macOS version: it could not be tested on a Mac. Releases have installers for Linux and Windows.
- Grow box to fit text is now Fit box to text: the box is exactly as tall as its text and shows only its left and right handles. Typing a height turns it off.
- A new text box opens for typing, and one left empty goes away again.
- With all of a box's text selected, Font, Size and Color change the box, so its line height, bullets and numbers follow.
- Undo and Redo select what they brought back or changed.
- Tables grow to hold their rows.
- Empty cells in a chart's data stay empty: charts leave them out instead of drawing zero.
- Axis labels get the decimals their step needs, and long category labels wrap onto more lines.
- During a show, links in text open in the browser; in exported presentations, in a new tab.

### Fixes

- Clicking a link in a text box replaced the editor with the web page.
- On Linux, Ctrl+Z and Ctrl+Y did nothing while editing text or table cells.
- Pressing Enter in the Size, color or link field with text selected replaced the text with an empty paragraph.
- Undo from the toolbar while editing text brought the undone text back at the next key.
- Text boxes had extra space below their text, and bottom- or middle-aligned text sat too high.
- A box placed on a ruler guide couldn't be resized.
- The inspector could show the wrong size and color for selected text.
- Copying with nothing selected emptied the clipboard.
- On Linux, images copied from other apps didn't paste.
- Slide background videos didn't fill the slide in the editor and didn't play in single-file HTML exports.
- The Theme Builder's Export menu opened behind the dialog.
- The teleprompter didn't start scrolling when opened during a slide.
- A diagram drawn just before a show, printout or export came out empty.
- Markdown import dropped the text of slides with code or a diagram.
- Typing "name.cadenza" in the save dialog saved "name.cadenza.cadenza".
- With many recovered presentations, the welcome screen pushed the Recent list out of view.
- In French, Hindi, Italian, Portuguese, Russian, Turkish and Chinese, the Heading text style had the same name as Title.

## 0.3.2 — 2026-10-15

Fixes for Windows: starting a show or printing no longer freezes Cadenza, and PDFs come out a slide per page. Plus fixes to charts, equations and editing.

### Changes

- On Windows, the print window's Save PDF… writes a PDF with one slide per page, without margins or browser headers. Print… still opens the print dialog.
- Printouts and PDFs show each video's first frame and the picture of YouTube videos, instead of black or empty boxes.
- On small screens or with large text scaling, Cadenza's windows open maximized, so nothing hides behind the taskbar.

### Fixes

- On Windows, Play, Print / Export PDF and New Window froze the whole app.
- Starting a show again, or printing again with the print window still open, failed with an error.
- On Windows with one screen, the presenter display covered the slides when a show started.
- After clicking a YouTube or Vimeo video during a show, the arrow keys and Escape stopped working.
- On Windows, the editor didn't get the keyboard back after the YouTube, Vimeo or GIPHY browser closed.
- Ctrl+S while typing in a chart's data table left out the cell being typed.
- Turning a Sankey diagram or a network graph into another chart type failed.
- Changing the chart type reset the colors picked for its series.
- A donut chart with a single value was drawn as a full disc instead of a ring.
- Escape in an inspector field applied what was typed instead of cancelling it.
- Clicking into a number field didn't select the number, so typing added to it.
- Text with inline math stayed as LaTeX source after clicking into it and out again without changes.
- Changing the slide size didn't scale motion paths or the font sizes of parts of a text.
- The default title of new presentations, the Theme Builder's preview and the name of a customized theme are now in the interface language.

## 0.3.1 — 2026-10-15

Ten new chart types plus maps of the world, continents and countries, charts that build one series at a time, motion paths, and the presenter's live camera on a slide.

### New

- New chart types: stacked column, stacked bar, streamgraph, treemap, parliament, scatterplot, heatmap, candlestick, Sankey diagram and network graph. Sankey diagrams and network graphs take a list of links (from, to, value).
- Map charts: the world, a continent, or a country's states or provinces, colored by value. Rows name regions in any of Cadenza's languages or by code, Add All Regions fills in the table, and faraway parts (Alaska, the Canary Islands…) get boxes of their own. Map data comes from Natural Earth.
- Charts can build one series at a time (pie and donut: one slice at a time; parliament: one party at a time).
- Motion paths: Animate ▸ Motion Path ▸ Draw Path, then click points on the slide. The object moves along the path at its build step, in straight lines or a smooth curve.
- Live camera (Media ▸ Live Camera): the presenter's camera on a slide, mirrored or not, as a rectangle or a circle. Only the audience window shows it, and only while you present in Cadenza; exported presentations and printouts leave it out.
- Four Wipe build effects.
- Images from a link: paste the address of an image, a Wikimedia Commons or Wikipedia file, or a web page in the photo search of the Media Library. Wikimedia files bring their author and license for the photo credit.
- Ctrl+B, Ctrl+I and Ctrl+U work on selected text boxes too, not only on text being edited.
- The About dialog shows who makes Cadenza and links to its repository.

### Changes

- With some text selected, Font, Size and Color change only that text, like Bold and Italic. Select the box to change all of its text.
- Stacked column, bar and area charts are chart types of their own instead of a switch. Stacked charts in older presentations stay stacked.

### Fixes

- Bold and Italic on a selected text box couldn't turn off the bold of titles and headings or the italic of quotes.
- Ctrl+U didn't underline text while editing it.
- After turning a list off, the text no longer followed font changes to its box.
- Saving or closing right after typing in an inspector field (an equation, a size) left out what was just typed, and closing didn't ask about it.
- Importing Markdown into a one-slide presentation with an image, chart or other content replaced it without asking.
- On Linux, PDF export put each slide at the top of an A4 portrait page, black below. Pages now have the size of a slide.
- Magic Move did nothing unless the slide before it also had Magic Move.
- Downloads from some websites (images, Google Fonts) waited 15 seconds or more before starting.
- Photo credits from Wikimedia Commons ran the author's lines together.

## 0.3.0 — 2026-10-14

Videos now play in presentations (YouTube, videos from your computer and slide backgrounds), and the Media Library has free photos from Wikimedia Commons, Pexels and Pixabay.

### New

- Photos from Wikimedia Commons in the Media Library, with no key needed, and from Pexels and Pixabay with a free API key (Settings ▸ Integrations). Turn on "Add photo credit" to add the credit line each license asks for.

### Changes

- Unsplash is no longer in the Media Library: it now blocks downloads from apps. Photos you already inserted stay in your presentations.
- The Linux AppImage now includes GStreamer, so videos and audio play in it.

### Fixes

- YouTube videos showed "Error 153" instead of playing, during presentations and in exported presentations opened from disk.
- On Linux, videos from your computer didn't play during presentations, and the editor showed no preview frame for them.
- Slide background images and videos didn't appear during presentations.
- On Linux with NVIDIA graphics, Browse YouTube closed with "YouTube closed unexpectedly" before a video could be inserted.
- Many GIFs found through Openverse showed a broken thumbnail.
- The canvas flickered while dragging an element to the center of the slide.
- Updated two libraries (time and serde_with) to fix security advisories.

## 0.2.1 — 2026-10-14

Cadenza now has a teleprompter in the presenter display, and with one screen you can switch between the slides and the presenter display during a video call.

### New

- A teleprompter in the presenter display. It scrolls the current slide's speaker notes and moves on to the next slide's notes when you advance. Drag it anywhere, resize it, and set its speed, font, text size, line spacing, colors and transparency. It can also mirror the text for teleprompter glass and show a reading line. Turn it on in the Play menu or in Settings, or press T during the show. The audience window never shows it.
- With one screen, press X during the show to switch between the slides and the presenter display. In a video call, share only the presentation window: the audience sees the slides, and you read the presenter display and the teleprompter.

### Changes

- Changing the language or app theme in Settings updates every open window, not only the one where you changed it.

### Fixes

- In right-to-left languages, speaker notes written in a left-to-right language are shown in the right direction in the presenter display.

## 0.2.0 — 2026-10-13

Cadenza now runs on macOS, and the AI assistant has been removed. Presentations from 0.1.x open as before.

### New

- Cadenza for macOS 12 or newer, as one app for both Apple Silicon and Intel Macs. It has the usual menu bar, opens `.cadenza` files from Finder and the Dock, and keeps API keys in the macOS Keychain.
- On a Mac, quitting with ⌘Q asks about unsaved changes in each open presentation. Quitting from the Dock or by logging out keeps them for recovery at the next start.

### Changes

- Cadenza has its real icon on Linux and Windows, instead of a plain purple square.

### Fixes

- Options in segmented controls, such as Fast / Normal / Slow or the background types, now fit their labels instead of spilling past the highlight. When a translation is too long to fit, only the longest labels are shortened.
- With several presentations open, media picked on YouTube, Vimeo, GIPHY or Unsplash is inserted only into the presentation you picked it for, not into all of them.

### Removed

- The AI assistant is gone, along with its settings and the Create with AI button. Cadenza no longer connects to AI services.
- API keys saved for the assistant (Anthropic, OpenAI or another server) are removed from your system keychain and fallback file on startup. If cleanup fails, Cadenza retries on later launches.

## 0.1.1 — 2026-10-13

A maintenance release with security and reliability fixes. Presentations from 0.1.0 open as before.

### Security

- Opening a presentation from an untrusted source can no longer run scripts. Text, shapes and table cells are cleaned when a file is opened or recovered after a crash, and again whenever slides are drawn.
- A crafted theme can no longer inject scripts into exported HTML through its embedded fonts.

### Fixes

- Closing a presentation or its window no longer discards an unfinished edit in a table. When an edit can't be applied, Cadenza keeps it and tries again instead of discarding it.
- Copying slides or objects to another presentation now brings their images, videos, backgrounds and embedded fonts along, even after the original presentation is closed.
- Saving no longer drops missing media silently. If a presentation refers to media that is missing, saving stops and names the affected slides so you can replace or delete it.
- The AI assistant can no longer change a presentation other than the one you asked about: closing or replacing the presentation cancels the request.
- When the assistant rewrites a slide, links to that slide keep working and later steps of the same request still apply to it.
- If you press Stop after the assistant has already made its change, the change is now shown instead of hidden.
- Skipping the first slide of a vertical stack no longer merges its sub-slides into the previous stack.
- Responses that arrive out of order no longer show outdated slides.

### Changes

- European Portuguese is now listed as "Portuguese"; Brazilian Portuguese remains "Portuguese (Brazil)".

## 0.1.0 — 2026-10-13

First release.
