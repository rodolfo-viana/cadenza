// The master and the layouts of a presentation: layout mode, and the
// inspector sections that tie slides to their layouts.
//
// Rust keeps the layouts (deck.layouts) and what slides take from them (see
// masters.rs). In layout mode the navigator lists the layouts in place of
// the slides, and the canvas, the inspector and every element operation
// work on a layout exactly as they do on a slide.

import { html } from './lib.js';
import { Icon } from './icons.js';
import { state, apply, ask, flushEdits, updateSlides, updateElements, enterLayoutMode, exitLayoutMode, slideLayouts, layoutOf } from './store.js';
import { Section, Row, Hint, Select, Toggle, TextField } from './controls.js';
import { Button } from './ui.js';
import { dialog } from './api.js';
import { t, tn } from './i18n.js';

export const MASTER = 'master';

/** A layout's name: the built-in ones in the interface language, others as they were named. */
export const layoutName = (layout) => (layout ? t(layout.name) : '');

const usedBy = (id) => (state.doc?.deck.slides || []).filter((s) => s.layout === id).length;

/** How many slides show a layout or, for the master, any layout that shows it. */
export function slidesShowing(layout) {
  const d = state.doc?.deck;
  if (!d || !layout) return 0;
  if (layout.id !== MASTER) return usedBy(layout.id);
  const follow = new Set(d.layouts.filter((l) => l.layout === MASTER).map((l) => l.id));
  return d.slides.filter((s) => follow.has(s.layout)).length;
}

export async function newLayout(from = null) {
  const docId = state.doc?.docId;
  if (!docId || !(await flushEdits())) return;
  const source = from && state.doc.deck.layouts?.find((l) => l.id === from);
  const name = await ask('prompt', {
    title: source ? t('Duplicate Layout') : t('New Layout'),
    label: t('Layout name'),
    value: source ? t('{name} copy', { name: layoutName(source) }) : t('Custom Layout'),
    confirm: t('Create'),
  });
  if (!name || state.doc?.docId !== docId) return;
  await apply({ op: 'addLayout', from: source ? source.id : null, name });
}

export async function renameLayout(layout) {
  const docId = state.doc?.docId;
  const name = await ask('prompt', { title: t('Rename Layout'), label: t('Layout name'), value: layoutName(layout), confirm: t('Rename') });
  // The name as shown (a built-in one is shown translated) is no new name.
  if (name && name !== layout.name && name !== layoutName(layout) && state.doc?.docId === docId) updateSlides([layout.id], { name });
}

export async function deleteLayout(layout) {
  if (layout.id === MASTER) return;
  const n = usedBy(layout.id);
  if (n) {
    await dialog.message(tn('{n} slide uses this layout. Give it another layout first.', '{n} slides use this layout. Give them another layout first.', n), { title: t('Delete Layout'), kind: 'warning' });
    return;
  }
  // Comments on the layout go with it.
  const open = (layout.comments || []).filter((c) => !c.resolved).length;
  if (open && !(await dialog.ask(tn('{n} open comment will also be deleted.', '{n} open comments will also be deleted.', open), { title: t('Delete Layout'), kind: 'warning' }))) return;
  await apply({ op: 'deleteLayout', id: layout.id });
}

/** Context menu of a layout in the navigator. */
export function layoutMenu(layout) {
  const master = layout?.id === MASTER;
  return [
    { label: t('New Layout'), icon: 'plus', run: () => newLayout() },
    layout && !master && { label: t('Duplicate Layout'), icon: 'copy', run: () => newLayout(layout.id) },
    layout && { label: t('Rename…'), icon: 'pencil', run: () => renameLayout(layout) },
    layout && !master && '-',
    layout && !master && { label: t('Delete Layout'), icon: 'trash-2', danger: true, disabled: usedBy(layout.id) > 0, run: () => deleteLayout(layout) },
    '-',
    { label: t('Done Editing Layouts'), icon: 'check', run: exitLayoutMode },
  ].filter(Boolean);
}

/** Moves slides to another layout. Their content goes to its placeholders. */
export async function setSlideLayout(ids, layout) {
  if (!(await flushEdits())) return;
  await apply({ op: 'setSlideLayout', ids, layout }, { navigate: false });
}

export async function resetToLayout(slide, ids = []) {
  if (!(await flushEdits())) return;
  await apply({ op: 'resetToLayout', slide, ids }, { navigate: false, select: false });
}

/** The strip above the slide while layouts are edited. */
export function LayoutBanner({ layout }) {
  const n = slidesShowing(layout);
  return html`<div class="layout-banner" role="status">
    <${Icon} name="layout-template" size=${15} />
    <span class="lb-name">${layout.id === MASTER ? t('Master') : t('Layout: {name}', { name: layoutName(layout) })}</span>
    <span class="lb-note">${n ? tn('Changes here reach {n} slide', 'Changes here reach {n} slides', n) : t('No slide uses it yet')}</span>
    <${Button} size="sm" variant="primary" label=${t('Done')} onClick=${exitLayoutMode} />
  </div>`;
}

// ---------------------------------------------------------------------------
// Inspector
// ---------------------------------------------------------------------------

