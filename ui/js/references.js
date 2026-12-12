// References and citations: the reference manager, the citation picker and
// their sections in the inspector.
//
// Rust holds the references (deck.bibliography) and renders citations and
// reference lists; text keeps citations as plain source ("[@key]"). This
// file only edits the list and writes that source at the caret.

import { html, useEffect, useMemo, useRef, useState } from './lib.js';
import { Icon } from './icons.js';
import { state, apply, useStore, toast, openModal, closeModal, updateDeck, updateElements, flushEdits, selectedElements } from './store.js';
import { Modal, Button } from './ui.js';
import { Section, Row, Hint, Select, Segmented, NumberField, Toggle } from './controls.js';
import { invoke, dialog, opener } from './api.js';
import { t, tn, N_ } from './i18n.js';
import { cls } from './util.js';

export const isReferenceList = (el) => el?.content.kind === 'text' && !!el.content.references;

const STYLES = [
  { value: 'numeric', label: N_('Numbered [1]') },
  { value: 'author-year', label: N_('Author–year (Silva, 2024)') },
];

const KINDS = [
  { value: 'article', label: N_('Journal article') },
  { value: 'inproceedings', label: N_('Conference paper') },
  { value: 'book', label: N_('Book') },
  { value: 'incollection', label: N_('Book chapter') },
  { value: 'phdthesis', label: N_('Thesis') },
  { value: 'techreport', label: N_('Report') },
  { value: 'misc', label: N_('Other (web page, preprint…)') },
];

const isOthers = (p) => !p.given && p.family.toLowerCase() === 'others';

/** How a citation names a work's authors (the same rule as `citations::author_label`). */
export function authorLabel(r) {
  const named = r.authors.filter((p) => !isOthers(p));
  const more = r.authors.length > named.length;
  const name = (p) => p.family || p.given;
  if (!named.length) return r.title.split(/\s+/).slice(0, 4).join(' ') || r.key;
  if (named.length === 1 && !more) return name(named[0]);
  if (named.length === 2 && !more) return `${name(named[0])} & ${name(named[1])}`;
  return `${name(named[0])} et al.`;
}

/** Authors as the form shows them: one per line, "Family, Given". */
const authorsText = (authors) => authors.map((p) => (isOthers(p) ? 'et al.' : p.given ? `${p.family}, ${p.given}` : p.family)).join('\n');

/** The form's text back into authors, one per line (or between semicolons). "Given Family" is read too. */
export function parseAuthors(text) {
  return text
    .split(/[\n;]/)
    .map((line) => line.trim())
    .filter(Boolean)
    .map((line) => {
      if (/^(et al\.?|others)$/i.test(line)) return { family: 'others', given: '' };
      const comma = line.indexOf(',');
      if (comma >= 0) return { family: line.slice(0, comma).trim(), given: line.slice(comma + 1).trim() };
      const words = line.split(/\s+/);
      // One word, or a name in braces, is a family name or an organization.
      if (words.length === 1 || /^\{.*\}$/.test(line)) return { family: line.replace(/^\{|\}$/g, ''), given: '' };
      return { family: words.pop(), given: words.join(' ') };
    });
}

const emptyReference = () => ({ key: '', kind: 'article', authors: [], title: '', year: '', container: '', volume: '', number: '', pages: '', publisher: '', doi: '', url: '', extra: {} });

/** The source text of a citation of `keys`: "[@a; @b, p. 3]", or "@a" in running text. */
export function citationSource(keys, { locator = '', narrative = false } = {}) {
  if (!keys.length) return '';
  if (narrative && keys.length === 1) return `@${keys[0]}`;
  const suffix = locator.trim().replace(/[\][;]/g, '');
  return `[${keys.map((k) => `@${k}`).join('; ')}${suffix ? `, ${suffix}` : ''}]`;
}

export const openReferences = () => openModal('references');

