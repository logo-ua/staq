<script lang="ts">
  import { withKeys } from '../dash/speech.svelte'
  import { T } from '../lib/i18n.svelte'
  import { app, closeTab, openTab, title } from '../lib/state.svelte'
  import Icon from './Icon.svelte'
</script>

<div class="tabs" role="tablist">
  {#each app.tabs as t, i (t.id)}
    <div class={['tab', i === app.active && 'on', app.drag?.target === t.path && i !== app.active && 'target']} data-drop={t.path}>
      <button
        class="name"
        role="tab"
        aria-selected={i === app.active}
        title={t.path}
        onpointerdown={(e) => e.button === 0 && (app.active = i)}
        onauxclick={(e) => e.button === 1 && closeTab(i)}><bdi>{title(t.path)}</bdi></button
      >
      <button class="x" aria-label={T('tab_close')} onclick={() => closeTab(i)}><Icon name="x" size={9} /></button>
    </div>
  {/each}
  <button class="round plus" aria-label={T('tab_new')} title={withKeys(T('tab_new'), 'Ctrl+T')} onclick={() => openTab(app.tabs[app.active].path)}><Icon name="plus" size={12} /></button>
</div>

<style>
  .tabs {
    display: flex;
    flex: none;
    gap: 2px;
    margin: 0 14px;
    background: var(--fading) bottom / 100% 1px no-repeat;
  }
  .tab {
    position: relative;
    display: flex;
    flex: 0 1 210px;
    align-items: center;
    min-width: 0;
    height: 32px;
    color: var(--mute);
  }
  .tab:hover {
    color: var(--ink);
  }
  /* the open one is lit from below */
  .tab.on {
    background: linear-gradient(0deg, color-mix(in srgb, var(--sig-0) 38%, transparent), transparent);
    color: var(--ink);
  }
  .tab.on::after {
    content: '';
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    background: var(--beam-hot);
    box-shadow: 0 0 12px var(--glow);
  }
  .tab.target {
    background: var(--wash);
    box-shadow: inset 0 -2px var(--sig-2);
  }
  .name {
    flex: 1;
    height: 100%;
    overflow: hidden;
    padding-inline: 14px 28px;
    text-align: start;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .x {
    position: absolute;
    inset-inline-end: 6px;
    display: grid;
    width: 20px;
    height: 20px;
    place-items: center;
    opacity: 0;
  }
  .tab:hover .x,
  .on .x {
    opacity: 1;
  }
  .x:hover {
    background: var(--fill-high);
  }
  .plus {
    width: 32px;
    height: 32px;
  }
</style>
