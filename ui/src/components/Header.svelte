<script lang="ts">
  import type { Entry } from '../dash/Menu.svelte'
  import MenuButton from '../dash/MenuButton.svelte'
  import { below } from '../dash/place'
  import { isRtl, withKeys } from '../dash/speech.svelte'
  import { placeMenu } from '../lib/actions'
  import { glyph } from '../lib/glyphs'
  import { T } from '../lib/i18n.svelte'
  import { hasInside } from '../lib/kinds'
  import { BIN } from '../lib/path'
  import { ahead, app, back, crumbs, go, openTab, seek, setLook, stopSearch, tab, title } from '../lib/state.svelte'
  import { grab } from '../lib/window'
  import Icon from './Icon.svelte'

  let {
    onmenu,
    onmain,
  }: { onmenu: (entries: Entry[], x: number, y: number, end?: boolean) => void; /** Its button is here when there is no sidebar. */ onmain?: (x: number, y: number) => void } = $props()

  const t = $derived(tab())
  const way = $derived(crumbs(t.path))
  let outer = $state(0)
  let inner = $state(0)
  let field = $state<HTMLInputElement>()
  let search = $state<HTMLInputElement>()
  let address = $state('')

  $effect(() => {
    if (app.typing) {
      address = t.path
      queueMicrotask(() => field?.select())
    }
  })
  $effect(() => {
    if (app.searching) search?.focus()
  })

  async function leave(e: KeyboardEvent) {
    e.stopPropagation()
    if (e.key === 'Escape') app.typing = false
    if (e.key !== 'Enter') return
    const to = address.trim().replace(/^"|"$/g, '')
    if (!to || (await go(to))) app.typing = false
  }

  async function more(e: MouseEvent) {
    const place = below(e.currentTarget)
    onmenu(await placeMenu(), ...place, true)
  }

  function press(e: MouseEvent, path: string, last: boolean) {
    if (e.button === 1 || e.ctrlKey) openTab(path)
    else if (!last) void go(path)
    else if (path !== BIN) app.typing = true
  }
</script>

