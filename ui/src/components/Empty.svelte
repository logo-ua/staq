<script lang="ts">
  import Horizon from '../dash/Horizon.svelte'
  import { T } from '../lib/i18n.svelte'
  import { BIN } from '../lib/path'
  import { reason, tab } from '../lib/state.svelte'

  const t = $derived(tab())
  const [head, text] = $derived.by(() => {
    if (t.trouble) return [T('no_way'), T('because', { why: reason(t.trouble) })]
    if (t.found) return t.seeking ? [T('seeking'), ''] : [T('nothing'), T('nothing_hint')]
    if (t.path === BIN) return [T('bin_empty'), '']
    if (!t.path) return ['', '']
    if (t.archive) return [T('archive_empty'), '']
    return [T('here_empty'), T('here_hint')]
  })
</script>

<div class="empty">
  <h1>{head}</h1>
  {#if text}<p>{text}</p>{/if}
  <div class="road"><Horizon /></div>
</div>

<style>
  .empty {
    position: relative;
    display: grid;
    height: 100%;
    padding-bottom: 14%;
    place-content: center;
    justify-items: center;
    text-align: center;
  }
  .road {
    position: absolute;
    inset: 62% 0 0;
  }
  h1 {
    font-size: 25px;
    font-weight: 400;
  }
  p {
    margin-top: 7px;
    font-size: 14.5px;
    color: var(--mute);
  }
</style>