// The caret of the text being edited when the picker opened.
let caret = null;

/** Opens the citation picker for the text being edited (or the selected text box). */
export async function insertCitation() {
  const { isEditing, isEditingTable } = await import('./textedit.js');
  const els = selectedElements();
  const one = els.length === 1 ? els[0] : null;
  const canHold = one && !isReferenceList(one) && (one.content.kind === 'text' || (one.content.kind === 'shape' && one.content.shape !== 'line'));
  if (!isEditing() && !isEditingTable() && !canHold) {
    toast(t('Click in a text first: the citation goes where the caret is.'));
    return;
  }
  if (isEditingTable()) {
    toast(t('In a table, type the citation: [@key].'));
    return;
  }
  if (!state.doc.deck.bibliography?.entries.length) {
    openReferences();
    toast(t('Add or import references first.'));
    return;
  }
  const { caretRange } = await import('./textedit.js');
  caret = caretRange();
  openModal('cite', { target: one?.id || null });
}

async function writeCitation(source, target) {
  const { isEditing, beginTextEdit, insertCitation: write } = await import('./textedit.js');
  if (!isEditing()) {
    const { canvasApi } = await import('./canvas.js');
    const el = selectedElements().find((e) => e.id === target);
    if (!el || !canvasApi.view) return;
    await beginTextEdit(canvasApi.view, el, null);
    caret = null;
  }
  write(source, caret);
  caret = null;
}

async function importFile() {
  const docId = state.doc?.docId;
  const path = await dialog.open({ title: t('Import References'), multiple: false, filters: [{ name: 'BibTeX', extensions: ['bib', 'bibtex', 'txt'] }] });
  if (!path || state.doc?.docId !== docId) return;
  try {
    const bibtex = await invoke('references_read', { path });
    // The file is for the presentation it was chosen in.
    if (state.doc?.docId === docId) await importText(bibtex);
  } catch (e) {
    toast(String(e), 'error');
  }
}

/**
 * Runs `send` unless an earlier call of the same guard is still on its way:
 * a double click or a held key sends once.
 */
function once(guard, send) {
  return async (...args) => {
    if (guard.current) return undefined;
    guard.current = true;
    try {
      return await send(...args);
    } finally {
      guard.current = false;
    }
  };
}

async function importText(bibtex) {
  const out = await apply({ op: 'importReferences', bibtex }, { navigate: false });
  if (out) toast(tn('{n} reference imported', '{n} references imported', out.created.length));
  return !!out;
}

async function exportFile() {
  const docId = state.doc?.docId;
  if (!docId || !(await flushEdits())) return;
  const path = await dialog.save({ title: t('Export References'), defaultPath: 'references.bib', filters: [{ name: 'BibTeX', extensions: ['bib'] }] });
  if (!path || state.doc?.docId !== docId) return;
  try {
    const out = await invoke('references_export', { docId, path, keys: null });
    toast(t('Exported the references'), 'success', { action: { label: t('Show in Folder'), run: () => opener.revealItemInDir(out) }, duration: 7000 });
  } catch (e) {
    toast(String(e), 'error');
  }
}

/** Adds a text box that lists the works cited, on the slide in view. */
async function insertList() {
  const { insert } = await import('./actions.js');
  closeModal();
  await insert('references');
}

function matches(r, q) {
  if (!q) return true;
  const text = `${r.key} ${r.title} ${r.year} ${r.container} ${r.authors.map((p) => `${p.given} ${p.family}`).join(' ')}`.toLowerCase();
  return q
    .toLowerCase()
    .split(/\s+/)
    .every((word) => text.includes(word));
}

// ---------------------------------------------------------------------------
// The reference manager
// ---------------------------------------------------------------------------

