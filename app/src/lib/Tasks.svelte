<script lang="ts">
  import { ui } from './ui.svelte'
  import { flip } from 'svelte/animate'
  import { fade, fly, slide } from 'svelte/transition'
  import { api, errText, type Park, type Space, type StepIn, type Task } from './api'
  import TaskCard from './TaskCard.svelte'
  import TaskReport from './TaskReport.svelte'
  import { REMIND_PRESETS, SUGGEST, current, defaultFollowUp, when } from './tasks'

  let { refreshKey = 0 }: { refreshKey?: number } = $props()

  const SHOW_DONE_KEY = 'timlo.tasks.showDone'
  function readShowDone(): boolean {
    try {
      return localStorage.getItem(SHOW_DONE_KEY) === '1'
    } catch {
      return false
    }
  }

  // Work or private: each device remembers which one it shows.
  const SPACE_KEY = 'timlo.tasks.space'
  function readSpace(): Space {
    try {
      return localStorage.getItem(SPACE_KEY) === 'private' ? 'private' : 'work'
    } catch {
      return 'work'
    }
  }
  const SPACES: [Space, string][] = [
    ['work', 'Work'],
    ['private', 'Private'],
  ]
  const spaceName = (s: Space) => (s === 'work' ? 'Work' : 'Private')
  let space = $state<Space>(readSpace())

  function setSpace(s: Space) {
    if (s === space) return
    space = s
    openId = null
    try {
      localStorage.setItem(SPACE_KEY, s)
    } catch {}
  }

  let tasks = $state<Task[]>([])
  let doneCount = $state(0)
  let showDone = $state(readShowDone())
  let loaded = $state(false)
  let error = $state('')
  let openId = $state<string | null>(null)
  let reporting = $state(false)
  let now = $state(Date.now())

  let newTitle = $state('')
  let newInput = $state<HTMLInputElement>()

  // Quick add (Waybar right-click, the Android widget): focus the box.
  $effect(() => {
    if (ui.quickAdd && newInput) newInput.focus()
  })

  // Keep "for 2h" and overdue follow-ups fresh.
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 30_000)
    return () => clearInterval(t)
  })

  async function load() {
    try {
      const r = await api.tasks(space, showDone)
      tasks = r.tasks
      doneCount = r.done_count
      loaded = true
      error = ''
      now = Date.now()
      if (openId && !tasks.some((t) => t.id === openId)) openId = null
    } catch (e) {
      error = errText(e)
    }
  }

  $effect(() => {
    refreshKey
    showDone
    space
    load()
  })

  function toggleShowDone() {
    showDone = !showDone
    try {
      localStorage.setItem(SHOW_DONE_KEY, showDone ? '1' : '0')
    } catch {}
  }

  async function add(e: SubmitEvent) {
    e.preventDefault()
    const title = newTitle.trim()
    if (!title) return
    newTitle = ''
    try {
      await api.addTask(title, space)
      await load()
    } catch (err) {
      error = errText(err)
    }
  }

  const active = $derived(tasks.find((t) => t.stage === 'active'))
  const waiting = $derived(tasks.filter((t) => t.stage === 'waiting'))
  const backlog = $derived(tasks.filter((t) => t.stage === 'backlog'))
  const done = $derived(tasks.filter((t) => t.stage === 'done'))
  const followUps = $derived(waiting.filter((t) => (current(t)?.remind_at ?? Infinity) <= now).length)

  // ---- one active task: ask what happens to the current one --------------
  let parking = $state<{ other: Task; resolve: (p: Park | null) => void } | null>(null)
  let parkTitle = $state('')
  let parkRemind = $state<number | null>(null)

  function askPark(other: Task): Promise<Park | null> {
    parkTitle = ''
    parkRemind = defaultFollowUp()
    return new Promise((resolve) => (parking = { other, resolve }))
  }
  function answerPark(p: Park | null) {
    parking?.resolve(p)
    parking = null
  }

  // ---- a task leaves the list: say where it went, and offer a way back ---
  let notice = $state<{ id: string; text: string; undo: () => Promise<void> } | null>(null)
  let noticeTimer: ReturnType<typeof setTimeout> | undefined
  $effect(() => () => clearTimeout(noticeTimer))

  function dismissNotice() {
    clearTimeout(noticeTimer)
    notice = null
  }
  function tell(id: string, text: string, undo: () => Promise<void>) {
    notice = { id, text, undo }
    clearTimeout(noticeTimer)
    noticeTimer = setTimeout(() => (notice = null), 10_000)
  }
  async function undoNotice() {
    const n = notice
    dismissNotice()
    await n?.undo()
  }

  async function finish(t: Task) {
    try {
      await api.finishTask(t.id)
      tell(t.id, `“${t.title}” moved to Done`, () => reopen(t))
      await load()
    } catch (e) {
      error = errText(e)
    }
  }

  async function moveSpace(t: Task, to: Space) {
    try {
      await api.setTaskSpace(t.id, to)
      tell(t.id, `“${t.title}” moved to ${spaceName(to)}`, () => putBack(t, t.space))
      await load()
    } catch (e) {
      error = errText(e)
    }
  }
  async function putBack(t: Task, to: Space) {
    try {
      await api.setTaskSpace(t.id, to)
      openId = t.id
      await load()
    } catch (e) {
      error = errText(e)
    }
  }

  /** Back to the stage it was in before it was done, opened to show it. */
  async function reopen(t: { id: string }) {
    if (notice?.id === t.id) dismissNotice()
    try {
      await api.unfinishTask(t.id)
      openId = t.id
      await load()
    } catch (e) {
      error = errText(e)
    }
  }

  async function advance(t: Task, step: StepIn): Promise<boolean> {
    let park: Park | null = null
    if (step.kind !== 'waiting' && active && active.id !== t.id) {
      park = await askPark(active)
      if (!park) return false
    }
    try {
      await api.advanceTask(t.id, step, park)
      openId = t.id
      await load()
      return true
    } catch (e) {
      error = errText(e)
      return false
    }
  }
