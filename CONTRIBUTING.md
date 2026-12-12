# Contributing to Cadenza

Thanks for helping! Bug reports, translations, documentation and code are all welcome.

## Ways to help

- **Report a bug.** Open an issue with what you did, what you expected and what happened, plus your
  operating system and Cadenza version (**Menu > About Cadenza**). A small `.cadenza` file that shows
  the problem helps a lot.
- **Suggest a feature.** Open an issue first for anything larger than a small fix, so we can agree on
  the approach before you spend time on it.
- **Improve a translation.** Interface texts live in [`ui/locales`](ui/locales); see
  [Interface text and translations](#interface-text-and-translations).
- **Send code.** Fork the repository, make your change on a branch and open a pull request.

## Getting started

Follow [Building from source](README.md#building-from-source) to install Rust and the system
libraries. Then, from `src-tauri/`:

```sh
cargo run          # run the app
cargo test --lib   # run the tests
```

The interface is embedded into the binary at compile time, so **rebuild after changing anything in
`ui/`** (`cargo run` does this for you).

Useful while developing:

- `CADENZA_DATA_DIR=/tmp/cadenza-dev cargo run` starts Cadenza with a separate profile: its own
  settings, recent files and recovery data, and API keys kept in a file in that folder instead of your
  system keychain. It also runs alongside your normal Cadenza instead of handing files over to it.
- Builds from source never update themselves: only copies installed from a release's packages do.
  To try an update, build two versions' packages with `--debug` and the release config (see
  [Releases](#releases)), serve the newer one with a `latest.json` like a release's, and start the
  older one with `CADENZA_UPDATE_URL=http://127.0.0.1:8000/latest.json` (debug builds only).

## How the project is organized

```
src-tauri/        Rust app (Tauri 2)
  src/model.rs      the document model (deck, slides, elements)
  src/ops.rs        every editing operation, validated and applied in Rust
  src/document.rs   an open document: undo history, assets, recovery, saving
  src/render.rs     slide HTML for the editor, the show and exports
  src/pptx_import/  bounded OOXML parsing and supported PowerPoint mappings
  src/pptx.rs       immutable PowerPoint export jobs and native saving
  src/capture.rs    platform webview capture for export images
  src/lib.rs        Tauri commands, windows, presenting
  src/…             charts, maps, shapes, themes, Markdown import, export, fonts,
                    media library, secrets, settings, updates
  maps/             map chart boundaries (built by tools/gen_maps.py)
  icons/icon2.png   original artwork for the app icons
ui/               the interface: HTML, CSS and JavaScript modules (no build step)
  js/               Preact + htm components, one module per area
  css/              app.css (interface), content.css (slide content)
  locales/          translation catalogs
  vendor/           pinned third-party libraries and licenses (reveal.js, KaTeX,
                    Mermaid, MathLive, PptxGenJS, …)
tools/            maintenance scripts (icons, themes, fonts, translations, checks)
```

A few principles keep Cadenza predictable. Please follow them:

1. **Rust owns the document.** The interface never edits the presentation directly; it sends an `Op`
   (see `ops.rs`) that Rust validates, applies and records for undo (consecutive edits of the same kind,
   such as typing, merge into one step).
   New editing features usually start with a new operation or a new field in `model.rs`.
2. **One renderer.** `render.rs` produces the slide HTML used by the editor canvas, the presentation
   windows and the exported web pages, so what you edit is what you present. Element styling belongs in
   `render.rs` and `ui/css/content.css`.
3. **No build step for the interface.** Modules are loaded as they are. Third-party code goes in
   `ui/vendor` together with its license.
4. **Private by default.** Features that use the network contact a service only when the person uses
   them. The only exception is the check for updates at startup, which reads the latest release's
   `latest.json` from GitHub and can be turned off. API keys go through `secrets.rs` and are never
   written into presentations.
5. **Slides don't depend on the interface language.** A presentation looks the same in every language,
   and the canvas stays left-to-right when the interface is right-to-left.

## Code style

**Rust**
- Format with `cargo fmt` (see `src-tauri/rustfmt.toml`).
- Keep `cargo clippy --all-targets` free of warnings.
- Add tests for new logic. Most modules have a `tests` section at the bottom; run them with
  `cargo test --lib`.

**JavaScript**
- 2-space indentation, single quotes, trailing commas, lines up to about 160 characters, matching the
  surrounding code.
- Run `node tools/check_js.cjs` to check every module's syntax and that each imported name is
  actually exported. A typo there would otherwise only show up as a blank window.
- Run `node --experimental-vm-modules tools/test_ui.cjs` for the document, editing and clipboard
  regression tests. They use the real UI modules with stubbed DOM and Tauri boundaries.
- Add feature tests beside it: data source parsing, diagram transactions, equation drafts and
  print preparation have their own `tools/test_*.cjs` suites. Keep asynchronous tests target-bound:
  exercise cancellation, a changed document, Undo/Redo and rejected writes, not only the happy path.
- Browser harnesses in `tools/test_*.html` exercise the bundled libraries, DOM and controls.
  Run them with `python3 tools/test_browser.py --page <filename>`; `--browser` selects a Chromium
  executable. Use synthetic fixtures and a fresh profile, never a personal browser session.

**CSS**
- Use the color tokens defined at the top of `app.css` so both light and dark modes work.
- Prefer logical properties (`margin-inline-start`, `inset-inline-end`, `text-align: start`) so the
  interface mirrors correctly in right-to-left languages.

## Interface text and translations

Every text a person can read goes through the translation functions in
[`ui/js/i18n.js`](ui/js/i18n.js). English text is the key:

```js
import { t, tn, N_ } from './i18n.js';

t('Save')                                  // a translated string
t('Exported {name}', { name: fileName })  // placeholders in braces
tn('{n} slide', '{n} slides', count)      // count-dependent text
const TABS = [{ label: N_('Photos') }];    // constants: mark with N_, translate with t() where shown
t('line height::Line')                     // "context::" separates identical English words
```

Keep whole sentences in one call; never build a sentence from translated pieces, because word order
differs between languages. Strings shown by Rust (errors, undo labels, layout and shape names) are
collected recursively from `src-tauri/src`; an undo label not written straight into `outcome("…")`
is marked with `n_("…")`.

After changing interface text, run from the repository root:

```sh
python3 tools/i18n.py extract   # updates ui/locales/_keys.json
python3 tools/i18n.py check     # lists missing or broken entries in each language
```

Missing translations fall back to English, so a pull request doesn't have to translate new strings
into every language, but please say so in the description. To add a language, add it to `LANGUAGES` in
`ui/js/i18n.js` and create `ui/locales/<code>.json`. Plural forms use the language's
[CLDR plural categories](https://cldr.unicode.org/index/cldr-spec/plural-rules) and must include
`other`.

## Other maintenance tasks

- **Icons** come from [Lucide](https://lucide.dev). Add the icon's name to `tools/icon-list.txt`,
  download the icons (`npm pack lucide-static`, then extract the archive) and run
  `python3 tools/gen_icons.py package/icons`.
- **App icons** use `src-tauri/icons/icon2.png` as their source. After replacing it, run
  `python3 tools/gen_app_icons.py` (requires Node.js) to refresh the Linux and Windows icons
  and the copy used by the interface.
- **Cadenza's built-in themes** are generated by `tools/gen_themes.py`. Keep its colors in sync with
  `src-tauri/src/themes.rs`.
- **The Google Fonts catalog** is refreshed with `python3 tools/update_google_fonts.py`.
- **Map data** (`src-tauri/maps`) is built from [Natural Earth](https://www.naturalearthdata.com)
  by `tools/gen_maps.py`; its header says which files to download. It needs Node.js (mapshaper).

## Pull requests

- Keep each pull request focused on one change, and explain what it changes and why.
- Include a screenshot or short recording for visible changes.
- Before opening it, check that these pass:

  ```sh
  cargo fmt --manifest-path src-tauri/Cargo.toml --check
  cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings
  cargo test --manifest-path src-tauri/Cargo.toml --lib --locked
  node tools/check_js.cjs
  node --experimental-vm-modules --test tools/test_ui.cjs tools/test_data_source.cjs \
    tools/test_diagram_visual.cjs tools/test_diagram_edits.cjs \
    tools/test_math_edits.cjs tools/test_print_media.cjs tools/test_pptx_actions.cjs \
    tools/test_authoring.cjs
  python3 tools/test_browser_runner.py
  python3 tools/test_ci_install_deps.py
  python3 tools/test_browser.py --page test_editing.html
  python3 tools/test_browser.py --page test_authoring.html
  python3 tools/test_browser.py --page test_diagrams.html
  python3 tools/test_browser.py --page test_math_editor.html
  python3 tools/test_browser.py --page test_transition_preview.html
  python3 tools/test_browser.py --page test_pptx_capture.html
  python3 tools/test_browser.py --page test_present.html
  python3 tools/test_i18n.py
  python3 tools/i18n.py check --allow-missing
  ```

  GitHub Actions runs these on every push to main and every pull request
  (`.github/workflows/checks.yml`), where any Clippy warning fails. A separate Windows job runs
  Clippy, Rust tests, UI module tests and browser supervisor fault-injection tests.
  Dedicated browser jobs run the six harnesses in Chrome on both Linux and Windows;
  they start independently of the Rust build. A Linux export job checks PDF rendering,
  PowerPoint export and WebKitGTK measurement using fixtures from the Rust build in
  the same workflow run.
  Browser failures retain the HTML result and phase diagnostics as CI artifacts.
  PDF and PowerPoint export drivers share the same bounded browser lifecycle and
  retain `browser.log` in their artifact directories, including startup failures.
  Locally, use `--output-dir /tmp/browser-results` to retain the same evidence.
  Edge is tested locally only: on Windows, pass
  `--browser "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"` to each
  browser harness command above. CI does not launch Edge.

  Linux dependency steps share `tools/ci_install_deps.py`. It uses Ubuntu's signed
  global archives over HTTPS, trying `archive.ubuntu.com` first and
  `security.ubuntu.com` as fallback, with 120 seconds per update/download attempt.
  All packages are downloaded before installation; configuration runs once with
  `--no-download`, a 120-second budget and a 360-second overall deadline (plus up
  to five seconds to stop workers). The workflow step has a seven-minute backstop.
  Failed downloads or installation fail the job. The installer supports the
  Ubuntu 24.04 check runners and Ubuntu 22.04 release runner, preserves recommended
  packages and signature checks, and uses a temporary Ubuntu-only source list.
  Its tests simulate errors and slow transfers without sudo or real package changes.

Changes to image/video rendering or export also need the real PDF regression. Install Chromium,
Node 22 or newer and Poppler (`poppler-utils` on Debian/Ubuntu), then run:

```sh
cargo run --manifest-path src-tauri/Cargo.toml --locked --example print_fixture > /tmp/print-data.json
node tools/test_print.cjs /tmp/print-data.json /tmp/cadenza-print-results
```

This checks decoded video, intermediate-page crops and the pixels of the resulting PDF. Its
artifacts are described in [the fixture guide](tools/fixtures/README.md). Headless Chromium tests
and Windows compilation do not substitute for running the app in WebKitGTK/WebView2: review
native exports, font loading, keyboard/clipboard behavior, DPI and cancellation on both platforms
when those paths change. PowerPoint conversion is expected to keep what both formats can represent
and to report everything else, as the [README](README.md#features) summarizes; no full round-trip
fidelity is claimed.

PowerPoint export has a separate browser/OOXML regression using the same prerequisites:

```sh
cargo run --manifest-path src-tauri/Cargo.toml --locked --example pptx_fixture > /tmp/pptx-snapshot.json
node tools/test_pptx_export.cjs /tmp/pptx-snapshot.json /tmp/cadenza-pptx-results
```

This checks the real mapper and generated package, using a contract fixture for capture. It
does not validate native screenshots. The output includes `export.pptx` and `results.json`;
open the presentation in PowerPoint or LibreOffice when changing a supported mapping. The
import corpus includes a file generated by LibreOffice, documented in
[the PowerPoint fixture guide](tools/fixtures/pptx/README.md).

On Linux, also exercise measurement in WebKitGTK's `tauri://` context. Install `python3-gi`,
`gir1.2-webkit2-4.1` and `xvfb`, then run:

```sh
/usr/bin/python3 tools/test_pptx_webkit.py /tmp/pptx-snapshot.json
```

The harness opens an ephemeral Xvfb display and checks real stylesheet measurement, cancellation,
missing stylesheets and cleanup. It does not use your desktop display or browser profile.

## Releases

Maintainers release a version by updating `version` in both `src-tauri/tauri.conf.json` and
`src-tauri/Cargo.toml`, committing, and pushing a matching tag (`git tag -a v0.2.0 -m "Cadenza 0.2.0"`
and `git push origin v0.2.0`). GitHub Actions then builds the Linux and Windows installers and
attaches them to a draft release to review and publish. Its notes are the version's section of
`CHANGELOG.md` (`## 0.2.0 — date`); the workflow stops before building if that section is missing or
the tag and the two versions differ.

Installed copies update themselves from the latest published release. The workflow builds with
`src-tauri/tauri.updater.conf.json`, which signs every installer and adds `latest.json` to the
release (the file installed copies read to find it). Signing needs two repository secrets,
`TAURI_SIGNING_PRIVATE_KEY` (the private key file's contents) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
The public key in `src-tauri/tauri.conf.json` must match it: installed copies only accept updates
signed with that key, so keep a backup of the private key and its password. Local builds don't
sign anything and need neither.

## License

By contributing, you agree that your contributions are released under the project's
[MIT License](LICENSE).