export function ReferencesModal() {
  const st = useStore();
  const bib = st.doc.deck.bibliography || { style: 'numeric', entries: [] };
  const cites = st.doc.cites || { order: [], counts: {}, missing: [] };
  const [q, setQ] = useState('');
  // null: the list; { key, entry }: the form; 'paste': BibTeX to paste.
  const [view, setView] = useState(null);
  const shown = useMemo(() => bib.entries.filter((r) => matches(r, q)), [bib.entries, q]);
  const number = (key) => cites.order.indexOf(key) + 1;

  if (view === 'paste') return html`<${PasteBibtex} onDone=${() => setView(null)} />`;
  if (view) return html`<${ReferenceForm} original=${view.key} entry=${view.entry} onDone=${() => setView(null)} />`;

  const remove = async (r) => {
    const used = cites.counts[r.key] || 0;
    if (used) {
      const ok = await dialog.ask(tn('This reference is cited {n} time. Its citations will show “{key}?” until they are removed.', 'This reference is cited {n} times. Its citations will show “{key}?” until they are removed.', used, { key: r.key }), {
        title: t('Delete Reference'),
        kind: 'warning',
      });
      if (!ok) return;
    }
    apply({ op: 'deleteReferences', keys: [r.key] }, { navigate: false });
  };

  return html`<${Modal}
    title=${t('References')}
    width=${820}
    class="refs-modal"
    onClose=${closeModal}
    footer=${html`
      <${Button} icon="list" label=${t('Insert Reference List')} title=${t('Adds a text box that lists the works cited, on this slide')} disabled=${!bib.entries.length} onClick=${insertList} />
      <span class="spacer" />
      <${Button} label=${t('Done')} variant="primary" onClick=${closeModal} />
    `}
  >
    <div class="refs-bar">
      <div class="refs-search">
        <${Icon} name="search" size=${15} />
        <input class="textfield" placeholder=${t('Search author, title, year…')} value=${q} onInput=${(e) => setQ(e.target.value)} />
      </div>
      <${Button} size="sm" icon="plus" label=${t('Add…')} onClick=${() => setView({ key: null, entry: emptyReference() })} />
      <${Button} size="sm" icon="file-down" label=${t('Import BibTeX…')} onClick=${importFile} />
      <${Button} size="sm" icon="clipboard-paste" label=${t('Paste BibTeX…')} onClick=${() => setView('paste')} />
      <${Button} size="sm" icon="upload" label=${t('Export…')} disabled=${!bib.entries.length} onClick=${exportFile} />
    </div>
    <div class="refs-style">
      <span class="muted">${t('Citation style')}</span>
      <${Segmented} value=${bib.style} options=${STYLES.map((s) => ({ ...s, label: t(s.label) }))} onChange=${(v) => updateDeck({ bibliography: { style: v } })} />
    </div>
    ${cites.missing.length > 0 &&
    html`<p class="refs-missing" role="alert">
      <${Icon} name="circle-alert" size=${14} />
      ${tn('Cited in the slides without a reference:', 'Cited in the slides without a reference:', cites.missing.length)} ${cites.missing.map((k) => html`<code>${k}</code> `)}
    </p>`}
    ${bib.entries.length
      ? html`<div class="refs-list" role="list">
          ${shown.map(
            (r) => html`<div class="ref-row" role="listitem" key=${r.key}>
              <span class=${cls('ref-used', number(r.key) && 'cited')} title=${number(r.key) ? tn('Cited {n} time', 'Cited {n} times', cites.counts[r.key] || 0) : t('Not cited yet')}>
                ${number(r.key) ? (bib.style === 'numeric' ? `[${number(r.key)}]` : '✓') : '—'}
              </span>
              <div class="ref-main">
                <div class="ref-title">${r.title || t('(no title)')}</div>
                <div class="ref-meta">${[authorLabel(r), r.year, r.container].filter(Boolean).join(' · ')}</div>
              </div>
              <code class="ref-key" title=${t('Type [@{key}] in a text to cite it', { key: r.key })}>@${r.key}</code>
              <${Button} size="sm" variant="ghost" icon="pencil" title=${t('Edit')} onClick=${() => setView({ key: r.key, entry: r })} />
              <${Button} size="sm" variant="ghost" icon="trash-2" title=${t('Delete')} onClick=${() => remove(r)} />
            </div>`,
          )}
          ${!shown.length && html`<p class="muted refs-empty">${t('No matches')}</p>`}
        </div>`
      : html`<div class="refs-empty">
          <p>${t('This presentation has no references yet.')}</p>
          <p class="muted">${t('Import a BibTeX file (.bib) from your reference manager, or add works by hand. Then cite them in any text.')}</p>
        </div>`}
    <${Hint}>${t('To cite, type the key in a text:')} <code>[@key]</code> · <code>[@a; @b]</code> · <code>[@key, p. 12]</code></${Hint}>
    <${Hint}>${t('To name the author in the sentence, type:')} <code>@key</code></${Hint}>
    <${Hint}>${t('Numbers follow the order of first citation.')}</${Hint}>
  <//>`;
}