<header role="presentation" onmousedown={grab}>
  {#if onmain}<MenuButton onopen={onmain} />{/if}
  <button class="round way-back" aria-label={T('back')} title={withKeys(T('back'), isRtl() ? 'Alt+→' : 'Alt+←')} disabled={!t.back.length} onclick={() => back()}><Icon name="back" size={15} /></button>
  <button class="round way-back" aria-label={T('ahead')} title={withKeys(T('ahead'), isRtl() ? 'Alt+←' : 'Alt+→')} disabled={!t.ahead.length} onclick={() => ahead()}><Icon name="ahead" size={15} /></button>

  {#if app.typing}
    <input class="field address" bind:this={field} bind:value={address} dir="ltr" aria-label={T('path_to')} spellcheck="false" onkeydown={leave} onblur={() => (app.typing = false)} />
  {:else}
    <div class={['crumbs', inner > outer && 'cut']} bind:clientWidth={outer}>
      <div class="way" bind:offsetWidth={inner}>
        {#each way as c, i (c.path)}
          {@const last = i === way.length - 1}
          {#if i}<span class="then"></span>{/if}
          <button
            class={['crumb', last && 'last', app.drag?.target === c.path && !last && 'target']}
            data-drop={c.path}
            title={last ? withKeys(T('path_change'), 'Ctrl+L') : c.path}
            onclick={(e) => press(e, c.path, last)}
            onauxclick={(e) => e.button === 1 && press(e, c.path, last)}
          >
            {#if hasInside({ name: c.name, dir: false }) && t.archive}<svg class="box" viewBox="3 3 42 42" width="17" height="17">{@html glyph('archive', '', 24)}</svg>{/if}<bdi>{c.name}</bdi>
          </button>
        {/each}
      </div>
    </div>
  {/if}

  <div class="tools">
    {#if app.searching}
      <label class="search">
        <Icon name="search" size={13} />
        <input
          bind:this={search}
          value={t.query}
          oninput={(e) => seek(e.currentTarget.value)}
          placeholder={T('search_in', { where: title(t.path) })}
          aria-label={T('search')}
          spellcheck="false"
          onkeydown={(e) => {
            if (e.key === 'Escape') {
              e.stopPropagation()
              stopSearch()
            } else if (e.key === 'ArrowDown' || e.key === 'Enter') {
              e.currentTarget.blur()
            } else {
              e.stopPropagation()
            }
          }}
          onblur={() => !t.query && (app.searching = false)}
        />
        <button aria-label={T('search_end')} onclick={() => stopSearch()}><Icon name="x" size={10} /></button>
      </label>
    {:else if t.path !== BIN}
      <button class="round" aria-label={T('search')} title={withKeys(T('search'), 'Ctrl+F')} onclick={() => (app.searching = true)}><Icon name="search" size={16} /></button>
    {/if}
    {#if t.look.view === 'list'}
      <button class="round" aria-label={T('as_tiles')} title={withKeys(T('as_tiles'), 'Ctrl+2')} onclick={() => setLook({ view: 'grid' })}><Icon name="grid" size={17} /></button>
    {:else}
      <button class="round" aria-label={T('as_list')} title={withKeys(T('as_list'), 'Ctrl+1')} onclick={() => setLook({ view: 'list' })}><Icon name="rows" size={17} /></button>
    {/if}
    <button class="round" aria-label={T('more')} title={T('more')} onclick={more}><Icon name="dots" size={20} /></button>
  </div>
</header>

<style>
  header {
    display: flex;
    flex: none;
    align-items: center;
    height: 48px;
    /* the window buttons take the corner */
    padding-block: 0;
    padding-inline: 10px 144px;
  }
  .way-back :global(.icon) {
    transform: scaleX(var(--way));
  }
  .round:disabled {
    opacity: 0.34;
    background: none;
    color: var(--mute);
  }
  .crumbs {
    display: flex;
    flex: 1;
    justify-content: flex-end;
    min-width: 0;
    margin-inline: 8px 10px;
    overflow: hidden;
  }
  /* the end of a long way matters more than its beginning */
  .cut {
    mask-image: linear-gradient(var(--flow), transparent, #000 40px);
  }
  .way {
    display: flex;
    flex: none;
    align-items: center;
    margin-inline-end: auto;
  }
  .crumb {
    display: flex;
    align-items: center;
    gap: 7px;
    max-width: 260px;
    height: 30px;
    padding: 0 9px;
    white-space: nowrap;
    color: var(--mute);
    transition: color 0.15s;
  }
  .crumb:hover {
    color: var(--ink);
  }
  .crumb.last {
    max-width: 380px;
    font-size: 16px;
    font-weight: 500;
    color: var(--ink);
  }
  .crumb.target {
    background: var(--wash);
    box-shadow: inset 0 -2px var(--sig-2);
    color: var(--ink);
  }
  .box {
    flex: none;
  }
  /* parts of the way are cut from each other */
  .then {
    width: 1px;
    height: 15px;
    flex: none;
    margin: 0 3px;
    background: var(--major);
    opacity: 0.55;
    transform: skewX(-24deg);
  }
  .address {
    flex: 1;
    height: 32px;
    margin-inline: 10px 12px;
  }
  .tools {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    margin-inline-start: auto;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 256px;
    height: 32px;
    margin-inline-end: 8px;
    border-bottom: 1px solid var(--line-solid);
    color: var(--mute);
  }
  .search:focus-within {
    border-bottom-color: var(--sig-2);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: 0;
    padding: 0;
    background: none;
    color: var(--ink);
    text-overflow: ellipsis;
    user-select: text;
  }
  .search input::placeholder {
    color: var(--dim);
  }
  .search input:focus {
    outline: none;
  }
  .search button {
    display: grid;
    width: 20px;
    height: 20px;
    place-items: center;
  }
  .search button:hover {
    color: var(--ink);
  }
  @media (max-width: 860px) {
    .search {
      width: 180px;
    }
  }
</style>
