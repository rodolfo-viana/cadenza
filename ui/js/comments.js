// Review comments: the Comments tab of the inspector and the pins on the
// canvas.
//
// Comments live in the presentation (slide.comments) and are edited with
// operations like everything else, so they are saved, undone and recovered
// with it. Rust never renders them: no presentation or export shows them.

import { html, useEffect, useRef, useState } from './lib.js';
import { Icon } from './icons.js';
import { state, set, apply, useStore, currentSlide, pages, settings, updateSettings, goToSlide, select } from './store.js';
import { Button } from './ui.js';
import { Segmented } from './controls.js';
import { elementName } from './element-label.js';
import { slideTitle } from './panels.js';
import { dialog } from './api.js';
import { t, tn, language } from './i18n.js';
import { cls, timeAgo, bounds } from './util.js';

/** The name comments are signed with: the reviewer's, else the presentation's author. */
export const commentAuthor = () => (settings().commentAuthor || state.doc?.deck.author || '').trim();

export const openComments = (slide = currentSlide()) => slide?.comments?.filter((c) => !c.resolved) || [];

/** Shows the Comments tab, ready to write about the selected object (or the slide). */
export function startComment() {
  if (!settings().showInspector) updateSettings({ showInspector: true });
  set({ tab: 'comments', commentFocus: { compose: Date.now() } });
}

/** Shows the Comments tab with one comment in view. */
export function showComment(id) {
  if (!settings().showInspector) updateSettings({ showInspector: true });
  set({ tab: 'comments', commentFocus: { id } });
}

const when = (ms) => {
  try {
    return new Date(ms).toLocaleString(language(), { dateStyle: 'medium', timeStyle: 'short' });
  } catch {
    return new Date(ms).toLocaleString();
  }
};

function Composer({ placeholder, label, onSubmit, autofocus, initial = '', onCancel }) {
  const [text, setText] = useState(initial);
  const ref = useRef();
  const sending = useRef(false);
  // `autofocus` may be a token: a new one brings the focus back to the
  // field without losing what is typed in it.
  useEffect(() => {
    if (autofocus) ref.current?.focus();
  }, [autofocus]);
  const submit = async () => {
    // One comment per Enter, however long the key is held or the answer takes.
    if (!text.trim() || sending.current) return;
    sending.current = true;
    try {
      if ((await onSubmit(text)) !== false) setText('');
    } finally {
      sending.current = false;
    }
  };
  return html`<div class="comment-composer">
    <textarea
      ref=${ref}
      class="textfield"
      rows="2"
      placeholder=${placeholder}
      value=${text}
      onInput=${(e) => setText(e.target.value)}
      onKeyDown=${(e) => {
        // Enter sends; Shift+Enter breaks the line.
        if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
          e.preventDefault();
          if (!e.repeat) submit();
        } else if (e.key === 'Escape' && onCancel) {
          e.preventDefault();
          e.stopPropagation();
          onCancel();
        }
      }}
    ></textarea>
    <div class="row-inline">
      ${onCancel && html`<${Button} size="sm" variant="ghost" label=${t('Cancel')} onClick=${onCancel} />`}
      <span class="spacer" />
      <${Button} size="sm" variant="primary" label=${label} disabled=${!text.trim()} onClick=${submit} />
    </div>
  </div>`;
}

function CommentCard({ slide, comment, focused }) {
  const [replying, setReplying] = useState(false);
  // null, 'comment' or a reply's id.
  const [editing, setEditing] = useState(null);
  const ref = useRef();
  useEffect(() => {
    if (focused) ref.current?.scrollIntoView({ block: 'nearest' });
  }, [focused]);
  const el = comment.element && slide.elements.find((e) => e.id === comment.element);
  const op = (o) => apply({ slide: slide.id, comment: comment.id, ...o }, { navigate: false, select: false });
  const remove = async (reply = null) => {
    const ok = await dialog.ask(reply ? t('Delete this reply?') : comment.replies?.length ? t('Delete this comment and its replies?') : t('Delete this comment?'), { title: t('Delete Comment'), kind: 'warning' });
    if (ok) op({ op: 'deleteComment', reply });
  };
  const head = (c, replyId = null) => html`<div class="comment-head">
    <span class="comment-author"><${Icon} name="user-round" size=${12} /><span class="clip">${c.author || t('Anonymous')}</span></span>
    <span class="comment-time" title=${when(c.created)}>${timeAgo(c.created)}</span>
    <span class="spacer" />
    <button type="button" class="icon-btn" title=${t('Edit')} onClick=${() => setEditing(replyId || 'comment')}><${Icon} name="pencil" size=${12} /></button>
    <button type="button" class="icon-btn" title=${t('Delete')} onClick=${() => remove(replyId)}><${Icon} name="trash-2" size=${12} /></button>
  </div>`;
  const body = (c, replyId = null) =>
    editing === (replyId || 'comment')
      ? html`<${Composer} initial=${c.text} autofocus label=${t('Save')} onCancel=${() => setEditing(null)} onSubmit=${async (text) => { await op({ op: 'editComment', reply: replyId, text }); setEditing(null); }} />`
      : html`<p class="comment-text">${c.text}</p>`;
  return html`<article ref=${ref} class=${cls('comment', comment.resolved && 'resolved', focused && 'focused')}>
    <button
      type="button"
      class="comment-target"
      disabled=${!el}
      title=${el ? t('Select the object') : ''}
      onClick=${() => el && select([el.id])}
    >
      <${Icon} name=${el ? 'square-mouse-pointer' : 'presentation'} size=${12} />
      <span class="clip">${el ? elementName(el) : comment.detached ? t('Deleted object: {name}', { name: t(comment.detached) }) : t('Whole slide')}</span>
    </button>
    ${head(comment)} ${body(comment)}
    ${(comment.replies || []).map((r) => html`<div class="comment-reply" key=${r.id}>${head(r, r.id)} ${body(r, r.id)}</div>`)}
    ${replying
      ? html`<${Composer} autofocus placeholder=${t('Reply…')} label=${t('Reply')} onCancel=${() => setReplying(false)} onSubmit=${async (text) => { await op({ op: 'replyComment', author: commentAuthor(), text }); setReplying(false); }} />`
      : html`<div class="row-inline comment-actions">
          <${Button} size="sm" variant="ghost" icon="message-square" label=${t('Reply')} onClick=${() => setReplying(true)} />
          <span class="spacer" />
          <${Button} size="sm" icon=${comment.resolved ? 'rotate-ccw' : 'check'} label=${comment.resolved ? t('Reopen') : t('Resolve')} onClick=${() => op({ op: 'resolveComment', resolved: !comment.resolved })} />
        </div>`}
  </article>`;
}

