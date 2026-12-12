// Behavioral tests for references and citations, layouts, review comments
// and version history in the interface.
// Uses real UI modules with DOM/Tauri boundaries stubbed; no npm dependencies.
// Run: node --experimental-vm-modules --test tools/test_authoring.cjs
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const test = require('node:test');

const root = path.join(__dirname, '..', 'ui', 'js');
const clone = (value) => JSON.parse(JSON.stringify(value));
const tick = () => new Promise((resolve) => setImmediate(resolve));
const until = async (ready) => {
  for (let i = 0; i < 50 && !ready(); i++) await tick();
  assert(ready(), 'the expected state was reached');
};
const fill = (s, vars = {}) => s.replace(/\{(\w+)\}/g, (_, key) => vars[key]);
const component = () => null;
const components = (...names) => Object.fromEntries(names.map((name) => [name, component]));

/**
 * Loads `entries` (real modules of ui/js) with the DOM and Tauri stubbed.
 * `stubs` replaces whole modules; every other module is the real one.
 */
async function load(entries, { invoke = async () => ({}), api = {}, stubs = {}, globals = {} } = {}) {
  const context = vm.createContext({
    console: { ...console, error() {} }, queueMicrotask, clearTimeout, URL, Intl,
    setTimeout: (fn, ms) => { const timer = setTimeout(fn, ms); if (ms >= 1000) timer.unref(); return timer; },
    navigator: { platform: 'Linux' },
    CustomEvent: class { constructor(type) { this.type = type; } },
    document: { title: 'Cadenza', getElementById: () => null, addEventListener() {}, removeEventListener() {}, createRange: () => ({ selectNodeContents() {}, collapse() {} }) },
    window: { getSelection: () => ({ rangeCount: 0, removeAllRanges() {}, addRange() {} }), dispatchEvent() {}, addEventListener() {}, removeEventListener() {} },
    ...globals,
  });
  const all = {
    'lib.js': { html: () => null, useEffect() {}, useLayoutEffect() {}, useReducer() {}, useRef: () => ({ current: null }), useState: (v) => [v, () => {}], useMemo: (fn) => fn() },
    'api.js': {
      invoke, importBytes: () => {}, clipboard: {}, dialog: {}, opener: {}, events: { listen() {}, emit() {} },
      FILE_FILTER: [], IMAGE_EXTS: [], VIDEO_EXTS: [], currentWindow: () => ({ setTitle: async () => {} }), getAllWindows: async () => [],
      ...api,
    },
    'i18n.js': {
      t: fill, tn: (one, other, n, vars = {}) => fill(n === 1 ? one : other, { n, ...vars }), N_: (s) => s,
      setLanguage: async () => {}, language: () => 'en', isRtl: () => false, formatNumber: (n) => String(n),
    },
    'controls.js': { parseColor: () => null, toCss: (v) => v, ...components('Section', 'Row', 'Hint', 'Select', 'Segmented', 'NumberField', 'Toggle', 'TextField') },
    'ui.js': components('Modal', 'Button', 'ToolButton'),
    'icons.js': { Icon: component },
    ...stubs,
  };
  const cache = new Map();
  function module(name) {
    if (cache.has(name)) return cache.get(name);
    const exports = all[name];
    const mod = exports
      ? new vm.SyntheticModule(Object.keys(exports), function () {
          for (const [key, value] of Object.entries(exports)) this.setExport(key, value);
        }, { context, identifier: name })
      : new vm.SourceTextModule(fs.readFileSync(path.join(root, name), 'utf8'), {
          context, identifier: name, importModuleDynamically: async (specifier) => {
            const loaded = module(path.basename(specifier));
            if (loaded.status === 'unlinked') await loaded.link((child) => module(path.basename(child)));
            if (loaded.status === 'linked') await loaded.evaluate();
            return loaded;
          },
        });
    cache.set(name, mod);
    return mod;
  }
  const out = {};
  for (const name of entries) {
    const mod = module(name);
    if (mod.status === 'unlinked') await mod.link((specifier) => module(path.basename(specifier)));
    if (mod.status === 'linked') await mod.evaluate();
    out[name.replace(/\.js$/, '')] = mod.namespace;
  }
  return out;
}

