// Version history: named checkpoints of the presentation, kept in its file.
//
// Rust keeps the versions (see versions.rs) and sends their list with every
// view (doc.versions). Restoring is one undo step, and what it replaces is
// kept as a version of its own first.

import { html, useEffect, useMemo, useState } from './lib.js';
import { Icon } from './icons.js';
import { state, useStore, ask, toast, closeModal, openModal, flushEdits, ingestView } from './store.js';
import { Modal, Button } from './ui.js';
import { Hint } from './controls.js';
import { previewDoc } from './themebuilder.js';
import { invoke, dialog } from './api.js';
import { t, tn, language, formatNumber } from './i18n.js';
import { cls, timeAgo } from './util.js';

export const openVersions = (picked = null) => openModal('versions', picked ? { picked } : {});

// A long presentation is previewed by its first slides.
const PREVIEW_SLIDES = 40;

const when = (ms) => {
  try {
    return new Date(ms).toLocaleString(language(), { dateStyle: 'medium', timeStyle: 'short' });
  } catch {
    return new Date(ms).toLocaleString();
  }
};

const size = (bytes) => (bytes < 1024 * 1024 ? `${formatNumber(Math.max(1, Math.round(bytes / 1024)))} kB` : `${formatNumber(Math.round(bytes / 104857.6) / 10)} MB`);

/** A version's name as shown: automatic ones say what they preceded. */
export const versionName = (v) =>
  v.auto ? (v.name ? t('Before restoring “{name}”', { name: v.name }) : t('Before a restore')) : v.name || t('Unnamed version');

async function command(name, args) {
  const docId = state.doc?.docId;
  if (!docId) return false;
  try {
    const view = await invoke(name, { docId, ...args });
    if (state.doc?.docId !== docId) return false;
    ingestView(view, { navigate: false });
    return true;
  } catch (e) {
    toast(String(e), 'error');
    return false;
  }
}

/** Keeps the presentation as it is now as a named version. */
export async function saveVersion() {
  const docId = state.doc?.docId;
  if (!docId || !(await flushEdits())) return;
  const name = await ask('prompt', {
    title: t('Save Version'),
    label: t('Name this version (for example “Sent to reviewers”)'),
    value: t('Version {n}', { n: (state.doc.versions || []).filter((v) => !v.auto).length + 1 }),
    confirm: t('Save Version'),
  });
  if (!name || state.doc?.docId !== docId) return;
  if (await command('version_save', { name })) toast(state.doc.path ? t('Version kept. Save the presentation to write it to the file.') : t('Version kept. It is written to the file when you save the presentation.'));
}

function Preview({ id }) {
  const [p, setP] = useState(null);
  const [error, setError] = useState('');
  useEffect(() => {
    let current = true;
    setP(null);
    setError('');
    invoke('version_preview', { docId: state.doc.docId, id }).then(
      (preview) => current && setP(preview),
      (e) => current && setError(String(e)),
    );
    return () => {
      current = false;
    };
  }, [id]);
  const width = 300;
  const shown = useMemo(() => (p ? { ...p, slides: p.slides.slice(0, PREVIEW_SLIDES) } : null), [p]);
  const doc = useMemo(() => (shown ? previewDoc(shown, width) : ''), [shown]);
  if (error) return html`<p role="alert" class="tb-error">${t(error)}</p>`;
  if (!p) return html`<p class="muted">${t('Loading…')}</p>`;
  const n = shown.slides.length;
  const height = Math.ceil((p.height * width) / p.width) * n + 14 * (n - 1) + 8;
  // Styles only: the frame runs no script and reaches nothing of the app.
  return html`<iframe class="tb-preview version-preview" sandbox="allow-same-origin" title=${t('Slides of this version')} srcdoc=${doc} style=${{ width: width + 6 + 'px', height: height + 'px' }} />
    ${p.slides.length > n && html`<p class="muted small">${tn('and {n} more slide', 'and {n} more slides', p.slides.length - n)}</p>`}`;
}

