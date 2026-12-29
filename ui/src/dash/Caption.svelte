<script lang="ts">
  import { host } from './host'

  let { focused = true, maximized = false, closing }: { focused?: boolean; maximized?: boolean; /** What the cross does when it does not close. */ closing?: string } = $props()
</script>

<!-- like native ones, they never take the keyboard focus -->
<div class={['caption', !focused && 'idle']} role="presentation" onmousedown={(e) => e.preventDefault()}>
  <button tabindex="-1" aria-label={host.t('minimize')} title={host.t('minimize')} onclick={() => host.minimize()}>
    <svg viewBox="0 0 10 10"><path d="M0 5h10" /></svg>
  </button>
  {#if host.toggleMaximize}
    <button tabindex="-1" aria-label={host.t(maximized ? 'restore' : 'maximize')} title={host.t(maximized ? 'restore' : 'maximize')} onclick={() => host.toggleMaximize?.()}>
      {#if maximized}
        <svg viewBox="0 0 10 10"><rect x=".5" y="2.5" width="7" height="7" /><path d="M2.500 .500h7v7" /></svg>
      {:else}
        <svg viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9" /></svg>
      {/if}
    </button>
  {/if}
  <button class="quit" tabindex="-1" aria-label={closing ?? host.t('close')} title={closing ?? host.t('close')} onclick={() => host.close()}>
    <svg viewBox="0 0 10 10"><path d="M.5.5l9 9M9.5.5l-9 9" /></svg>
  </button>
</div>

<style>
  /* They sit where Windows puts them, above every sheet, and reach the corner. */
  .caption {
    position: fixed;
    top: 0;
    inset-inline-end: 0;
    z-index: 50;
    display: flex;
    height: 48px;
  }
  button {
    display: grid;
    width: 46px;
    height: 48px;
    place-items: center;
    color: var(--ink);
    transition: background 0.12s, color 0.12s;
  }
  button:hover {
    background: color-mix(in srgb, var(--sig-0) 24%, var(--facet-4));
    color: #fff;
  }
  .quit:hover {
    background: var(--danger-deep);
  }
  svg {
    width: 10px;
    height: 10px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1;
    overflow: visible;
  }
  .idle button:not(:hover) {
    color: var(--dim);
  }
</style>