const text = (id, html = '') => ({ id, content: { kind: 'text', html, style: {} } });

function view(revision = 1, change = (deck) => deck) {
  const deck = {
    title: 'Talk', author: 'Ana Silva', width: 1280, height: 720, settings: {}, bibliography: { style: 'numeric', entries: [] },
    slides: [
      { id: 'slide-1', layout: 'title-content', elements: [text('title-1'), text('body-1')] },
      { id: 'slide-2', layout: 'section', elements: [] },
    ],
  };
  return { docId: 'doc-a', revision, path: '/talk.cadenza', fileName: 'Talk', dirty: false, full: true, themeHref: '', deckCss: '', slides: {}, outcome: {}, cites: { order: [], counts: {}, missing: [] }, versions: [], deck: change(deck) || deck };
}

const LAYOUTS = [
  { id: 'master', name: 'Master', layout: '', elements: [{ id: 'logo', content: { kind: 'image', src: 'logo.png' } }] },
  { id: 'title-content', name: 'Title & Content', layout: 'master', elements: [{ ...text('ph-title'), placeholder: true }] },
  { id: 'section', name: 'Section', layout: 'master', elements: [] },
];
const withLayouts = (deck) => { deck.layouts = clone(LAYOUTS); };

/** A backend that answers every operation with the next view of `deck`. */
function backend(first = view()) {
  const calls = [];
  let current = first;
  const invoke = async (name, args) => {
    calls.push({ name, args: clone(args ?? null) });
    if (name !== 'doc_apply') return {};
    const op = args.op;
    const next = clone(current);
    next.revision += 1;
    next.outcome = {};
    if (op.op === 'adoptLayouts') withLayouts(next.deck);
    if (op.op === 'addLayout') {
      next.deck.layouts.push({ id: 'l-new', name: op.name, layout: 'master', elements: [] });
      next.outcome = { slide: 'l-new', created: ['l-new'] };
    }
    current = next;
    return clone(next);
  };
  const ops = (kind) => calls.filter((c) => c.name === 'doc_apply' && c.args.op.op === kind).map((c) => c.args.op);
  return { invoke, calls, ops };
}

// ---------------------------------------------------------------------------
// References and citations
// ---------------------------------------------------------------------------

test('a citation is written in the syntax Rust reads', async () => {
  const { references: R } = await load(['references.js']);
  assert.equal(R.citationSource(['silva2024']), '[@silva2024]');
  assert.equal(R.citationSource(['a', 'b'], { locator: ' p. 3 ' }), '[@a; @b, p. 3]');
  assert.equal(R.citationSource(['a'], { narrative: true }), '@a', 'in running text the author is named');
  assert.equal(R.citationSource(['a', 'b'], { narrative: true }), '[@a; @b]', 'several works are cited in brackets');
  assert.equal(R.citationSource(['a'], { locator: 'see ]; [x' }), '[@a, see  x]', 'a note cannot close or split the citation');
  assert.equal(R.citationSource([]), '');
});

test('authors typed in the form are read family name first, given names first, and as organizations', async () => {
  const { references: R } = await load(['references.js']);
  assert.deepEqual(clone(R.parseAuthors('Silva, Ana Maria\n  Rui Costa \n\nUNESCO\n{World Health Organization}\net al.')), [
    { family: 'Silva', given: 'Ana Maria' },
    { family: 'Costa', given: 'Rui' },
    { family: 'UNESCO', given: '' },
    { family: 'World Health Organization', given: '' },
    { family: 'others', given: '' },
  ]);
  // Pasted on one line, between semicolons.
  assert.deepEqual(clone(R.parseAuthors('Silva, Ana; Rui Costa;; et al.')), [
    { family: 'Silva', given: 'Ana' },
    { family: 'Costa', given: 'Rui' },
    { family: 'others', given: '' },
  ]);
  const ref = (authors, title = 'Attention is all you need') => ({ key: 'k', title, authors });
  const person = (family) => ({ family, given: 'X' });
  assert.equal(R.authorLabel(ref([person('Silva')])), 'Silva');
  assert.equal(R.authorLabel(ref([person('Silva'), person('Costa')])), 'Silva & Costa');
  assert.equal(R.authorLabel(ref([person('Silva'), person('Costa'), person('Lima')])), 'Silva et al.');
  assert.equal(R.authorLabel(ref([person('Silva'), { family: 'others', given: '' }])), 'Silva et al.');
  assert.equal(R.authorLabel(ref([])), 'Attention is all you', 'a work without authors is named by its title');
});