export function VersionsModal({ picked: initial = null }) {
  const st = useStore();
  const versions = st.doc.versions || [];
  const [picked, setPicked] = useState(initial || versions[0]?.id || null);
  const current = versions.find((v) => v.id === picked) || versions[0] || null;

  const restore = async () => {
    // Restoring replaces every text: one being edited would write what it
    // shows over the restored one at the next key.
    const { endAllEditing } = await import('./textedit.js');
    if (!current || !(await endAllEditing()) || !(await flushEdits())) return;
    const ok = await dialog.ask(t('The presentation goes back to “{name}”. What you have now is kept as a version of its own, and Undo brings it back.', { name: versionName(current) }), {
      title: t('Restore Version'),
      okLabel: t('Restore'),
    });
    if (!ok) return;
    if (await command('version_restore', { id: current.id })) {
      closeModal();
      toast(t('Restored “{name}”', { name: versionName(current) }));
    }
  };
  const rename = async () => {
    const id = current.id;
    const name = await reopen(() => ask('prompt', { title: t('Rename Version'), label: t('Version name'), value: current.auto ? versionName(current) : current.name, confirm: t('Rename') }), id);
    if (name) await command('version_rename', { id, name });
  };
  const remove = async (all = false) => {
    const ok = await dialog.ask(all ? t('Delete the whole version history? The presentation itself stays as it is.') : t('Delete the version “{name}”?', { name: versionName(current) }), {
      title: all ? t('Delete History') : t('Delete Version'),
      kind: 'warning',
    });
    if (ok) await command('version_delete', { ids: all ? [] : [current.id], all });
  };
  const save = () => reopen(saveVersion);

  return html`<${Modal}
    title=${t('Version History')}
    width=${860}
    class="versions-modal"
    onClose=${closeModal}
    footer=${html`
      <${Button} icon="save" label=${t('Save Version…')} onClick=${save} />
      ${versions.length > 0 && html`<${Button} variant="ghost" label=${t('Delete History…')} onClick=${() => remove(true)} />`}
      <span class="spacer" />
      <${Button} label=${t('Close')} onClick=${closeModal} />
      <${Button} icon="rotate-ccw" label=${t('Restore This Version')} variant="primary" disabled=${!current} onClick=${restore} />
    `}
  >
    ${versions.length
      ? html`<div class="versions">
          <div class="versions-list" role="listbox">
            ${versions.map(
              (v) => html`<button type="button" role="option" aria-selected=${v.id === current?.id} key=${v.id} class=${cls('version', v.id === current?.id && 'active', v.auto && 'auto')} onClick=${() => setPicked(v.id)}>
                <span class="version-name"><${Icon} name=${v.auto ? 'history' : 'star'} size=${13} /><span class="clip">${versionName(v)}</span></span>
                <span class="version-meta" title=${when(v.created)}>${when(v.created)} · ${timeAgo(v.created)}</span>
                <span class="version-meta">${tn('{n} slide', '{n} slides', v.slides)} · ${size(v.bytes)}</span>
              </button>`,
            )}
          </div>
          <div class="versions-preview">
            ${current &&
            html`<div class="row-inline">
                <b class="version-title">${versionName(current)}</b>
                <span class="spacer" />
                <${Button} size="sm" variant="ghost" icon="pencil" title=${t('Rename')} onClick=${rename} />
                <${Button} size="sm" variant="ghost" icon="trash-2" title=${t('Delete')} onClick=${() => remove(false)} />
              </div>
              <${Preview} id=${current.id} />`}
          </div>
        </div>`
      : html`<div class="refs-empty">
          <p>${t('No versions yet.')}</p>
          <p class="muted">${t('Save a version before a big change, or when you send the presentation to someone: you can look at it later and go back to it.')}</p>
        </div>`}
    <${Hint}>
      ${t('Versions are kept inside the presentation file, with the media they use, and are written when you save. Whoever gets the file gets its history: delete it here before sharing if it should stay with you.')}
    </${Hint}>
  <//>`;
}

/** Runs a dialog that takes the modal's place, then shows the history again, on the version it was on. */
async function reopen(run, picked = null) {
  const docId = state.doc?.docId;
  const out = await run();
  if (state.doc?.docId !== docId) return null;
  openVersions(picked);
  return out;
}
