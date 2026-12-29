<script lang="ts">
  import { onMount, tick } from 'svelte'
  import {
    choose, chooseAll, chooseNone, copy, copyPath, listen, newFolder, obey, open, openChosen, paste, remove, startRename, takeBack, typeAhead,
  } from './lib/actions'
  import { bridge } from './lib/bridge'
  import { T } from './lib/i18n.svelte'
  import { defs } from './lib/glyphs'
  import { BIN } from './lib/path'
  import { ahead, app, back, begin, closeTab, fade, hush, isListed, looked, openTab, places, reload, reveal, setLook, stopSearch, tab, up } from './lib/state.svelte'
  import Console from './components/Console.svelte'
  import Files from './components/Files.svelte'
  import Header from './components/Header.svelte'
  import Notes from './components/Notes.svelte'
  import Questions from './components/Questions.svelte'
  import QuickLook from './components/QuickLook.svelte'
  import Sheets from './components/Sheets.svelte'
  import Sidebar from './components/Sidebar.svelte'
  import Tabs from './components/Tabs.svelte'
  import Work from './components/Work.svelte'
  import Caption from './dash/Caption.svelte'
  import Menu, { tidy, type Entry } from './dash/Menu.svelte'
  import { isRtl, withKeys } from './dash/speech.svelte'

  let menu = $state<{ entries: Entry[]; x: number; y: number; end: boolean; id: number } | null>(null)
  let list = $state<Files>()
  let menus = 0
  const aside = $derived(app.ready && (app.settings.pinned.length > 0 || places().some(isListed)))

  const showMenu = (entries: Entry[], x: number, y: number, end = false) => {
    menu = { entries: tidy(entries), x, y, end, id: ++menus }
  }

  onMount(async () => {
    listen()
    bridge.onWindow((w) => {
      if (w.maximized !== undefined) app.maximized = w.maximized
      if (w.focused !== undefined) {
        app.focused = w.focused
        fade()
        // things may have changed while nobody looked
        if (w.focused && app.ready) void reload()
      }
    })
    await begin(await bridge.boot(), (orders) => void obey(orders))
    // frames are not drawn while the window is hidden, so it is not waited for one
    await Promise.all([tick(), document.fonts.ready])
    bridge.painted()
  })

  // the program watches the folders that can be seen
  const watched = $derived.by(() => {
    const all = app.tabs.map((t) => (t.archive ? t.archive.file.replace(/[\\/][^\\/]*$/, '') : t.path)).filter((p) => p && p !== BIN)
    return [...new Set(all)].sort().join('\n')
  })
  $effect(() => {
    // work with a folder lets go of it, so afterwards it is taken again
    void app.ended
    bridge.watch(watched ? watched.split('\n') : [])
  })

  // a question that nobody has asked for waits until there is nothing else to do
  $effect(() => {
    if (!app.old || !app.focused || app.sheet || app.questions.length || app.renaming || app.drag || app.quick || app.typing || app.searching || menu) return
    app.sheet = { kind: 'old', list: app.old }
    app.old = null
  })

  /** The menu of the program itself. */
  const mainMenu = (x: number, y: number) =>
    showMenu(
      [
        { label: `${T('settings')}…`, keys: 'Ctrl+,', run: () => (app.sheet = { kind: 'settings' }) },
        { label: T('about'), run: () => (app.sheet = { kind: 'about' }) },
        { line: true },
        { label: T('quit'), keys: 'Ctrl+Q', run: () => bridge.quit(false) },
      ],
      x,
      y,
    )

  // ---------------------------------------------------------------- the keys

  function key(e: KeyboardEvent) {
    if (!app.ready || menu || app.sheet || app.questions.length) return
    if ((e.target as HTMLElement).closest('input, textarea, select')) return
    const t = tab()
    const { key, code, ctrlKey: ctrl, shiftKey: shift, altKey: alt } = e
    const rows = t.rows
    const done = () => e.preventDefault()

    if (ctrl && !alt) {
      // by the place on the keyboard, whatever language it is set to
      const act: Record<string, () => void> = {
        KeyA: chooseAll,
        KeyC: () => void (shift ? copyPath(t.chosen) : copy(t.chosen)),
        KeyX: () => void copy(t.chosen, true),
        KeyV: () => void paste(),
        KeyZ: takeBack,
        KeyF: () => t.path !== BIN && (app.searching = true),
        KeyL: () => t.path !== BIN && (app.typing = true),
        KeyT: () => openTab(t.path),
        KeyW: () => closeTab(app.active),
        KeyR: () => void reload(),
        KeyQ: () => bridge.quit(false),
        Comma: () => (app.sheet = { kind: 'settings' }),
        KeyH: () => {},
        Tab: () => (app.active = (app.active + (shift ? -1 : 1) + app.tabs.length) % app.tabs.length),
        Digit1: () => setLook({ view: 'list' }),
        Digit2: () => setLook({ view: 'grid' }),
        Enter: () => t.chosen.forEach((r) => void open(r, { tab: true })),
      }
      if (code === 'KeyN' && shift) {
        done()
        return void newFolder()
      }
      if (act[code]) {
        done()
        act[code]()
        return
      }
    }
    if (alt) {
      // the way the arrows on the buttons point
      if (key === 'ArrowLeft') return done(), isRtl() ? ahead() : back()
      if (key === 'ArrowRight') return done(), isRtl() ? back() : ahead()
      if (key === 'ArrowUp') return done(), up()
      if (key === 'Enter' && t.chosen.length === 1 && !t.archive) return done(), bridge.properties(t.chosen[0].path)
      return
    }

    if (key.startsWith('Arrow') || key.startsWith('Page') || key === 'Home' || key === 'End') {
      done()
      if (!rows.length) return
      const at = rows.findIndex((r) => r.key === t.focus)
      const step = list?.step(key) ?? 0
      const to = key === 'Home' ? 0 : key === 'End' ? rows.length - 1 : at < 0 ? 0 : step ? Math.max(0, Math.min(rows.length - 1, at + step)) : at
      // from the last full line down there may be nothing
      if (Math.abs(step) > 1 && !key.startsWith('Page') && (at + step < 0 || (at + step >= rows.length && Math.floor(at / Math.abs(step)) === Math.floor((rows.length - 1) / Math.abs(step))))) return
      choose(rows[to].key, { range: shift })
      reveal(t)
      return
    }

    switch (key) {
      case 'Enter':
        done()
        app.quick = false
        return openChosen()
      case ' ':
        done()
        if (app.quick) app.quick = false
        else if (t.focus && t.selected.has(t.focus)) app.quick = true
        return
      case 'Escape':
        if (app.quick) app.quick = false
        else if (app.toast) hush()
        else if (t.found) stopSearch()
        else if (app.cut.size) app.cut = new Set()
        else chooseNone()
        return
      case 'Backspace':
        return done(), up()
      case 'Delete':
        return done(), void remove(t.chosen, shift)
      case 'F2':
        return done(), startRename()
      case 'F5':
        return done(), void reload()
    }
    if (key.length === 1 && !ctrl) typeAhead(key)
  }

  // the buttons on the side of a mouse
  function side(e: MouseEvent) {
    if (e.button === 3) back()
    if (e.button === 4) ahead()
  }

  const quiet = (e: Event) => {
    if (!(e.target as HTMLElement).closest('input, pre')) e.preventDefault()
  }