test('the citation picker opens only where a citation can go, and after there are references', async () => {
  const editing = { text: false, table: false };
  const { store: S, references: R } = await load(['store.js', 'references.js'], {
    stubs: { 'textedit.js': { isEditing: () => editing.text, isEditingTable: () => editing.table, caretRange: () => null } },
  });
  const toasts = () => S.state.toasts.map((x) => x.message);
  S.openView(view());

  await R.insertCitation();
  assert.equal(S.state.modal, null);
  assert.equal(toasts().length, 1, 'with no text to put it in, it says where citations go');

  S.select(['body-1']);
  await R.insertCitation();
  assert.equal(S.state.modal.type, 'references', 'without references the manager opens first');
  S.closeModal();

  S.openView(view(1, (deck) => { deck.bibliography.entries = [{ key: 'silva2024', title: 'T', authors: [] }]; }));
  S.select(['body-1']);
  await R.insertCitation();
  assert.deepEqual(clone(S.state.modal), { type: 'cite', props: { target: 'body-1' } });
  S.closeModal();

  // A reference list is written by Cadenza: nothing is cited inside it.
  S.openView(view(1, (deck) => {
    deck.bibliography.entries = [{ key: 'silva2024', title: 'T', authors: [] }];
    deck.slides[0].elements[1].content.references = { scope: 'cited' };
  }));
  S.select(['body-1']);
  await R.insertCitation();
  assert.equal(S.state.modal, null);
  assert.equal(R.isReferenceList(S.currentSlide().elements[1]), true);
  assert.equal(R.isReferenceList(S.currentSlide().elements[0]), false);

  // In a table the citation is typed: the picker writes into text boxes.
  editing.table = true;
  await R.insertCitation();
  assert.equal(S.state.modal, null);
  assert.equal(toasts().at(-1), 'In a table, type the citation: [@key].');
});

// ---------------------------------------------------------------------------
// Layouts
// ---------------------------------------------------------------------------

test('editing layouts gives the presentation its own, lists them in place of the slides, and comes back', async () => {
  const b = backend();
  const { store: S } = await load(['store.js'], { invoke: b.invoke, stubs: { 'diagrams.js': { ensureDiagrams: async () => {} } } });
  S.openView(view());
  S.set({ info: { layouts: [{ id: 'blank', name: 'Blank' }] } });
  assert.deepEqual(clone(S.slideLayouts()), [{ id: 'blank', name: 'Blank' }], 'the built-in layouts until the presentation has its own');
  S.goToSlide('slide-2');
  S.select([]);

  await S.enterLayoutMode();
  assert.equal(b.ops('adoptLayouts').length, 1);
  assert.equal(S.state.layoutMode, true);
  assert.equal(S.state.slideId, 'section', 'it starts on the layout of the slide in view');
  assert.deepEqual(S.pages().map((p) => p.id), ['master', 'title-content', 'section']);
  assert.equal(S.currentSlide().name, 'Section');
  assert.equal(S.isLayout(), true);
  assert.deepEqual(S.slideLayouts().map((l) => l.id), ['title-content', 'section'], 'the master is no layout for a slide');
  assert.equal(S.pageById('slide-1').id, 'slide-1', 'slides are still found by id');
  assert.equal(S.layoutOf(S.pageById('slide-1')).id, 'title-content');

  S.stepSlide(-1);
  assert.equal(S.state.slideId, 'title-content', 'stepping moves among the layouts');

  await S.exitLayoutMode();
  assert.equal(S.state.layoutMode, false);
  assert.equal(S.state.slideId, 'slide-2', 'back on the slide it left');
  assert.deepEqual(S.pages().map((p) => p.id), ['slide-1', 'slide-2']);

  // A layout is only shown among the layouts, and a slide asked for there
  // (a search result, "Go to slide") leaves them.
  S.goToSlide('master');
  assert.equal(S.state.slideId, 'slide-2');
  await S.enterLayoutMode();
  await S.play(true);
  assert.deepEqual(b.calls.at(-1), { name: 'present_start', args: { fromSlide: 'slide-2', presenter: null, docId: 'doc-a' } }, 'playing from here starts on the slide the layouts were opened from');
  S.goToSlide('slide-1');
  assert.equal(S.state.layoutMode, false);
  assert.equal(S.currentSlide().id, 'slide-1');
  assert.deepEqual(clone(S.state.selectedSlides), ['slide-1']);

  await S.enterLayoutMode();
  assert.equal(b.ops('adoptLayouts').length, 1, 'layouts are adopted once');
});

