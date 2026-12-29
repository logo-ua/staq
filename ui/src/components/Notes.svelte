<script lang="ts">
  // What is said by the way. It stands above the band below and never takes the
  // place of its buttons.
  import { flip } from 'svelte/animate'
  import { cubicOut } from 'svelte/easing'
  import { calm } from '../dash/motion'
  import { putBack } from '../lib/actions'
  import { T } from '../lib/i18n.svelte'
  import { base } from '../lib/path'
  import { app, hush } from '../lib/state.svelte'
  import Icon from './Icon.svelte'

  const said = (words: string | (() => string)) => (typeof words === 'string' ? words : words())
  const rise = (_: Element, { duration = 240 } = {}) => ({
    duration: calm() ? 0 : duration,
    easing: cubicOut,
    css: (k: number) => `opacity:${k}; transform: translateY(${(1 - k) * 12}px)`,
  })
</script>

<div class="place">
  <div class="stack">
    {#each app.edited as e (e.path)}
      <div class="note plate" in:rise out:rise={{ duration: 140 }} animate:flip={{ duration: calm() ? 0 : 200 }}>
        <span class="text">{T('put_back', { name: base(e.path) })}</span>
        <button class="btn primary" onclick={() => void putBack(e)}>{T('update')}</button>
        <button class="round small" aria-label={T('no_need')} onclick={() => (app.edited = app.edited.filter((x) => x !== e))}><Icon name="x" size={11} /></button>
      </div>
    {/each}
    {#if app.toast && !app.drag?.target}
      {#key app.toast.id}
        <div class={['note', 'plate', !app.toast.action && 'one', app.toast.bad && 'bad']} role="status" in:rise>
          {#if app.toast.bad}<span class="sign"><Icon name="alert" size={16} /></span>{/if}
          <span class="text">{said(app.toast.text)}</span>
          {#if app.toast.action}
            {@const act = app.toast.action}
            <button
              class="btn"
              onclick={() => {
                // the message is gone before its button has done its work
                const { run } = act
                hush()
                run()
              }}>{said(act.label)}</button
            >
          {/if}
        </div>
      {/key}
    {/if}
  </div>
</div>

<style>
  /* takes no room: whatever is below pushes it up */
  .place {
    position: relative;
    height: 0;
  }
  .stack {
    position: absolute;
    inset: auto 0 14px;
    z-index: 12;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 9px;
    pointer-events: none;
  }
  .note {
    position: relative;
    display: flex;
    align-items: center;
    gap: 14px;
    max-width: calc(100% - 40px);
    min-height: 46px;
    padding-block: 6px;
    padding-inline: 20px 8px;
    pointer-events: auto;
  }
  @supports (corner-shape: bevel) {
    .note {
      corner-shape: bevel;
      border-start-start-radius: 13px;
      border-end-end-radius: 13px;
    }
  }
  .one {
    padding-inline-end: 22px;
  }
  .sign {
    display: grid;
    color: var(--danger);
  }
  .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .small {
    width: 24px;
    height: 24px;
    margin-inline-end: -4px;
  }
</style>