function PasteBibtex({ onDone }) {
  const [text, setText] = useState('');
  const ref = useRef();
  const sending = useRef(false);
  useEffect(() => ref.current?.focus(), []);
  const send = once(sending, async () => (await importText(text)) && onDone());
  return html`<${Modal}
    title=${t('Paste BibTeX')}
    width=${640}
    onClose=${onDone}
    footer=${html`<span class="spacer" /><${Button} label=${t('Cancel')} onClick=${onDone} />
      <${Button} label=${t('Import')} variant="primary" disabled=${!text.trim()} onClick=${send} />`}
  >
    <textarea ref=${ref} class="textfield mono" rows="14" spellcheck=${false} placeholder=${'@article{silva2024,\n  author = {Silva, Ana and Costa, Rui},\n  title = {…},\n  journal = {…},\n  year = {2024}\n}'} value=${text} onInput=${(e) => setText(e.target.value)}></textarea>
    <${Hint}>${t('An entry whose key the presentation already has replaces that reference.')}</${Hint}>
  <//>`;
}

function ReferenceForm({ original, entry, onDone }) {
  const [r, setR] = useState(() => ({ ...emptyReference(), ...entry }));
  const [authors, setAuthors] = useState(() => authorsText(entry.authors || []));
  // From the latest state: fields filled in the same instant (autofill, a
  // paste into several) do not undo each other.
  const set = (name, value) => setR((now) => ({ ...now, [name]: value }));
  const field = (name, label, props = {}) => html`<label class="ref-field ${props.wide ? 'wide' : ''}">
    <span>${label}</span>
    <input class="textfield" value=${r[name]} placeholder=${props.placeholder} onInput=${(e) => set(name, e.target.value)} />
  </label>`;
  const sending = useRef(false);
  const save = once(sending, async () => {
    // A new key is written into every citation by Rust: a text being edited
    // would write the old one back. End the edit first.
    const { endAllEditing } = await import('./textedit.js');
    if (original && !(await endAllEditing())) return;
    const out = await apply({ op: 'saveReference', key: original, entry: { ...r, authors: parseAuthors(authors) } }, { navigate: false });
    if (out) onDone();
  });
  const valid = (r.title.trim() || authors.trim()) && true;
  return html`<${Modal}
    title=${original ? t('Edit Reference') : t('Add Reference')}
    width=${640}
    onClose=${onDone}
    footer=${html`<span class="spacer" /><${Button} label=${t('Cancel')} onClick=${onDone} /><${Button} label=${t('Save')} variant="primary" disabled=${!valid} onClick=${save} />`}
  >
    <div class="ref-form">
      <label class="ref-field">
        <span>${t('Type')}</span>
        <${Select} value=${KINDS.some((k) => k.value === r.kind) ? r.kind : 'misc'} options=${KINDS.map((k) => ({ ...k, label: t(k.label) }))} onChange=${(v) => set('kind', v)} />
      </label>
      ${field('key', t('Citation key'), { placeholder: t('Made from author and year if left empty') })}
      <label class="ref-field wide">
        <span>${t('Authors (one per line: Family name, Given names)')}</span>
        <textarea class="textfield" rows="3" spellcheck=${false} placeholder=${'Silva, Ana\nCosta, Rui'} value=${authors} onInput=${(e) => setAuthors(e.target.value)}></textarea>
      </label>
      ${field('title', t('Title'), { wide: true })}
      ${field('container', t('Journal, proceedings or book'), { wide: true })}
      ${field('year', t('Year'))} ${field('volume', t('Volume'))} ${field('number', t('reference::Issue'))} ${field('pages', t('Pages'))}
      ${field('publisher', t('Publisher'), { wide: true })} ${field('doi', 'DOI', { placeholder: '10.1000/xyz123' })} ${field('url', t('Web address'))}
    </div>
    ${original && original !== r.key.trim() && r.key.trim() && html`<${Hint}>${t('Changing the key also changes it in every citation.')}</${Hint}>`}
  <//>`;
}