test('an undo that takes the layouts away ends layout mode on the slide it came from', async () => {
  const b = backend();
  const { store: S } = await load(['store.js'], { invoke: b.invoke });
  S.openView(view());
  // Not the first slide: that one is also where a lost view falls back to.
  S.goToSlide('slide-2');
  await S.enterLayoutMode();
  assert.equal(S.state.layoutMode, true);
  S.ingestView({ ...view(5), full: true });
  assert.equal(S.state.layoutMode, false);
  assert.equal(S.state.slideId, 'slide-2');
  assert.equal(S.currentSlide().id, 'slide-2');
  assert.deepEqual(clone(S.state.selectedSlides), ['slide-2']);
});

test('opening a file whose history lost versions says so once', async () => {
  const b = backend();
  const { store: S } = await load(['store.js'], { invoke: b.invoke });
  S.openView({ ...view(), versionsLost: 2 });
  assert.deepEqual(clone(S.state.toasts.map((x) => [x.message, x.kind])), [['2 saved versions of this file could not be read and are no longer in its history.', 'error']]);
  // Later views of the same document repeat nothing.
  S.ingestView({ ...view(2), versionsLost: 2 });
  assert.equal(S.state.toasts.length, 1);
  S.openView(view());
  assert.equal(S.state.toasts.length, 1);
});

test('layout mode is entered once however many times it is asked for', async () => {
  for (const own of [false, true]) {
    const b = backend(own ? view(1, withLayouts) : view());
    const { store: S } = await load(['store.js'], { invoke: b.invoke, stubs: { 'diagrams.js': { ensureDiagrams: async () => {} } } });
    S.openView(own ? view(1, withLayouts) : view());
    S.goToSlide('slide-2');
    // A double click, or a menu and a button.
    await Promise.all([S.enterLayoutMode(), S.enterLayoutMode()]);
    assert.equal(b.ops('adoptLayouts').length, own ? 0 : 1);
    assert.equal(S.state.layoutMode, true);
    assert.equal(S.state.slideId, 'section', 'on the layout of the slide in view, not on the master');
    assert.equal(S.state.returnSlide, 'slide-2');
    await S.exitLayoutMode();
    assert.equal(S.state.slideId, 'slide-2');
    // And again later: the guard does not outlive the entry.
    await S.enterLayoutMode();
    assert.equal(S.state.layoutMode, true);
  }
});

