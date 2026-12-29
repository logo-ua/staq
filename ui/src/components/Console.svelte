<script lang="ts">
  import { askPack, remove, restore, takeOut, unpack } from '../lib/actions'
  import { bridge } from '../lib/bridge'
  import { bytes, files, num, objects } from '../lib/format'
  import { T } from '../lib/i18n.svelte'
  import { describe, kindOf } from '../lib/kinds'
  import { BIN } from '../lib/path'
  import { app, driveName, freeSpace, tab, title } from '../lib/state.svelte'
  import Bar from '../dash/Bar.svelte'
  import { withKeys } from '../dash/speech.svelte'
  import Icon from './Icon.svelte'

  const t = $derived(tab())
  const chosen = $derived(t.chosen)

  // ---------------------------------------------------------------- what is chosen

  let measured = $state<{ of: string; bytes: number; files: number } | null>(null)
  let ask = 1_000_000
  const folders = $derived(t.path === BIN || t.archive ? [] : chosen.filter((r) => r.item.dir).map((r) => r.path))
  const of = $derived(folders.join('|'))

  $effect(() => {
    const [now, list] = [of, folders]
    if (!now) return
    const id = ++ask
    // not for everything the arrows run over
    const wait = setTimeout(async () => {
      const m = await bridge.measure(list, id).catch(() => null)
      if (m && now === of) measured = { of: now, bytes: m[0], files: m[1] }
    }, 220)
    return () => {
      clearTimeout(wait)
      bridge.stop(id)
    }
  })

  const summary = $derived.by(() => {
    const plain = chosen.filter((r) => !folders.length || !r.item.dir).reduce((n, r) => n + (r.item.size ?? 0), 0)
    const known = !of || measured?.of === of
    const size = plain + (of && known ? measured!.bytes : 0)
    const what = chosen.length > 1 ? objects(chosen.length) : chosen[0]?.item.dir && of ? '' : chosen[0] ? describe(chosen[0].item) : ''
    const inside = of && known ? files(measured!.files) : ''
    return [what || inside || T('k_folder'), known ? bytes(size) : size ? T('over', { size: bytes(size) }) : ''].filter(Boolean)
  })
  const archives = $derived(chosen.length > 0 && chosen.every((r) => kindOf(r.item) === 'archive'))

  // ---------------------------------------------------------------- the disk we are on

  const disk = $derived.by(() => {
    const path = t.archive?.file ?? t.path
    const found = path && path !== BIN ? freeSpace(path) : null
    return found?.total ? found : null
  })
  const used = $derived(disk ? 1 - disk.free / disk.total : 0)

  // ---------------------------------------------------------------- dragging

  const drag = $derived.by(() => {
    const d = app.drag
    if (!d?.target || d.effect === 'none') return null
    return d.target === BIN ? T('drop_bin') : T(d.effect === 'copy' ? 'drop_copy' : 'drop_move', { to: title(d.target) })
  })
</script>

<footer class="console">
  <div class="base">
    <div class="what">
      {#if drag}
        <span class="text lit">{drag}</span>
      {:else if chosen.length}
        <span class="text num">{#each summary as part, i (i)}{#if i}<i></i>{/if}<span>{part}</span>{/each}</span>
      {:else if t.found}
        <span class="text num">{t.seeking ? T('seeking_n', { n: num(t.found.length) }) : t.found.length ? T('found_n', { n: num(t.found.length) }) : T('found_none')}</span>
      {:else if t.archive}
        <span class="text num"><span>{t.archive.hurt ? T('hurt') : files(t.archive.files)}</span><i></i><span>{bytes(t.archive.size)}</span></span>
      {:else if t.path === BIN && t.items.length}
        <span class="text num"><span>{objects(t.items.length)}</span><i></i><span>{bytes(app.bin[1])}</span></span>
      {:else if t.items.length}
        <span class="text num quiet">{objects(t.rows.length)}</span>
      {/if}
    </div>

    {#if disk}
      <div class="disk num" title={T('free_of', { free: bytes(disk.free), total: bytes(disk.total) })}>
        <p><span dir="auto">{driveName(disk)}</span><b dir="ltr">{Math.round(used * 100)}%</b></p>
        <Bar part={used} tone={used > 0.93 ? 'full' : undefined} />
      </div>
    {/if}

    <div class="do">
      {#if drag}
        <!-- the hand is busy -->
      {:else if chosen.length}
        {#if !t.archive || t.archive.can_change}
          <button class="round" aria-label={T('delete')} title={withKeys(T('delete'), 'Del')} onclick={() => void remove(chosen)}><Icon name="bin" size={17} /></button>
        {/if}
        {#if t.path === BIN}
          <button class="btn primary" onclick={() => void restore(chosen)}>{T('restore_it')}</button>
        {:else if t.archive}
          <button class="btn primary" onclick={() => void takeOut(chosen)}>{T('take_out')}</button>
        {:else if archives}
          <button class="btn primary" onclick={() => void unpack(chosen.map((r) => r.path))}>{T('unpack')}</button>
        {:else}
          <button class="btn primary" onclick={() => askPack(chosen)}>{T('pack_dots')}</button>
        {/if}
      {:else if t.archive}
        <button class="btn primary" onclick={() => void unpack([t.path])}>{T(t.path === t.archive.file ? 'unpack_all' : 'unpack_folder')}</button>
      {:else if t.path === BIN && t.items.length}
        <button class="btn" onclick={() => (app.sheet = { kind: 'empty' })}>{T('empty_dots')}</button>
      {/if}
    </div>
  </div>
</footer>

<style>
  footer {
    z-index: 11;
    grid-column: 1 / -1;
  }
  .base {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 220px) minmax(0, 1fr);
    align-items: center;
    gap: 28px;
    height: 56px;
    padding-inline: 22px 16px;
  }
  .text {
    display: flex;
    align-items: center;
    min-width: 0;
    overflow: hidden;
    padding: 2px 0;
    font-size: 14.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .quiet {
    font-size: 13px;
    color: var(--mute);
  }
  .lit {
    color: var(--sig-3);
  }
  .text i {
    width: 1px;
    height: 15px;
    flex: none;
    margin: 0 14px;
    background: var(--major);
    opacity: 0.6;
    transform: skewX(-18deg);
  }
  .disk {
    grid-column: 2;
  }
  .disk p {
    display: flex;
    gap: 12px;
    justify-content: space-between;
    margin-bottom: 6px;
    font-size: 13px;
    line-height: 1.2;
    white-space: nowrap;
    color: var(--mute);
  }
  .disk span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .disk b {
    font-weight: 500;
    color: var(--ink);
  }
  .do {
    display: flex;
    grid-column: 3;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }

  @media (max-width: 860px) {
    .base {
      grid-template-columns: minmax(0, 1fr) minmax(0, 150px) auto;
      gap: 20px;
    }
  }
</style>