/** Slide format: which layout the slide follows. */
export function SlideLayoutSection({ slide, ids }) {
  const d = state.doc.deck;
  const layouts = slideLayouts();
  const own = !!d.layouts?.length;
  const current = own ? layoutOf(slide) : layouts.find((l) => l.id === slide.layout);
  const overridden = slide.elements.some((e) => e.inherit && (e.inherit.ownGeometry || e.inherit.ownStyle));
  const missing = own && current && current.elements.some((p) => p.placeholder && !slide.elements.some((e) => e.inherit?.from === p.id));
  return html`<${Section} title=${t('Layout')} id="slide-layout">
    <${Row} label=${t('Layout')}>
      <${Select}
        value=${current?.id || ''}
        options=${[...(current ? [] : [{ value: '', label: t('None') }]), ...layouts.map((l) => ({ value: l.id, label: layoutName(l) }))]}
        onChange=${(v) => v && setSlideLayout(ids, v)}
      />
    <//>
    <div class="row-inline">
      ${own && current && html`<${Button} size="sm" icon="rotate-ccw" label=${t('Reset to Layout')} disabled=${!overridden && !missing} title=${t('Puts every object back where and how the layout has it')} onClick=${() => resetToLayout(slide.id)} />`}
      <${Button} size="sm" icon="layout-template" label=${t('Edit Layouts…')} onClick=${enterLayoutMode} />
    </div>
    <${Hint}>${own
      ? t('The slide shows the objects and the background of its layout and of the master. What you move or restyle here stays as you set it.')
      : t('Editing layouts gives the presentation a master and layouts of its own: a logo or a title style set there reaches every slide.')}</${Hint}>
  <//>`;
}

/** Slide format in layout mode: the layout itself. */
export function LayoutPageSection({ layout }) {
  const master = layout.id === MASTER;
  const n = slidesShowing(layout);
  return html`<${Section} title=${master ? t('Master') : t('Layout')} id="layout-page">
    <${Row} label=${t('Name')} stack><${TextField} value=${layoutName(layout)} onChange=${(v) => v.trim() && updateSlides([layout.id], { name: v })} /><//>
    ${!master &&
    html`<${Row}>
      <${Toggle} value=${layout.layout === MASTER} label=${t('Show the master’s objects and background')} onChange=${(v) => updateSlides([layout.id], { layout: v ? MASTER : '' })} />
    <//>`}
    <${Hint}>${master
      ? t('What you put on the master shows on every slide whose layout follows it: a logo, a footer, a background.')
      : t('Placeholders are filled in on each slide. Other objects show on every slide of this layout as they are.')}
      ${' '}${n ? tn('{n} slide shows it.', '{n} slides show it.', n) : t('No slide uses it yet.')}</${Hint}>
    ${!master &&
    html`<div class="row-inline">
      <${Button} size="sm" icon="copy" label=${t('Duplicate')} onClick=${() => newLayout(layout.id)} />
      <${Button} size="sm" icon="trash-2" label=${t('Delete')} disabled=${usedBy(layout.id) > 0} onClick=${() => deleteLayout(layout)} />
    </div>`}
  <//>`;
}

/** Element format in layout mode: is the object a placeholder? */
export function PlaceholderSection({ els, layout }) {
  if (layout.id === MASTER) return html`<${Hint}>${t('Objects on the master show on every slide as they are.')}</${Hint}>`;
  const all = els.every((e) => e.placeholder);
  const text = els.length === 1 && (els[0].content.kind === 'text' || els[0].content.kind === 'shape') ? els[0] : null;
  const rich = text && (text.content.kind === 'shape' ? text.content.text : text.content);
  const ids = els.map((e) => e.id);
  const copies = (id) => state.doc.deck.slides.reduce((n, s) => n + s.elements.filter((e) => e.inherit?.from === id).length, 0);
  const toggle = async (v) => {
    const n = ids.reduce((sum, id) => sum + copies(id), 0);
    if (!v && n) {
      const ok = await dialog.ask(tn('{n} slide object was made from this placeholder. It stays on its slide, no longer tied to the layout; empty ones are removed.', '{n} slide objects were made from this placeholder. They stay on their slides, no longer tied to the layout; empty ones are removed.', n), { title: t('Placeholder'), kind: 'warning' });
      if (!ok) return;
    }
    updateElements(ids, { placeholder: v });
  };
  return html`<${Section} title=${t('Placeholder')} id="placeholder">
    <${Row}><${Toggle} value=${all} label=${t('Each slide fills in its own copy')} onChange=${toggle} /><//>
    ${all && rich && html`<${Row} label=${t('placeholder::Prompt')} stack>
      <${TextField} value=${t(rich.placeholder || '')} placeholder=${t('Click to add text')} onChange=${(v) => updateElements(ids, text.content.kind === 'shape' ? { content: { text: { placeholder: v } } } : { content: { placeholder: v } })} />
    <//>`}
    <${Hint}>${all
      ? t('Moving or restyling a placeholder moves and restyles its copies on every slide that has not changed them.')
      : t('Shown on every slide of this layout, as it is. Turn this on to make it a box each slide fills in.')}</${Hint}>
  <//>`;
}

/** Element format on a slide: what the object takes from its layout. */
export function InheritSection({ els, slide }) {
  const tied = els.filter((e) => e.inherit);
  if (!tied.length) return null;
  const layout = layoutOf(slide);
  const changed = tied.filter((e) => e.inherit.ownGeometry || e.inherit.ownStyle);
  return html`<div class="inherit-note">
    <${Icon} name="layout-template" size=${13} />
    <span>${changed.length ? t('Changed on this slide: it no longer follows the layout “{name}” for what you changed.', { name: layoutName(layout) }) : t('Follows the layout “{name}”.', { name: layoutName(layout) })}</span>
    ${changed.length > 0 && html`<${Button} size="sm" icon="rotate-ccw" label=${t('Reset')} title=${t('Reset to Layout')} onClick=${() => resetToLayout(slide.id, changed.map((e) => e.id))} />`}
  </div>`;
}