</script>

{#if error}<p class="error" transition:slide={{ duration: 120 }}>{error}</p>{/if}

<header class="head">
  <div>
    <div class="title-row">
      <h2>Tasks</h2>
      <div class="spaces" role="tablist" aria-label="Work or private">
        {#each SPACES as [id, label]}
          <button role="tab" aria-selected={space === id} class:on={space === id} onclick={() => setSpace(id)}>{label}</button>
        {/each}
      </div>
    </div>
    <p class="muted">
      {active ? '1 active' : 'Nothing active'} · {waiting.length} waiting · {backlog.length} in backlog{followUps
        ? ` · ${followUps} to follow up`
        : ''}
    </p>
  </div>
  <button class="report" onclick={() => (reporting = true)}>
    <span aria-hidden="true">📣</span> Update
  </button>
</header>

<form class="add" onsubmit={add}>
  <span class="plus" aria-hidden="true">+</span>
  <input bind:this={newInput} bind:value={newTitle} placeholder={space === 'work' ? 'Add a work task…' : 'Add a private task…'} aria-label="New task" enterkeyhint="done" />
</form>

{#if loaded && !tasks.length}
  <div class="empty muted">
    {#if doneCount && !showDone}
      All clear. {doneCount} done task{doneCount === 1 ? '' : 's'} hidden.
    {:else}
      Nothing here yet. Add what you're working on, then press <b>Start</b>.
    {/if}
  </div>
{/if}

{#snippet card(t: Task)}
  <TaskCard
    task={t}
    open={openId === t.id}
    {now}
    onToggle={(o) => (openId = o ? t.id : null)}
    onChanged={load}
    onError={(m) => (error = m)}
    {advance}
    {finish}
    onMoveSpace={moveSpace}
    {reopen}
  />
{/snippet}

{#if active}
  <section class="lane">
    {#key active.id}
      <div in:fly={{ y: 10, duration: 220 }}>{@render card(active)}</div>
    {/key}
  </section>
{:else if loaded && tasks.length}
  <div class="idle muted" transition:fade={{ duration: 120 }}>Nothing in progress. Start something from the backlog.</div>
{/if}

{#if waiting.length}
  <section class="lane">
    <h3 class="lane-head"><span class="swatch waiting"></span>Waiting <span class="count">{waiting.length}</span></h3>
    <div class="list">
      {#each waiting as t (t.id)}
        <div animate:flip={{ duration: 200 }} transition:slide={{ duration: 180 }}>{@render card(t)}</div>
      {/each}
    </div>
  </section>
{/if}

{#if backlog.length}
  <section class="lane">
    <h3 class="lane-head"><span class="swatch backlog"></span>Backlog <span class="count">{backlog.length}</span></h3>
    <div class="list">
      {#each backlog as t (t.id)}
        <div animate:flip={{ duration: 200 }} transition:slide={{ duration: 180 }}>{@render card(t)}</div>
      {/each}
    </div>
  </section>
{/if}

{#if doneCount}
  <section class="lane">
    <button class="lane-head toggle" onclick={toggleShowDone} aria-expanded={showDone}>
      <span class="swatch done"></span>Done <span class="count">{doneCount}</span>
      <span class="chev" class:on={showDone} aria-hidden="true">›</span>
    </button>
    {#if showDone}
      <div class="list" transition:slide={{ duration: 180 }}>
        {#each done as t (t.id)}
          <div animate:flip={{ duration: 200 }}>{@render card(t)}</div>
        {/each}
      </div>
    {/if}
  </section>
{/if}

{#if notice}
  <div class="toast" role="status" transition:fly={{ y: 20, duration: 180 }}>
    <span class="toast-text">{notice.text}</span>
    <button onclick={undoNotice}>Undo</button>
    <button class="ghost" onclick={dismissNotice} aria-label="Dismiss">✕</button>
  </div>
{/if}

{#if reporting}<TaskReport {space} onClose={() => (reporting = false)} />{/if}

{#if parking}
  {@const cur = current(parking.other)}
  <div class="scrim" transition:fade={{ duration: 120 }} onclick={() => answerPark(null)} role="presentation"></div>
  <div class="center">
  <div class="dialog card" role="dialog" aria-modal="true" aria-label="Switch task" transition:fly={{ y: 20, duration: 180 }}>
    <h3>“{parking.other.title}” is in progress</h3>
    <p class="muted">
      You work on one thing at a time{cur ? ` (it's on “${cur.title}”)` : ''}. What happens to it?
    </p>

    <div class="choice">
      <strong>It's waiting on something</strong>
      <input bind:value={parkTitle} placeholder={SUGGEST.waiting[0]} aria-label="Waiting for" />
      <div class="chips">
        {#each SUGGEST.waiting as s}
          <button class="mini" class:on={parkTitle === s} onclick={() => (parkTitle = s)}>{s}</button>
        {/each}
      </div>
      <div class="chips">
        <span class="muted">Follow up:</span>
        <button class="mini" class:on={parkRemind === null} onclick={() => (parkRemind = null)}>Never</button>
        {#each REMIND_PRESETS as p}
          <button class="mini" onclick={() => (parkRemind = p.at())}>{p.label}</button>
        {/each}
        {#if parkRemind}<span class="muted">{when(parkRemind)}</span>{/if}
      </div>
      <button
        class="primary"
        onclick={() => answerPark({ to: 'waiting', title: parkTitle.trim() || SUGGEST.waiting[0], remind_at: parkRemind })}
        >Move to Waiting</button
      >
    </div>

    <div class="row">
      <button onclick={() => answerPark({ to: 'backlog' })}>Pause it (back to backlog)</button>
      <span class="spacer"></span>
      <button class="ghost" onclick={() => answerPark(null)}>Cancel</button>
    </div>
  </div>
  </div>
{/if}

<style>
  .center {
    position: fixed;
    inset: 0;
    z-index: 11;
    display: grid;
    place-items: center;
    pointer-events: none;
  }
  :global(:root) {
    --k-work: var(--accent);
    --k-waiting: #b7791f;
    --k-testing: #7b5cc4;
    --k-issue: var(--missed);
  }
  @media (prefers-color-scheme: dark) {
    :global(:root) {
      --k-waiting: #f0c060;
      --k-testing: #b9a2f2;
    }
  }

  .head {
    display: flex;
    justify-content: space-between;
    align-items: flex-end;
    gap: 1rem;
    margin-bottom: 0.75rem;
  }
  .head p {
    margin: 0.1rem 0 0;
    font-size: 0.88rem;
  }
  .title-row {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    flex-wrap: wrap;
  }
  .title-row h2 {
    margin: 0;
  }
  .spaces {
    display: flex;
    background: var(--surface-2);
    border-radius: 999px;
    padding: 0.15rem;
    gap: 0.15rem;
  }
  .spaces button {
    border: none;
    background: transparent;
    border-radius: 999px;
    padding: 0.2rem 0.8rem;
    font-size: 0.85rem;
  }
  .spaces button.on {
    background: var(--surface);
    font-weight: 600;
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.12);
  }
  .report {
    border-radius: 999px;
    font-weight: 600;
    white-space: nowrap;
  }

  .add {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.35rem 0.6rem;
    margin-bottom: 1rem;
  }
  .add:focus-within {
    border-color: var(--accent);
  }
  .add input {
    flex: 1;
    border: none;
    background: transparent;
    padding: 0.35rem 0;
    font-size: 1rem;
  }
  .add input:focus {
    outline: none;
  }
  .plus {
    color: var(--accent);
    font-size: 1.3rem;
    line-height: 1;
    width: 1.5rem;
    text-align: center;
  }

  .empty,
  .idle {
    text-align: center;
    padding: 1.5rem 1rem;
  }
  .idle {
    border: 1px dashed var(--border);
    border-radius: var(--radius);
    padding: 0.9rem;
    margin-bottom: 1rem;
    font-size: 0.9rem;
  }

  .lane {
    margin-bottom: 1.1rem;
  }
  .lane-head {
    display: flex;
    align-items: center;
    gap: 0.45rem;
    font-size: 0.78rem;
    text-transform: uppercase;
    letter-spacing: 0.07em;
    color: var(--muted);
    margin: 0 0 0.45rem;
    font-weight: 700;
  }
  .lane-head.toggle {
    border: none;
    background: transparent;
    padding: 0;
  }
  .lane-head.toggle:hover:not(:disabled) {
    background: transparent;
    color: var(--text);
  }
  .count {
    background: var(--surface-2);
    border-radius: 999px;
    padding: 0 0.45rem;
    letter-spacing: 0;
  }
  .chev {
    font-size: 1.1rem;
    transition: transform 0.15s;
  }
  .chev.on {
    transform: rotate(90deg);
  }
  .swatch {
    width: 0.6rem;
    height: 0.6rem;
    border-radius: 3px;
  }
  .swatch.waiting {
    background: var(--k-waiting);
  }
  .swatch.backlog {
    background: var(--border);
  }
  .swatch.done {
    background: var(--done);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 0.45rem;
  }

  /* Sticky, so it shows even when the list is scrolled. */
  .toast {
    position: sticky;
    bottom: 0.75rem;
    z-index: 9;
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.5rem 0.75rem;
    background: var(--surface);
    border: 1px solid var(--done);
    border-radius: var(--radius);
    box-shadow: 0 6px 24px rgb(0 0 0 / 0.2);
    font-size: 0.9rem;
  }
  .toast-text {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .scrim {
    position: fixed;
    inset: 0;
    background: rgb(0 0 0 / 0.35);
    z-index: 10;
  }
  .dialog {
    pointer-events: auto;
    width: min(30rem, calc(100vw - 1.5rem));
    max-height: calc(100vh - 2rem);
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 0.7rem;
    box-shadow: 0 12px 40px rgb(0 0 0 / 0.25);
  }
  .dialog p {
    margin: 0;
    font-size: 0.9rem;
  }
  .choice {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    padding: 0.7rem;
    border-radius: var(--radius);
    background: color-mix(in srgb, var(--k-waiting) 8%, var(--surface));
    border: 1px solid color-mix(in srgb, var(--k-waiting) 35%, var(--border));
  }
  .choice input {
    padding: 0.4rem 0.55rem;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3rem;
    align-items: center;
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
</style>
