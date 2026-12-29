<script lang="ts">
  import Select from '../dash/Select.svelte'
  import Sheet from '../dash/Sheet.svelte'
  import SheetHead from '../dash/SheetHead.svelte'
  import { languages } from '../dash/speech.svelte'
  import Switch from '../dash/Switch.svelte'
  import { bridge } from '../lib/bridge'
  import { T } from '../lib/i18n.svelte'
  import { app, arrangeSide, enlist, isListed, places, save, title } from '../lib/state.svelte'

  let { onclose }: { onclose: () => void } = $props()
  const s = $derived(app.settings)
</script>

{#snippet flag(key: 'hidden' | 'last' | 'sweep', label: string, hint: string)}
  <div class="set">
    <span class="label"><span>{label}</span><small>{hint}</small></span>
    <Switch {label} on={s[key]} onchange={(v) => save({ [key]: v })} />
  </div>
{/snippet}

<Sheet label={T('settings')} width={520} {onclose}>
  <SheetHead title={T('settings')} {onclose} />
  <div class="body scroll">
    <div class="set">
      <span class="label">{T('language')}</span>
      <Select label={T('language')} options={languages} value={s.language} onchange={(language) => save({ language })} />
    </div>
    {@render flag('hidden', T('s_hidden'), T('s_hidden_hint'))}
    {@render flag('last', T('s_last'), T('s_last_hint'))}
    {@render flag('sweep', T('s_sweep'), T('s_sweep_hint'))}
    <div class="set">
      <span class="label"><span>{T('s_double')}</span><small>{T('s_double_hint')}</small></span>
      <button class="btn" onclick={() => void bridge.defaultApps()}>{T('choose_dots')}</button>
    </div>
    <h3 class="group">{T('s_side')}</h3>
    <div class="side">
      <small>{T('s_side_hint')}</small>
      <div class="chips" role="group" aria-label={T('s_side')}>
        {#each places() as p (p.key)}
          <button class="chip" aria-pressed={isListed(p)} onclick={() => enlist(p.key, !isListed(p))}><bdi>{title(p.path)}</bdi></button>
        {/each}
      </div>
      {#if s.order.length}<button class="link" onclick={() => arrangeSide([])}>{T('s_usual')}</button>{/if}
    </div>
  </div>
</Sheet>

<style>
  .body {
    padding-block: 4px 22px;
    padding-inline: 14px 4px;
  }
  .side {
    display: grid;
    padding: 0 14px;
  }
  small {
    font-size: 13px;
    color: var(--mute);
  }
  .link {
    justify-self: start;
    margin-top: 12px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
    margin-top: 11px;
  }
  .chip {
    height: 30px;
    max-width: 100%;
    padding: 0 13px;
    overflow: hidden;
    border: 1px solid var(--line-solid);
    color: var(--dim);
    text-overflow: ellipsis;
    white-space: nowrap;
    transition: background 0.15s, color 0.15s, border-color 0.15s;
  }
  @supports (corner-shape: bevel) {
    .chip {
      corner-shape: bevel;
      border-start-start-radius: 8px;
      border-end-end-radius: 8px;
    }
  }
  .chip:hover {
    border-color: var(--major);
  }
  .chip[aria-pressed='true'] {
    border-color: var(--sig-1);
    background: linear-gradient(0deg, color-mix(in srgb, var(--sig-0) 44%, transparent), color-mix(in srgb, var(--sig-0) 12%, transparent));
    color: var(--ink);
  }
</style>
