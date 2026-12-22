<script lang="ts">
  import { slide, fade } from 'svelte/transition'
  import { api, errText, type Space, type Step, type StepIn, type StepKind, type Task } from './api'
  import {
    KINDS,
    SUGGEST,
    REMIND_PRESETS,
    age,
    current,
    defaultFollowUp,
    fromLocalInput,
    kindLabel,
    nextGuess,
    shortDate,
    stepLength,
    toLocalInput,
    when,
  } from './tasks'

  let {
    task,
    open,
    now,
    onToggle,
    onChanged,
    onError,
    advance,
    finish,
    reopen,
    onMoveSpace,
  }: {
    task: Task
    open: boolean
    now: number
    onToggle: (open: boolean) => void
    onChanged: () => void
    onError: (msg: string) => void
    /** Move the task on; asks about the active task first if needed. */
    advance: (t: Task, step: StepIn) => Promise<boolean>
    /** Mark the whole task done. */
    finish: (t: Task) => Promise<void>
    /** Undo done: back to the stage it was in. */
    reopen: (t: Task) => Promise<void>
    /** Move it to the other space (work ↔ private). */
    onMoveSpace: (t: Task, to: Space) => void
  } = $props()

  const cur = $derived(current(task))
  const last = $derived(task.steps.at(-1))
  const overdue = $derived(!!cur?.remind_at && cur.remind_at <= now)
  const hero = $derived(task.stage === 'active')
  const firstStart = $derived(task.steps[0]?.started_at)

  // ---- composer: the next step ------------------------------------------
  let composing = $state(false)
  let kind = $state<StepKind>('work')
  let stepTitle = $state('')
  let remindAt = $state<number | null>(null)
  let pickTime = $state(false)
  let busy = $state(false)
  let titleInput = $state<HTMLInputElement>()

  function compose(k?: StepKind) {
    kind = k ?? nextGuess(cur ?? last)
    stepTitle = ''
    remindAt = kind === 'waiting' ? defaultFollowUp() : null
    pickTime = false
    composing = true
    if (!open) onToggle(true)
    setTimeout(() => titleInput?.focus(), 180)
  }

  function setKind(k: StepKind) {
    if (k === kind) return
    if (k === 'waiting' && remindAt === null) remindAt = defaultFollowUp()
    else if (kind === 'waiting' && k !== 'waiting') remindAt = null
    kind = k
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault()
    const title = stepTitle.trim() || SUGGEST[kind][0]
    busy = true
    const ok = await advance(task, { kind, title, note: null, remind_at: remindAt })
    busy = false
    if (ok) composing = false
  }

  async function act(f: () => Promise<unknown>) {
    try {
      await f()
      onChanged()
    } catch (e) {
      onError(errText(e))
    }
  }

  // ---- editing one step ---------------------------------------------------
  let editId = $state<string | null>(null)
  let edit = $state({ kind: 'work' as StepKind, title: '', note: '', remind: '' })

  function startEdit(s: Step) {
    if (editId === s.id) {
      editId = null
      return
    }
    editId = s.id
    edit = { kind: s.kind, title: s.title, note: s.note ?? '', remind: s.remind_at ? toLocalInput(s.remind_at) : '' }
  }

  async function saveEdit(s: Step) {
    await act(() =>
      api.updateStep(s.id, edit.kind, edit.title, edit.note || null, edit.remind ? fromLocalInput(edit.remind) : null),
    )
    editId = null
  }

  // ---- task title and notes ---------------------------------------------
  let draft = $state({ title: '', notes: '' })
  let confirmDelete = $state(false)
  $effect(() => {
    if (open) {
      draft = { title: task.title, notes: task.notes ?? '' }
      confirmDelete = false
    } else {
      composing = false
      editId = null
    }
  })

  let saveTimer: ReturnType<typeof setTimeout> | undefined
  function queueSave() {
    clearTimeout(saveTimer)
    saveTimer = setTimeout(saveDraft, 700)
  }
  async function saveDraft() {
    clearTimeout(saveTimer)
    if (!draft.title.trim()) return
    if (draft.title.trim() === task.title && (draft.notes.trim() || null) === (task.notes?.trim() || null)) return
    try {
      await api.updateTask(task.id, draft.title, draft.notes || null)
      task.title = draft.title.trim()
      task.notes = draft.notes.trim() ? draft.notes : null
    } catch (e) {
      onError(errText(e))
    }
  }

  function autosize(el: HTMLTextAreaElement) {
    const fit = () => {
      el.style.height = 'auto'
      el.style.height = `${el.scrollHeight + 2}px`
    }
    fit()
    el.addEventListener('input', fit)
    return { destroy: () => el.removeEventListener('input', fit) }
  }

  function toggle() {
    if (open) saveDraft()
    onToggle(!open)
  }