test('among the layouts, New, Duplicate and Delete act on layouts and slides are neither copied nor pasted', async () => {
  const b = backend(view(1, withLayouts));
  const messages = [];
  const { store: S, actions: A } = await load(['store.js', 'actions.js'], {
    invoke: b.invoke, api: { dialog: { message: async (m) => messages.push(m), ask: async () => true } },
  });
  S.openView(view(1, withLayouts));
  await S.enterLayoutMode();
  assert.equal(b.ops('adoptLayouts').length, 0, 'a presentation with layouts keeps them');
  assert.equal(S.state.slideId, 'title-content');

  const adding = A.addSlide();
  await until(() => S.state.modal?.type === 'prompt');
  S.state.modal.props.resolve('Poster');
  await adding;
  await until(() => b.ops('addLayout').length === 1);
  assert.deepEqual(b.ops('addLayout')[0], { op: 'addLayout', from: null, name: 'Poster' });
  await until(() => S.state.slideId === 'l-new');
  assert.equal(b.ops('addSlide').length, 0);

  S.goToSlide('section');
  const copying = A.duplicateSlides();
  await until(() => S.state.modal?.type === 'prompt');
  assert.equal(S.state.modal.props.value, 'Section copy');
  S.state.modal.props.resolve('Section 2');
  await copying;
  await until(() => b.ops('addLayout').length === 2);
  assert.deepEqual(b.ops('addLayout')[1], { op: 'addLayout', from: 'section', name: 'Section 2' });
  assert.equal(b.ops('duplicateSlides').length, 0);

  // A layout in use is not deleted: it says how many slides use it.
  S.goToSlide('title-content');
  await A.deleteSlides();
  assert.equal(messages.length, 1);
  assert.equal(b.ops('deleteLayout').length, 0);
  S.goToSlide('l-new');
  await A.deleteSlides();
  await until(() => b.ops('deleteLayout').length === 1);
  assert.deepEqual(b.ops('deleteLayout')[0], { op: 'deleteLayout', id: 'l-new' });
  assert.equal(b.ops('deleteSlides').length, 0);

  S.set({ focus: 'slides' });
  assert.equal(A.copySelection(), undefined);
  A.toggleSkip(['slide-1']);
  A.setNested(true, ['slide-2']);
  await A.moveSlides(['slide-2'], 0);
  await tick();
  assert.equal(b.calls.some((c) => c.name === 'clipboard_copy'), false);
  assert.deepEqual(b.calls.filter((c) => c.name === 'doc_apply').map((c) => c.args.op.op), ['addLayout', 'addLayout', 'deleteLayout']);
});

test('the layout a slide follows and the slides a layout reaches are counted from the presentation', async () => {
  const { store: S, masters: M } = await load(['store.js', 'masters.js']);
  S.openView(view(1, (deck) => {
    withLayouts(deck);
    deck.layouts[2].layout = ''; // "Section" does not show the master
  }));
  const [master, titleContent, section] = S.state.doc.deck.layouts;
  assert.equal(M.slidesShowing(titleContent), 1);
  assert.equal(M.slidesShowing(section), 1);
  assert.equal(M.slidesShowing(master), 1, 'only slides whose layout follows the master show it');
  assert.equal(M.layoutName(titleContent), 'Title & Content');
  const labels = M.layoutMenu(master).filter((x) => x !== '-').map((x) => x.label);
  assert.deepEqual([...labels], ['New Layout', 'Rename…', 'Done Editing Layouts'], 'the master is neither duplicated nor deleted');
  const del = M.layoutMenu(titleContent).find((x) => x.label === 'Delete Layout');
  assert.equal(del.disabled, true, 'a layout in use cannot be deleted');
});

// ---------------------------------------------------------------------------
// Comments
// ---------------------------------------------------------------------------

const comment = (id, resolved = false, element = null) => ({ id, element, author: 'Rui', created: 1, text: 'Check this', resolved, replies: [] });

test('deleting slides with open comments asks first', async () => {
  const b = backend();
  const answers = [false, true];
  const asked = [];
  const { store: S, actions: A } = await load(['store.js', 'actions.js'], {
    invoke: b.invoke, api: { dialog: { ask: async (message) => { asked.push(message); return answers.shift(); } } },
  });
  const commented = () => view(1, (deck) => { deck.slides[0].comments = [comment('c1'), comment('c2', true), comment('c3')]; });
  S.openView(commented());
  await A.deleteSlides(['slide-1']);
  assert.equal(asked.length, 1);
  assert.equal(asked[0], '2 open comments will also be deleted.', 'resolved comments are not counted');
  assert.equal(b.ops('deleteSlides').length, 0, 'declined: nothing is deleted');
  await A.deleteSlides(['slide-1']);
  await until(() => b.ops('deleteSlides').length === 1);
  await A.deleteSlides(['slide-2']);
  await until(() => b.ops('deleteSlides').length === 2);
  assert.equal(asked.length, 2, 'a slide without open comments is deleted without asking');
});

