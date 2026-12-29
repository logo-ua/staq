<script lang="ts">
  import Segmented from '../dash/Segmented.svelte'
  import Select from '../dash/Select.svelte'
  import Sheet from '../dash/Sheet.svelte'
  import { measured, unit } from '../dash/speech.svelte'
  import Switch from '../dash/Switch.svelte'
  import { pack } from '../lib/actions'
  import { objects } from '../lib/format'
  import { quote, T } from '../lib/i18n.svelte'
  import { split } from '../lib/path'
  import { app, tab, title } from '../lib/state.svelte'
  import type { Level, PackKind } from '../lib/types'

  let { paths, names, onclose }: { paths: string[]; names: string[]; onclose: () => void } = $props()

  const plain = (text: string) => text.replace(/[\\/:*?"<>|]/g, '').trim()
  // one thing gives its name to the archive, several take it from the folder
  let name = $state(plain(names.length === 1 ? (/\.[^.\s]{1,5}$/.test(names[0]) ? split(names[0], false)[0] : names[0]) : title(tab().path)) || T('pack_name'))
  let kind = $state<PackKind>(app.settings.pack.kind)
  let level = $state<Level>(app.settings.pack.level)
  let locked = $state(false)
  let password = $state('')
  let hide = $state(true)
  let part = $state(0)

  const kinds: { value: PackKind; label: string }[] = [
    { value: 'zip', label: 'ZIP' },
    { value: 'rar', label: 'RAR' },
    { value: '7z', label: '7z' },
    { value: 'tar', label: 'TAR' },
    { value: 'tar.gz', label: 'TAR.GZ' },
    { value: 'tar.xz', label: 'TAR.XZ' },
  ]
  const levels = $derived<{ value: Level; label: string }[]>([
    { value: 'none', label: T('lv_none') },
    { value: 'fast', label: T('lv_fast') },
    { value: 'normal', label: T('lv_normal') },
    { value: 'best', label: T('lv_best') },
  ])
  const hints = $derived<Record<PackKind, string>>({
    zip: T('hint_zip'),
    rar: T('hint_rar'),
    '7z': T('hint_7z'),
    tar: T('hint_tar'),
    'tar.gz': T('hint_gz'),
    'tar.xz': T('hint_xz'),
  })
  const hides = (kind: PackKind) => kind === '7z' || kind === 'rar'
  const megabyte = 2 ** 20
  const parts = $derived([
    { value: 0, label: T('part_none') },
    { value: 10 * megabyte, label: T('part_each', { size: measured('10', unit(2)) }) },
    { value: 25 * megabyte, label: T('part_mail', { size: measured('25', unit(2)) }) },
    { value: 100 * megabyte, label: T('part_each', { size: measured('100', unit(2)) }) },
    { value: 700 * megabyte, label: T('part_each', { size: measured('700', unit(2)) }) },
    { value: 2000 * megabyte, label: T('part_each', { size: measured('2', unit(3)) }) },
    { value: 4000 * megabyte, label: T('part_fat', { size: measured('4', unit(3)) }) },
  ])

  const secret = $derived(kind === 'zip' || hides(kind))
  // old ZIP programs know no other letters
  const strange = $derived(locked && kind === 'zip' && /[^\x20-\x7e]/.test(password))
  const bad = $derived(!name.trim() || /[\\/:*?"<>|]/.test(name))
  const ok = $derived(!bad && !(secret && locked && (!password || strange)))

  function go(e: Event) {
    e.preventDefault()
    if (!ok) return
    // the sheet takes its contents with it, so it goes last
    void pack(paths, name.trim(), { kind, level: kind === 'tar' ? 'none' : level, password: secret && locked ? password : null, hide: hides(kind) && locked && hide, part: part || null })
    onclose()
  }
</script>

<Sheet label={T('pack')} width={500} {onclose}>
  <form onsubmit={go}>
    <h1>{T('pack_what', { what: names.length === 1 ? quote(names[0]) : objects(names.length) })}</h1>

    <label class="name" dir="ltr">
      <input class="field" bind:value={name} data-autofocus onfocus={(e) => e.currentTarget.select()} dir="auto" aria-label={T('archive_name')} spellcheck="false" />
      <span>.{kind}</span>
    </label>

    <Segmented label={T('format')} options={kinds} value={kind} onchange={(v) => (kind = v)} />
    <p class="hint">{hints[kind]}</p>

    {#if kind !== 'tar'}
      <div class="row">
        <Segmented label={T('compression')} options={levels} value={level} onchange={(v) => (level = v)} />
      </div>
    {/if}

    {#if secret}
      <div class="line"><span>{T('password')}</span><Switch on={locked} onchange={(v) => (locked = v)} label={T('protect')} /></div>
      {#if locked}
        <!-- svelte-ignore a11y_autofocus -->
        <input class="field" type="text" bind:value={password} autofocus placeholder={T('password_ph')} aria-label={T('password')} autocomplete="off" spellcheck="false" maxlength={kind === 'rar' ? 127 : null} />
        {#if strange}<p class="hint bad">{T('strange')}</p>{/if}
        {#if hides(kind)}
          <div class="line"><span>{T('hide_names')}</span><Switch on={hide} onchange={(v) => (hide = v)} label={T('hide_names')} /></div>
        {/if}
      {/if}
    {/if}

    <div class="line">
      <span>{T('split')}</span>
      <Select label={T('split_parts')} options={parts} value={part} onchange={(v) => (part = v)} />
    </div>

    <footer>
      <button type="button" class="btn tall" onclick={onclose}>{T('cancel')}</button>
      <button class="btn tall primary" disabled={!ok}>{T('pack')}</button>
    </footer>
  </form>
</Sheet>

<style>
  form {
    display: grid;
    gap: 11px;
    padding: 26px 26px 24px;
  }
  h1 {
    overflow: hidden;
    font-size: 19px;
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    position: relative;
    margin: 6px 0 4px;
  }
  .name .field {
    padding-right: 78px;
  }
  .name span {
    position: absolute;
    top: 8px;
    right: 14px;
    color: var(--mute);
  }
  .hint {
    color: var(--mute);
  }
  .bad {
    color: var(--danger);
  }
  .row {
    margin-top: 6px;
  }
  .row :global(.seg button),
  form > :global(.seg button) {
    padding: 0 6px;
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 36px;
  }
  footer {
    display: flex;
    gap: 10px;
    justify-content: flex-end;
    margin-top: 10px;
  }
</style>