// ---------------------------------------------------------------------------
// The citation picker
// ---------------------------------------------------------------------------

export function CitationPicker({ target }) {
  const st = useStore();
  const entries = st.doc.deck.bibliography?.entries || [];
  const [q, setQ] = useState('');
  const [picked, setPicked] = useState([]);
  const [locator, setLocator] = useState('');
  const [narrative, setNarrative] = useState(false);
  const [active, setActive] = useState(0);
  const input = useRef();
  useEffect(() => input.current?.focus(), []);
  const shown = useMemo(() => entries.filter((r) => matches(r, q)), [entries, q]);
  useEffect(() => setActive(0), [q]);
  const toggle = (key) => setPicked(picked.includes(key) ? picked.filter((k) => k !== key) : [...picked, key]);
  const keys = picked.length ? picked : shown[active] ? [shown[active].key] : [];
  const source = citationSource(keys, { locator, narrative });
  const done = () => {
    if (!source) return;
    closeModal();
    // After the dialog has given the focus back.
    setTimeout(() => writeCitation(source, target), 0);
  };
  return html`<${Modal}
    title=${t('Insert Citation')}
    width=${620}
    class="cite-modal"
    onClose=${closeModal}
    footer=${html`
      <${Button} variant="ghost" label=${t('References…')} onClick=${openReferences} />
      <span class="spacer" />
      <code class="cite-source">${source}</code>
      <${Button} label=${t('Cancel')} onClick=${closeModal} />
      <${Button} label=${t('Insert')} variant="primary" disabled=${!source} onClick=${done} />
    `}
  >
    <div class="refs-search">
      <${Icon} name="search" size=${15} />
      <input
        ref=${input}
        class="textfield"
        placeholder=${t('Search author, title, year…')}
        value=${q}
        onInput=${(e) => setQ(e.target.value)}
        onKeyDown=${(e) => {
          if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
            e.preventDefault();
            setActive(Math.max(0, Math.min(shown.length - 1, active + (e.key === 'ArrowDown' ? 1 : -1))));
          } else if (e.key === 'Enter' && !e.isComposing) {
            e.preventDefault();
            done();
          } else if (e.key === ' ' && e.ctrlKey && shown[active]) {
            e.preventDefault();
            toggle(shown[active].key);
          }
        }}
      />
    </div>
    <div class="refs-list cite-list" role="listbox" aria-multiselectable="true">
      ${shown.map(
        (r, i) => html`<label class=${cls('ref-row', i === active && !picked.length && 'active', picked.includes(r.key) && 'picked')} key=${r.key} onMouseEnter=${() => setActive(i)} onDblClick=${() => { if (!picked.length) done(); }}>
          <input type="checkbox" checked=${picked.includes(r.key)} onChange=${() => toggle(r.key)} />
          <div class="ref-main">
            <div class="ref-title">${r.title || t('(no title)')}</div>
            <div class="ref-meta">${[authorLabel(r), r.year, r.container].filter(Boolean).join(' · ')}</div>
          </div>
          <code class="ref-key">@${r.key}</code>
        </label>`,
      )}
      ${!shown.length && html`<p class="muted refs-empty">${t('No matches')}</p>`}
    </div>
    <div class="cite-options">
      <label class="ref-field">
        <span>${t('Page or note')}</span>
        <input class="textfield" placeholder=${t('p. 12')} value=${locator} disabled=${narrative && keys.length === 1} onInput=${(e) => setLocator(e.target.value)} />
      </label>
      <${Toggle} value=${narrative && keys.length === 1} label=${t('In running text: Author [1]')} onChange=${(v) => setNarrative(v)} />
    </div>
    <${Hint}>${t('Tick several works to cite them together. Enter inserts the highlighted one.')}</${Hint}>
  <//>`;
}