export function CommentsPanel() {
  const st = useStore();
  const slide = currentSlide();
  const [show, setShow] = useState('open');
  const [name, setName] = useState(null);
  if (!slide) return null;
  const all = slide.comments || [];
  const focus = st.commentFocus || {};
  // A resolved comment asked for by its pin is shown too.
  const shown = all.filter((c) => show === 'all' || !c.resolved || c.id === focus.id);
  const selected = st.selection.length === 1 ? slide.elements.find((e) => e.id === st.selection[0]) : null;
  const others = pages()
    .map((s, i) => ({ s, i, n: openComments(s).length }))
    .filter((x) => x.n && x.s.id !== slide.id);
  const author = commentAuthor();
  const add = async (text) => {
    const out = await apply({ op: 'addComment', slide: slide.id, element: selected?.id || null, author, text }, { navigate: false, select: false });
    if (out?.created?.[0]) set({ commentFocus: { id: out.created[0] } });
    return !!out;
  };
  return html`
    <div class="insp-title">
      <span>${t('Comments')}</span>
      <span class="muted">${tn('{n} open', '{n} open', openComments(slide).length)}</span>
    </div>
    <div class="comments">
      <label class="comment-name">
        <span class="muted small">${t('Commenting as')}</span>
        <input
          class="textfield"
          placeholder=${t('Your name')}
          value=${name ?? author}
          onInput=${(e) => setName(e.target.value)}
          onBlur=${() => {
            if (name != null && name.trim() !== (settings().commentAuthor || '')) updateSettings({ commentAuthor: name.trim() });
            setName(null);
          }}
        />
      </label>
      <${Composer}
        key=${'new:' + slide.id}
        autofocus=${focus.compose || 0}
        placeholder=${selected ? t('Comment on “{name}”…', { name: elementName(selected) }) : t('Comment on this slide…')}
        label=${t('comments::Comment')}
        onSubmit=${add}
      />
      ${all.length > 0 &&
      html`<${Segmented}
        full
        value=${show}
        options=${[
          { value: 'open', label: t('comments::Open') },
          { value: 'all', label: t('All ({n})', { n: all.length }) },
        ]}
        onChange=${setShow}
      />`}
      ${shown.map((c) => html`<${CommentCard} key=${c.id} slide=${slide} comment=${c} focused=${focus.id === c.id} />`)}
      ${!shown.length && html`<p class="ihint">${all.length ? t('Every comment on this slide is resolved.') : t('No comments on this slide. Select an object to comment on it, or comment on the slide as a whole.')}</p>`}
      ${others.length > 0 &&
      html`<div class="comment-others">
        <div class="theme-group-label">${t('Open comments elsewhere')}</div>
        ${others.map(
          ({ s, i, n }) => html`<button type="button" class="comment-jump" onClick=${() => goToSlide(s.id)}>
            <span class="pill">${n}</span><span class="clip">${st.layoutMode ? t(s.name) : `${i + 1}. ${slideTitle(s)}`}</span>
          </button>`,
        )}
      </div>`}
      <p class="ihint">${t('Comments are saved in the presentation file. The audience never sees them: they are in no presentation, export or print.')}</p>
    </div>
  `;
}

/** Pins on the canvas: one per object with open comments, and one for the slide's own. */
export function CommentPins({ slide, scale, geom, width }) {
  const open = openComments(slide);
  if (!open.length) return null;
  const groups = new Map();
  for (const c of open) {
    const key = c.element && slide.elements.some((e) => e.id === c.element) ? c.element : '';
    groups.set(key, [...(groups.get(key) || []), c]);
  }
  return [...groups].map(([key, list]) => {
    const el = key && slide.elements.find((e) => e.id === key);
    const b = el ? bounds(geom(el)) : null;
    const style = b ? { left: (b.x + b.w) * scale + 'px', top: b.y * scale + 'px' } : { left: width * scale + 8 + 'px', top: '0px' };
    return html`<button
      type="button"
      key=${'pin:' + key}
      class=${cls('comment-pin', !el && 'on-slide')}
      style=${style}
      title=${list.map((c) => `${c.author || t('Anonymous')}: ${c.text}`).join('\n')}
      onPointerDown=${(e) => e.stopPropagation()}
      onDblClick=${(e) => e.stopPropagation()}
      onClick=${(e) => {
        e.stopPropagation();
        if (el) select([el.id]);
        showComment(list[0].id);
      }}
    >
      <${Icon} name="message-square" size=${12} />${list.length > 1 ? html`<span>${list.length}</span>` : null}
    </button>`;
  });
}