</script>

<article
  class="card stage-{task.stage}"
  class:hero
  class:open
  style:--k={cur ? `var(--k-${cur.kind})` : task.stage === 'done' ? 'var(--done)' : 'var(--border)'}
>
  <!-- Summary ---------------------------------------------------------- -->
  <div class="top">
    <button class="summary" onclick={toggle} aria-expanded={open}>
      {#if hero}<span class="eyebrow">Working on</span>{/if}
      <span class="title">{task.title}</span>
      <span class="status">
        {#if cur}
          <span class="chip k-{cur.kind}">{KINDS.find((k) => k.id === cur.kind)?.icon} {cur.title}</span>
          <span class="muted">{cur.kind === 'waiting' ? 'waiting' : 'for'} {age(now - cur.started_at)}</span>
        {:else if task.stage === 'done'}
          <span class="muted">Done {task.done_at ? shortDate(task.done_at) : ''}{firstStart && task.done_at ? ` · took ${age(task.done_at - firstStart)}` : ''}</span>
        {:else if task.steps.length}
          <span class="muted">Paused after “{last?.title}”</span>
        {:else}
          <span class="muted">Added {shortDate(task.created_at)}</span>
        {/if}
        {#if cur?.remind_at}
          <span class="remind" class:overdue>{overdue ? '⏰ Follow up now' : `⏰ ${when(cur.remind_at)}`}</span>
        {/if}
      </span>
      {#if task.steps.length}
        <span class="path" aria-hidden="true">
          {#each task.steps as s (s.id)}
            <span class="dot k-{s.kind}" class:now={s.ended_at === null && task.stage !== 'done'}></span>
          {/each}
          {#if task.stage === 'done'}<span class="dot fin"></span>{/if}
        </span>
      {/if}
    </button>

    <div class="actions">
      {#if task.stage === 'backlog'}
        <button class="primary" onclick={() => compose('work')}>Start</button>
      {:else if task.stage === 'done'}
        <button class="ghost" onclick={() => reopen(task)} title="Not finished after all: put it back where it was">Reopen</button>
      {:else}
        <button onclick={() => compose()}>Next step</button>
        <button class="finish" onclick={() => finish(task)} title="The whole task is finished: move it to Done">
          <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3.5 8.5l3 3 6-7" /></svg>
          Done
        </button>
      {/if}
    </div>
  </div>

  <!-- Detail: the journey ---------------------------------------------- -->
  {#if open}
    <div class="detail" transition:slide={{ duration: 180 }}>
      <ol class="journey">
        {#each task.steps as s, i (s.id)}
          {@const isNow = s.ended_at === null && task.stage !== 'done'}
          <li class="node k-{s.kind}" class:now={isNow} class:ended={s.ended_at !== null} transition:fade={{ duration: 120 }}>
            <span class="bullet" aria-hidden="true">
              {#if s.ended_at !== null}<svg viewBox="0 0 16 16"><path d="M3.5 8.5l3 3 6-7" /></svg>{/if}
            </span>
            <div class="body">
              <button class="step-head" onclick={() => startEdit(s)} title="Edit step">
                <span class="step-title">{s.title}</span>
                <span class="tag">{kindLabel(s.kind)}</span>
                <span class="len">{isNow ? `${age(stepLength(s, now))} so far` : age(stepLength(s, now))}</span>
              </button>
              <div class="step-meta muted">
                Step {i + 1} · {when(s.started_at)}{s.ended_at ? ` → ${when(s.ended_at)}` : ''}
              </div>
              {#if s.note && editId !== s.id}<p class="note">{s.note}</p>{/if}

              {#if isNow && editId !== s.id}
                <div class="reminder-row">
                  <span class="muted">{s.kind === 'waiting' ? 'Follow up' : 'Remind me'}:</span>
                  {#each REMIND_PRESETS as p}
                    <button class="mini" onclick={() => act(() => api.setStepReminder(s.id, p.at()))}>{p.label}</button>
                  {/each}
                  {#if s.remind_at}
                    <span class="remind" class:overdue>{when(s.remind_at)}</span>
                    <button class="mini ghost" onclick={() => act(() => api.setStepReminder(s.id, null))} aria-label="Clear reminder">✕</button>
                  {/if}
                </div>
              {/if}

              {#if editId === s.id}
                <div class="edit" transition:slide={{ duration: 140 }}>
                  <div class="kinds">
                    {#each KINDS as k}
                      <button class="kind k-{k.id}" class:on={edit.kind === k.id} onclick={() => (edit.kind = k.id)}>{k.icon} {k.label}</button>
                    {/each}
                  </div>
                  <input bind:value={edit.title} aria-label="Step name" />
                  <textarea use:autosize bind:value={edit.note} rows="2" placeholder="Note: who, what, links…"></textarea>
                  {#if s.ended_at === null}
                    <label class="row muted">Reminder <input type="datetime-local" bind:value={edit.remind} /></label>
                  {/if}
                  <div class="row">
                    <button class="primary" onclick={() => saveEdit(s)}>Save</button>
                    <button onclick={() => (editId = null)}>Cancel</button>
                    <span class="spacer"></span>
                    <button class="ghost danger" onclick={() => act(() => api.deleteStep(s.id))}>
                      {isNow ? 'Undo step' : 'Remove'}
                    </button>
                  </div>
                </div>
              {/if}
            </div>
          </li>
        {/each}

        {#if task.stage === 'done'}
          <li class="node fin ended">
            <span class="bullet" aria-hidden="true"><svg viewBox="0 0 16 16"><path d="M3.5 8.5l3 3 6-7" /></svg></span>
            <div class="body">
              <div class="step-head static"><span class="step-title">Done</span></div>
              <div class="step-meta muted">{task.done_at ? when(task.done_at) : ''}</div>
            </div>
          </li>
        {:else if composing}
          <li class="node next k-{kind}" transition:slide={{ duration: 150 }}>
            <span class="bullet" aria-hidden="true">+</span>
            <form class="body composer" onsubmit={submit}>
              <div class="kinds">
                {#each KINDS as k}
                  <button type="button" class="kind k-{k.id}" class:on={kind === k.id} onclick={() => setKind(k.id)}>{k.icon} {k.label}</button>
                {/each}
              </div>
              <input
                bind:this={titleInput}
                bind:value={stepTitle}
                placeholder={SUGGEST[kind][0]}
                aria-label="Next step"
                enterkeyhint="go"
              />
              <div class="suggest">
                {#each SUGGEST[kind] as sug}
                  <button type="button" class="mini" class:on={stepTitle === sug} onclick={() => (stepTitle = sug)}>{sug}</button>
                {/each}
              </div>
              <div class="reminder-row">
                <span class="muted">{kind === 'waiting' ? 'Follow up' : 'Remind me'}:</span>
                <button type="button" class="mini" class:on={remindAt === null} onclick={() => ((remindAt = null), (pickTime = false))}>Never</button>
                {#each REMIND_PRESETS as p}
                  <button type="button" class="mini" onclick={() => ((remindAt = p.at()), (pickTime = false))}>{p.label}</button>
                {/each}
                <button type="button" class="mini" class:on={pickTime} onclick={() => (pickTime = !pickTime)}>Pick…</button>
                {#if remindAt !== null}<span class="remind">{when(remindAt)}</span>{/if}
              </div>
              {#if pickTime}
                <input
                  type="datetime-local"
                  value={remindAt ? toLocalInput(remindAt) : ''}
                  onchange={(e) => (remindAt = fromLocalInput(e.currentTarget.value))}
                  aria-label="Reminder time"
                />
              {/if}
              <div class="row">
                <button class="primary" disabled={busy}>{task.stage === 'backlog' && !task.steps.length ? 'Start ▸' : 'Move on ▸'}</button>
                <button type="button" onclick={() => (composing = false)}>Cancel</button>
                {#if cur}<span class="muted small">Ends “{cur.title}” now</span>{/if}
              </div>
            </form>
          </li>
        {:else}
          <li class="node next ghost-node">
            <span class="bullet" aria-hidden="true">+</span>
            <div class="body">
              <button class="add-step" onclick={() => compose()}>{task.steps.length ? 'Add the next step' : 'Add the first step'}</button>
            </div>
          </li>
        {/if}
      </ol>

      <input class="title-edit" bind:value={draft.title} oninput={queueSave} onblur={saveDraft} aria-label="Title" />
      <textarea
        use:autosize
        bind:value={draft.notes}
        oninput={queueSave}
        onblur={saveDraft}
        placeholder="Details, links, people involved…"
        rows="2"
        aria-label="Details"
      ></textarea>

      <div class="foot">
        <span class="muted">
          Added {shortDate(task.created_at)}{firstStart && task.stage !== 'done' ? ` · started ${age(now - firstStart)} ago` : ''}
        </span>
        <span class="spacer"></span>
        {#if task.stage === 'active' || task.stage === 'waiting'}
          <button class="ghost" onclick={() => act(() => api.pauseTask(task.id))} title="Stop the current step and move it back to the backlog">To backlog</button>
        {/if}
        <button class="ghost" onclick={() => onMoveSpace(task, task.space === 'work' ? 'private' : 'work')}>
          Move to {task.space === 'work' ? 'Private' : 'Work'}
        </button>
        {#if confirmDelete}
          <button class="danger" onclick={() => act(() => api.deleteTask(task.id))}>Delete task</button>
          <button onclick={() => (confirmDelete = false)}>Keep</button>
        {:else}
          <button class="ghost danger" onclick={() => (confirmDelete = true)}>Delete</button>
        {/if}
      </div>
    </div>
  {/if}
</article>

<style>
  .card {
    position: relative;
    padding: 0;
    overflow: hidden;
    transition: border-color 0.15s, box-shadow 0.15s;
  }
  .card::before {
    content: '';
    position: absolute;
    inset: 0 auto 0 0;
    width: 4px;
    background: var(--k);
  }
  .card.open {
    box-shadow: 0 4px 18px rgb(0 0 0 / 0.08);
  }
  .card.hero {
    border-color: color-mix(in srgb, var(--k) 45%, var(--border));
    background: linear-gradient(135deg, color-mix(in srgb, var(--k) 9%, var(--surface)), var(--surface) 60%);
  }
  .card.stage-done .title {
    color: var(--muted);
  }

  .top {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.55rem 0.7rem 0.55rem 1rem;
  }
  .summary {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.2rem;
    border: none;
    background: transparent;
    padding: 0.15rem 0;
    text-align: left;
  }
  .summary:hover:not(:disabled) {
    background: transparent;
  }
  .eyebrow {
    font-size: 0.7rem;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    font-weight: 700;
    color: var(--k);
  }
  .title {
    font-weight: 600;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hero .title {
    font-size: 1.15rem;
  }
  .status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
    font-size: 0.82rem;
  }
  .chip {
    border-radius: 999px;
    padding: 0.05rem 0.55rem;
    font-weight: 600;
    color: var(--kc);
    background: color-mix(in srgb, var(--kc) 14%, transparent);
  }
  .remind {
    font-size: 0.78rem;
    color: var(--muted);
    white-space: nowrap;
  }
  .remind.overdue {
    color: var(--missed);
    font-weight: 600;
    animation: blink 1.6s ease-in-out infinite;
  }

  /* Mini path: the journey at a glance. */
  .path {
    display: flex;
    align-items: center;
    margin-top: 0.25rem;
  }
  .dot {
    width: 0.6rem;
    height: 0.6rem;
    border-radius: 50%;
    background: var(--kc);
    flex: none;
  }
  .dot + .dot {
    margin-left: 1.1rem;
    position: relative;
  }
  .dot + .dot::before {
    content: '';
    position: absolute;
    right: 100%;
    top: 50%;
    width: 1.1rem;
    height: 2px;
    transform: translateY(-50%);
    background: var(--border);
  }
  .dot.now {
    box-shadow: 0 0 0 0 color-mix(in srgb, var(--kc) 60%, transparent);
    animation: pulse 1.8s ease-out infinite;
  }
  .dot.fin {
    --kc: var(--done);
  }

  .actions {
    display: flex;
    gap: 0.35rem;
    align-items: center;
    flex: none;
  }
  .actions button {
    font-size: 0.85rem;
  }
  .finish {
    display: flex;
    align-items: center;
    gap: 0.25rem;
  }
  .finish svg {
    width: 0.95rem;
    height: 0.95rem;
  }
  .bullet svg {
    width: 70%;
    height: 70%;
  }
  .finish svg,
  .bullet svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 2.4;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .finish:hover:not(:disabled) {
    background: var(--done-bg);
    color: var(--done);
    border-color: var(--done);
  }

  /* Kind colours (also set on --kc for dots and chips). */
  .k-work {
    --kc: var(--k-work);
  }
  .k-waiting {
    --kc: var(--k-waiting);
  }
  .k-testing {
    --kc: var(--k-testing);
  }
  .k-issue {
    --kc: var(--k-issue);
  }

  /* Journey ------------------------------------------------------------- */
  .detail {
    padding: 0.2rem 1rem 0.8rem 1rem;
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }
  .journey {
    list-style: none;
    margin: 0.2rem 0 0.3rem;
    padding: 0;
  }
  .node {
    position: relative;
    display: grid;
    grid-template-columns: 1.6rem 1fr;
    gap: 0.65rem;
    padding-bottom: 0.9rem;
  }
  .node.fin {
    --kc: var(--done);
  }
  /* The line to the next node. */
  .node:not(:last-child)::after {
    content: '';
    position: absolute;
    left: calc(0.8rem - 1px);
    top: 1.7rem;
    bottom: 0.1rem;
    width: 2px;
    background: var(--kc);
    opacity: 0.45;
  }
  .node.now::after {
    background: repeating-linear-gradient(to bottom, var(--kc) 0 4px, transparent 4px 8px);
  }
  .bullet {
    width: 1.6rem;
    height: 1.6rem;
    border-radius: 50%;
    display: grid;
    place-items: center;
    border: 2px solid var(--kc);
    background: var(--surface);
    color: var(--kc);
    font-weight: 700;
    position: relative;
    z-index: 1;
  }
  .node.ended .bullet {
    background: var(--kc);
    color: var(--surface);
  }
  .node.now .bullet {
    background: color-mix(in srgb, var(--kc) 18%, var(--surface));
    animation: pulse 1.8s ease-out infinite;
  }
  .node.now .bullet::after {
    content: '';
    width: 0.55rem;
    height: 0.55rem;
    border-radius: 50%;
    background: var(--kc);
  }
  .node.next .bullet {
    border-style: dashed;
    color: var(--muted);
    border-color: var(--muted);
  }
  .node.next:not(.ghost-node) .bullet {
    border-color: var(--kc);
    color: var(--kc);
  }

  .body {
    min-width: 0;
    padding-top: 0.15rem;
  }
  .step-head {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    width: 100%;
    border: none;
    background: transparent;
    padding: 0;
    text-align: left;
  }
  .step-head:hover:not(:disabled) {
    background: transparent;
  }
  .step-head:hover .step-title {
    text-decoration: underline dotted;
  }
  .step-title {
    font-weight: 600;
  }
  .node.now .step-title {
    color: var(--kc);
  }
  .tag {
    font-size: 0.72rem;
    color: var(--kc);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  .len {
    margin-left: auto;
    font-size: 0.8rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .step-meta {
    font-size: 0.78rem;
  }
  .note {
    margin: 0.3rem 0 0;
    white-space: pre-wrap;
    font-size: 0.88rem;
    background: var(--surface-2);
    border-radius: 6px;
    padding: 0.35rem 0.55rem;
  }

  .reminder-row,
  .suggest,
  .kinds {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    align-items: center;
    margin-top: 0.35rem;
    font-size: 0.8rem;
  }
  .mini {
    font-size: 0.78rem;
    padding: 0.1rem 0.5rem;
    border-radius: 999px;
  }
  .mini.on {
    background: var(--surface-2);
    font-weight: 600;
    border-color: var(--muted);
  }
  .kind {
    border-radius: 999px;
    font-size: 0.82rem;
    padding: 0.2rem 0.65rem;
  }
  .kind.on {
    background: var(--kc);
    border-color: var(--kc);
    color: var(--surface);
    font-weight: 600;
  }
  .kind.on:hover:not(:disabled) {
    background: var(--kc);
  }

  .composer,
  .edit {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }
  .composer > input:not([type='datetime-local']),
  .edit > input {
    font-size: 1rem;
    padding: 0.45rem 0.6rem;
    margin-top: 0.35rem;
  }
  .edit {
    margin-top: 0.4rem;
    padding: 0.5rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .composer .row,
  .edit .row {
    margin-top: 0.3rem;
  }
  .small {
    font-size: 0.78rem;
  }
  .add-step {
    border: 1px dashed var(--border);
    background: transparent;
    color: var(--muted);
    width: 100%;
    text-align: left;
  }

  .title-edit {
    border: none;
    border-bottom: 1px solid var(--border);
    border-radius: 0;
    background: transparent;
    padding: 0.3rem 0;
    font-size: 1.02rem;
    font-weight: 600;
  }
  .title-edit:focus {
    outline: none;
    border-bottom-color: var(--accent);
  }
  textarea {
    font: inherit;
    color: inherit;
    resize: none;
    border: 1px solid transparent;
    border-radius: 6px;
    background: var(--surface-2);
    padding: 0.5rem 0.6rem;
    line-height: 1.5;
  }
  textarea:focus {
    outline: none;
    border-color: var(--border);
    background: var(--surface);
  }
  .foot {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.4rem;
    font-size: 0.8rem;
    padding-top: 0.35rem;
    border-top: 1px solid var(--border);
  }
  .foot button {
    font-size: 0.85rem;
  }

  @keyframes pulse {
    0% {
      box-shadow: 0 0 0 0 color-mix(in srgb, var(--kc) 55%, transparent);
    }
    70% {
      box-shadow: 0 0 0 8px transparent;
    }
    100% {
      box-shadow: 0 0 0 0 transparent;
    }
  }
  @keyframes blink {
    50% {
      opacity: 0.55;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dot.now,
    .node.now .bullet,
    .remind.overdue {
      animation: none;
    }
  }

  @media (max-width: 560px) {
    .hero .top {
      flex-wrap: wrap;
    }
    .hero .actions {
      width: 100%;
      justify-content: flex-end;
    }
    .hero .actions button:first-child {
      flex: 1;
    }
  }
</style>