// ---------------------------------------------------------------------------
// Inspector
// ---------------------------------------------------------------------------

/** Document tab: how many references, the style, and the way to the manager. */
export function ReferencesSection() {
  const st = useStore();
  const bib = st.doc.deck.bibliography || { style: 'numeric', entries: [] };
  const cites = st.doc.cites || { order: [], missing: [] };
  return html`<${Section} title=${t('References')} id="doc-refs">
    <div class="row-inline">
      <${Button} size="sm" icon="library" label=${t('Manage References…')} onClick=${openReferences} />
      <span class="muted small">${bib.entries.length ? `${tn('{n} reference', '{n} references', bib.entries.length)} · ${tn('{n} cited', '{n} cited', cites.order.length)}` : t('None yet')}</span>
    </div>
    ${bib.entries.length > 0 &&
    html`<${Row} label=${t('Citations')}>
      <${Select} value=${bib.style} options=${STYLES.map((s) => ({ ...s, label: t(s.label) }))} onChange=${(v) => updateDeck({ bibliography: { style: v } })} />
    <//>`}
    ${cites.missing.length > 0 &&
    html`<p class="refs-missing" role="alert"><${Icon} name="circle-alert" size=${14} /> ${t('Cited without a reference:')} ${cites.missing.map((k) => html`<code>${k}</code> `)}</p>`}
  <//>`;
}

/** Format tab, for a text box that lists references. */
export function ReferenceListPanel({ els }) {
  const list = els[0].content.references;
  const ids = els.map((e) => e.id);
  const set_ = (patch) => updateElements(ids, { content: { references: patch } });
  const used = state.doc.cites?.order.length || 0;
  return html`<${Section} title=${t('Reference List')} id="reflist">
    <${Row} label=${t('Show')}>
      <${Segmented}
        value=${list.scope === 'all' ? 'all' : 'cited'}
        options=${[
          { value: 'cited', label: t('Works cited') },
          { value: 'all', label: t('All references') },
        ]}
        onChange=${(v) => set_({ scope: v })}
      />
    <//>
    <${Row} label=${t('Start at')} hint=${t('A long list goes on in another box: start that one where this one ends.')}>
      <${NumberField} value=${list.first || 1} min=${1} max=${5000} onChange=${(v) => set_({ first: v })} />
    <//>
    <${Row} label=${t('How many')}>
      <${NumberField} value=${list.count || 0} min=${0} max=${5000} title=${t('0 = all the rest')} onChange=${(v) => set_({ count: v })} />
    <//>
    <div class="row-inline"><${Button} size="sm" icon="library" label=${t('Manage References…')} onClick=${openReferences} /></div>
    <${Hint}>${used ? t('The list is written by Cadenza from the references: it follows the citations as you add or move them.') : t('Nothing is cited yet. Cite a work in any text with [@key].')}</${Hint}>
  <//>`;
}