test('cutting slides with open comments asks first, before anything reaches the clipboard', async () => {
  const b = backend();
  const answers = [false, true];
  const asked = [];
  const copied = [];
  const { store: S, actions: A } = await load(['store.js', 'actions.js'], {
    invoke: async (name, args) => {
      if (name === 'clipboard_copy') { copied.push(clone(args)); return { ...clone(args.selection), media: '0123456789abcdef0123456789abcdef' }; }
      return b.invoke(name, args);
    },
    api: { dialog: { ask: async (message) => { asked.push(message); return answers.shift(); } } },
  });
  S.openView(view(1, (deck) => { deck.slides[0].comments = [comment('c1')]; }));
  S.set({ focus: 'slides', selectedSlides: ['slide-1'] });
  await A.copySelection(true);
  assert.deepEqual(asked, ['1 open comment will also be deleted.']);
  assert.equal(copied.length, 0, 'declined: nothing is copied');
  assert.equal(b.ops('deleteSlides').length, 0);
  await A.copySelection(true);
  assert.equal(copied.length, 1);
  await until(() => b.ops('deleteSlides').length === 1);
  // Copying takes nothing away: no question.
  S.openView(view(1, (deck) => { deck.slides[0].comments = [comment('c1')]; }));
  S.set({ focus: 'slides', selectedSlides: ['slide-1'] });
  await A.copySelection(false);
  assert.equal(asked.length, 2);
  assert.equal(copied.length, 2);
});

test('comments are signed with the reviewer’s name, else the presentation’s author, and counted while open', async () => {
  const { store: S, comments: C } = await load(['store.js', 'comments.js'], {
    invoke: async (name, args) => (name === 'settings_update' ? { ...args.patch, language: 'en' } : {}),
    stubs: { 'panels.js': { slideTitle: (s) => s.id }, 'element-label.js': { elementName: (el) => el.id } },
    globals: { document: { title: '', getElementById: () => null, documentElement: { dataset: {}, setAttribute() {}, style: {} }, addEventListener() {}, removeEventListener() {} }, matchMedia: () => ({ matches: false }) },
  });
  S.set({ info: { settings: { language: 'en', showInspector: true } } });
  S.openView(view(1, (deck) => {
    deck.slides[0].comments = [comment('c1'), comment('c2', true)];
    deck.slides[1].comments = [comment('c3')];
  }));
  assert.equal(C.commentAuthor(), 'Ana Silva');
  S.set({ info: { settings: { language: 'en', showInspector: true, commentAuthor: ' Rui Costa ' } } });
  assert.equal(C.commentAuthor(), 'Rui Costa');
  assert.deepEqual(C.openComments().map((c) => c.id), ['c1']);
  assert.deepEqual(C.openComments(S.pageById('slide-2')).map((c) => c.id), ['c3']);

  C.showComment('c2');
  assert.equal(S.state.tab, 'comments');
  assert.deepEqual(clone(S.state.commentFocus), { id: 'c2' });
  C.startComment();
  assert.equal(typeof S.state.commentFocus.compose, 'number');
});

// ---------------------------------------------------------------------------
// Version history
// ---------------------------------------------------------------------------

