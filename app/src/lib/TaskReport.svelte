<script lang="ts">
  import { fade, fly } from 'svelte/transition'
  import { api, errText, type Space } from './api'
  import { dateKey } from './tasks'

  let { space, onClose }: { space: Space; onClose: () => void } = $props()

  type Span = 'today' | 'yesterday' | 'week'
  let span = $state<Span>('today')
  let text = $state('')
  let error = $state('')
  let copied = $state(false)
  let isAndroid = /android/i.test(navigator.userAgent)

  function range(s: Span): [string, string] {
    const d = new Date()
    if (s === 'yesterday') {
      d.setDate(d.getDate() - 1)
      return [dateKey(d), dateKey(d)]
    }
    const to = dateKey(d)
    if (s === 'week') d.setDate(d.getDate() - 6)
    return [dateKey(d), to]
  }

  $effect(() => {
    const [from, to] = range(span)
    api
      .taskReport(from, to, space)
      .then((t) => ((text = t), (error = '')))
      .catch((e) => (error = errText(e)))
  })

  async function copy() {
    try {
      await navigator.clipboard.writeText(text)
    } catch {
      const ta = document.createElement('textarea')
      ta.value = text
      document.body.append(ta)
      ta.select()
      document.execCommand('copy')
      ta.remove()
    }
    copied = true
    setTimeout(() => (copied = false), 1500)
  }

  async function share() {
    try {
      await api.shareText(text)
    } catch (e) {
      error = errText(e)
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === 'Escape') onClose()
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="scrim" transition:fade={{ duration: 120 }} onclick={onClose} role="presentation"></div>
<div class="center">
  <div class="sheet card" role="dialog" aria-modal="true" aria-label="Status update" transition:fly={{ y: 24, duration: 180 }}>
  <header class="row">
    <h3>Status update</h3>
    <span class="muted">· {space === 'work' ? 'Work' : 'Private'} tasks</span>
    <span class="spacer"></span>
    <button class="ghost" onclick={onClose} aria-label="Close">✕</button>
  </header>

  <div class="seg" role="tablist">
    {#each [['today', 'Today'], ['yesterday', 'Yesterday'], ['week', 'Last 7 days']] as [id, label]}
      <button role="tab" aria-selected={span === id} class:on={span === id} onclick={() => (span = id as Span)}>{label}</button>
    {/each}
  </div>

  {#if error}<p class="error">{error}</p>{/if}
  <textarea bind:value={text} rows="12" aria-label="Report text"></textarea>
  <p class="muted hint">Edit freely before sending. *Stars* show as bold in WhatsApp.</p>

  <div class="row">
    <button onclick={copy}>{copied ? 'Copied ✓' : 'Copy'}</button>
    <span class="spacer"></span>
    <button class="primary wa" onclick={share}>{isAndroid ? 'Share…' : 'Open in WhatsApp'}</button>
  </div>
</div>
</div>

<style>
  .center {
    position: fixed;
    inset: 0;
    z-index: 11;
    display: grid;
    place-items: center;
    pointer-events: none;
  }
  .scrim {
    position: fixed;
    inset: 0;
    background: rgb(0 0 0 / 0.35);
    z-index: 10;
  }
  .sheet {
    pointer-events: auto;
    width: min(34rem, calc(100vw - 1.5rem));
    max-height: calc(100vh - 2rem);
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    box-shadow: 0 12px 40px rgb(0 0 0 / 0.25);
  }
  .seg {
    display: flex;
    background: var(--surface-2);
    border-radius: 999px;
    padding: 0.2rem;
    gap: 0.2rem;
  }
  .seg button {
    flex: 1;
    border: none;
    background: transparent;
    border-radius: 999px;
    font-size: 0.85rem;
  }
  .seg button.on {
    background: var(--surface);
    font-weight: 600;
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.12);
  }
  textarea {
    font: inherit;
    font-size: 0.9rem;
    color: inherit;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface-2);
    padding: 0.6rem;
    resize: vertical;
    line-height: 1.5;
  }
  .hint {
    margin: 0;
    font-size: 0.78rem;
  }
  .wa {
    background: #25d366;
    border-color: #25d366;
    color: #0b2e17;
    font-weight: 600;
  }
  .wa:hover:not(:disabled) {
    background: #25d366;
  }
</style>