</script>

<svelte:window onkeydown={key} onpointermove={looked} onmouseup={side} oncontextmenu={quiet} ondragstart={(e) => e.preventDefault()} />

<svg width="0" height="0" class="defs" aria-hidden="true">{@html defs}</svg>

{#if app.ready}
  <div class="window">
    {#if aside}<Sidebar onmenu={showMenu} onmain={mainMenu} />{/if}
    <main>
      <Header onmenu={showMenu} onmain={aside ? undefined : mainMenu} />
      {#if app.tabs.length > 1}<Tabs />{/if}
      <Files bind:this={list} onmenu={showMenu} />
      <Notes />
      <Work />
    </main>
    <Console />
  </div>

  {#if app.quick}<QuickLook />{/if}
  {#if app.questions.length}
    <Questions q={app.questions[0]} />
  {:else if app.sheet}
    <Sheets sheet={app.sheet} />
  {/if}
  {#if menu}
    {#key menu.id}
      <Menu entries={menu.entries} x={menu.x} y={menu.y} alignEnd={menu.end} onclose={() => (menu = null)} />
    {/key}
  {/if}
{/if}
<Caption focused={app.focused} maximized={app.maximized} closing={app.ready ? withKeys(T('min_keep'), 'Ctrl+W') : undefined} />

<style>
  .defs {
    position: absolute;
  }
  .window {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    grid-template-columns: auto minmax(0, 1fr);
    height: 100%;
    background: radial-gradient(110% 60% at 56% 106%, color-mix(in srgb, var(--facet-2) 66%, transparent), transparent 70%), var(--void);
  }
  main {
    position: relative;
    grid-column: 2;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
</style>