test('saving a version names it, shows the new list, and a late answer never reaches another presentation', async () => {
  const calls = [];
  let answer = null;
  const { store: S, versions: V } = await load(['store.js', 'versions.js'], {
    invoke: async (name, args) => {
      calls.push({ name, args: clone(args) });
      if (name === 'version_save') return answer;
      return {};
    },
    stubs: { 'themebuilder.js': { previewDoc: () => '' } },
  });
  const kept = { id: 'v-1', name: 'Sent to reviewers', created: 5, auto: false, slides: 2, bytes: 900, assets: [] };
  S.openView(view());

  // Rust numbers every view it sends: this one follows the view on screen.
  answer = { ...view(2), versions: [kept], dirty: true };
  let saving = V.saveVersion();
  await until(() => S.state.modal?.type === 'prompt');
  assert.equal(S.state.modal.props.value, 'Version 1');
  S.state.modal.props.resolve('Sent to reviewers');
  await saving;
  assert.deepEqual(calls.at(-1), { name: 'version_save', args: { docId: 'doc-a', name: 'Sent to reviewers' } });
  assert.deepEqual(clone(S.state.doc.versions), [kept]);
  assert.equal(S.state.doc.dirty, true, 'a version waits for Save to be written to the file');

  // Cancelled: nothing is sent.
  saving = V.saveVersion();
  await until(() => S.state.modal?.type === 'prompt');
  S.state.modal.props.resolve(null);
  await saving;
  assert.equal(calls.filter((c) => c.name === 'version_save').length, 1);

  // Another presentation is opened while the version is being saved.
  let release;
  answer = new Promise((resolve) => { release = resolve; });
  saving = V.saveVersion();
  await until(() => S.state.modal?.type === 'prompt');
  S.state.modal.props.resolve('Late');
  await until(() => calls.filter((c) => c.name === 'version_save').length === 2);
  S.openView({ ...view(), docId: 'doc-b' });
  release({ ...view(9), versions: [kept, { ...kept, id: 'v-2' }] });
  await saving;
  assert.equal(S.state.doc.docId, 'doc-b');
  assert.deepEqual(clone(S.state.doc.versions), []);

  assert.equal(V.versionName(kept), 'Sent to reviewers');
  assert.equal(V.versionName({ ...kept, auto: true }), 'Before restoring “Sent to reviewers”');
  assert.equal(V.versionName({ ...kept, auto: true, name: '' }), 'Before a restore');
  assert.equal(V.versionName({ ...kept, name: '' }), 'Unnamed version');
});

// ---------------------------------------------------------------------------
// The slide view
// ---------------------------------------------------------------------------

test('objects a slide shows from its layout are drawn apart from its own, and are not found as its elements', async () => {
  const rootNode = {
    children: [],
    get firstChild() { return this.children[0] ?? null; },
    insertBefore(n, before) {
      const list = this.children.filter((x) => x !== n);
      list.splice(before ? list.indexOf(before) : list.length, 0, n);
      this.children = list;
    },
    querySelector(sel) { return this.children.find((n) => n.own && sel.includes(`"${n.own}"`)) ?? null; },
  };
  // What Rust renders: [attribute, id, body] per node.
  let rendered = [];
  const node = ([attr, id, body]) => {
    const n = {
      own: attr === 'data-cz-id' ? id : null, outerHTML: `<div ${attr}="${id}">${body}</div>`,
      getAttribute: (k) => (k === attr ? id : null), querySelectorAll: () => [], querySelector: () => null,
      remove() { rootNode.children = rootNode.children.filter((x) => x !== n); },
      get nextSibling() { return rootNode.children[rootNode.children.indexOf(n) + 1] ?? null; },
      replaceWith(other) { rootNode.children[rootNode.children.indexOf(n)] = other; },
    };
    return n;
  };
  const document = { createElement: () => ({ set innerHTML(_) {}, content: { get children() { return rendered.map(node); } } }) };
  const { slideview: SV } = await load(['slideview.js'], { globals: { window: {}, document, CSS: { escape: (s) => s } } });
  const slideView = new SV.SlideView(rootNode);

  // The slide's own "logo" and the master's "logo" share an id.
  rendered = [['data-cz-shared', 'logo', 'master'], ['data-cz-id', 'logo', 'own'], ['data-cz-id', 'title', 'Title']];
  slideView.update('1');
  const [shared, own, title] = rootNode.children;
  assert.equal(rootNode.children.length, 3, 'neither replaces the other');
  assert.equal(slideView.node('logo'), own, 'only the slide’s own object is an element of it');

  rendered = [['data-cz-shared', 'logo', 'master, restyled'], ['data-cz-id', 'logo', 'own'], ['data-cz-id', 'title', 'Title']];
  slideView.update('2');
  assert.notEqual(rootNode.children[0], shared, 'the shared object is drawn again');
  assert.equal(rootNode.children[1], own, 'the slide’s own objects keep their DOM');
  assert.equal(rootNode.children[2], title);

  rendered = [['data-cz-id', 'logo', 'own'], ['data-cz-id', 'title', 'Title']];
  slideView.update('3');
  assert.deepEqual(rootNode.children, [own, title], 'a layout that no longer shows the master drops its objects');
  assert(SV.PLACEHOLDERS.includes('The works you cite appear here'), 'the empty reference list’s prompt is translated');
});
