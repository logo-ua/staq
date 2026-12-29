<script lang="ts">
  import About from '../dash/About.svelte'
  import Sheet from '../dash/Sheet.svelte'
  import { emptyBin, erase, newFolder, sweepAgree } from '../lib/actions'
  import { bridge } from '../lib/bridge'
  import { bytes, day, objects } from '../lib/format'
  import { quote, T } from '../lib/i18n.svelte'
  import { app, type Sheet as Which } from '../lib/state.svelte'
  import PackSheet from './PackSheet.svelte'
  import SettingsSheet from './SettingsSheet.svelte'

  let { sheet }: { sheet: Which } = $props()
  const close = () => (app.sheet = null)
  let name = $state(T('new_folder'))
</script>

{#if sheet.kind === 'pack'}
  <PackSheet paths={sheet.paths} names={sheet.names} onclose={close} />
{:else if sheet.kind === 'erase'}
  {@const { rows, from } = sheet}
  <Sheet label={T('erase')} width={420} onclose={close}>
    <div class="body">
      <h1>{T(from === 'archive' ? 'erase_ask_in' : 'erase_ask')}</h1>
      <p>
        {rows.length === 1 ? quote(rows[0].item.name) : objects(rows.length)}. {T(from === 'archive' ? 'erase_in' : from === 'bin' ? 'erase_bin' : 'erase_disk')}
      </p>
      <footer>
        <button class="btn tall" data-autofocus onclick={close}>{T('cancel')}</button>
        <button
          class="btn tall danger"
          onclick={() => {
            void erase(rows, from)
            close()
          }}>{T('delete')}</button
        >
      </footer>
    </div>
  </Sheet>
{:else if sheet.kind === 'empty'}
  <Sheet label={T('empty_bin')} width={400} onclose={close}>
    <div class="body">
      <h1>{T('empty_ask')}</h1>
      <p>{T('empty_text')}</p>
      <footer>
        <button class="btn tall" data-autofocus onclick={close}>{T('cancel')}</button>
        <button
          class="btn tall danger"
          onclick={() => {
            void emptyBin()
            close()
          }}>{T('empty_do')}</button
        >
      </footer>
    </div>
  </Sheet>
{:else if sheet.kind === 'folder'}
  <Sheet label={T('new_folder')} width={380} onclose={close}>
    <form
      class="body"
      onsubmit={(e) => {
        e.preventDefault()
        if (!name.trim()) return
        void newFolder(name.trim())
        close()
      }}
    >
      <h1>{T('new_folder_in')}</h1>
      <input class="field" bind:value={name} data-autofocus onfocus={(e) => e.currentTarget.select()} dir="auto" aria-label={T('folder_name')} spellcheck="false" />
      <footer>
        <button type="button" class="btn tall" onclick={close}>{T('cancel')}</button>
        <button class="btn tall primary">{T('create')}</button>
      </footer>
    </form>
  </Sheet>
{:else if sheet.kind === 'closing'}
  <Sheet label={T('busy_ask')} width={400} onclose={close}>
    <div class="body">
      <h1>{T('busy_ask')}</h1>
      <p>{T('busy_text')}</p>
      <footer>
        <button class="btn tall" onclick={() => bridge.quit(true)}>{T('quit')}</button>
        <button class="btn tall primary" data-autofocus onclick={close}>{T('wait')}</button>
      </footer>
    </div>
  </Sheet>
{:else if sheet.kind === 'old'}
  {@const { list } = sheet}
  <Sheet label={T('sweep_ask')} width={480} onclose={close}>
    <!-- it comes by itself, so no button is under the keys -->
    <div class="body">
      <h1>{T('sweep_ask')}</h1>
      <p>{T('sweep_text', { n: objects(list.length), size: bytes(list.reduce((sum, o) => sum + o.size, 0)) })}</p>
      <ul class="scroll old">
        {#each list.slice(0, 300) as o (o.name)}<li><strong dir="auto">{o.name}</strong><span>{T('sweep_since', { size: bytes(o.size), date: day(o.since * 1000) })}</span></li>{/each}
        {#if list.length > 300}<li><span>{T('sweep_more', { n: objects(list.length - 300) })}</span></li>{/if}
      </ul>
      <footer>
        <button
          class="btn tall"
          onclick={() => {
            sweepAgree(false)
            close()
          }}>{T('sweep_later')}</button
        >
        <button
          class="btn tall primary"
          onclick={() => {
            sweepAgree(true)
            close()
          }}>{T('sweep_now')}</button
        >
      </footer>
    </div>
  </Sheet>
{:else if sheet.kind === 'details'}
  <Sheet label={sheet.title} width={480} onclose={close}>
    <div class="body">
      <h1>{sheet.title}</h1>
      <ul class="scroll">
        {#each sheet.lines as line, i (i)}<li><strong dir="auto">{line.name}</strong><span>{line.text}</span></li>{/each}
      </ul>
      <footer><button class="btn tall primary" data-autofocus onclick={close}>{T('got_it')}</button></footer>
    </div>
  </Sheet>
{:else if sheet.kind === 'settings'}
  <SettingsSheet onclose={close} />
{:else if sheet.kind === 'about'}
  <About version={app.version} note={T('thanks_7zip')} onclose={close} />
{/if}

<style>
  .body {
    padding: 26px 26px 24px;
  }
  h1 {
    font-size: 19px;
    font-weight: 500;
  }
  p {
    margin-top: 7px;
    color: var(--mute);
    overflow-wrap: anywhere;
  }
  .field {
    margin-top: 16px;
  }
  footer {
    display: flex;
    align-items: flex-end;
    gap: 10px;
    justify-content: flex-end;
    margin-top: 24px;
  }
  ul {
    max-height: 300px;
    margin-top: 12px;
  }
  li {
    display: grid;
    padding: 8px 0;
    background: var(--fading) bottom / 100% 1px no-repeat;
  }
  .old {
    max-height: 236px;
  }
  .old li {
    grid-template-columns: 1fr auto;
    gap: 16px;
    padding-inline-end: 10px;
    padding-block: 6px;
  }
  li strong {
    overflow: hidden;
    font-weight: 500;
    text-overflow: ellipsis;
  }
  .old strong {
    white-space: nowrap;
  }
  li span {
    color: var(--mute);
  }
</style>
