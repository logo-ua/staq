<script lang="ts">
  import { cubicOut } from 'svelte/easing'
  import { calm } from '../dash/motion'
  import { locale } from '../dash/speech.svelte'
  import { open } from '../lib/actions'
  import { bridge } from '../lib/bridge'
  import { bytes, files, fullDate } from '../lib/format'
  import { glyph } from '../lib/glyphs'
  import { T } from '../lib/i18n.svelte'
  import { describe, isWebImage, kindOf } from '../lib/kinds'
  import { BIN, ext } from '../lib/path'
  import { app, tab } from '../lib/state.svelte'
  import Face from './Face.svelte'
  import Icon from './Icon.svelte'

  const t = $derived(tab())
  const row = $derived(t.rows.find((r) => r.key === t.focus) ?? t.chosen[0])
  const item = $derived(row?.item)
  const kind = $derived(item ? kindOf(item) : 'other')
  const path = $derived(row?.path ?? '')

  type Show = 'image' | 'video' | 'audio' | 'pdf' | 'text' | 'font' | 'plain'
  let show = $state<Show>('plain')
  let text = $state.raw<{ text: string; more: boolean } | null>(null)
  let ready = $state(false)
  let size = $state<{ w: number; h: number } | null>(null)
  let measured = $state<[number, number] | null>(null)
  let ask = 2_000_000

  $effect(() => {
    if (!item) return void (app.quick = false)
    const [what, now] = [item, path]
    let over = false
    const id = ++ask
    text = null
    size = null
    measured = null
    ready = false
    const readable = !what.locked && t.path !== BIN && !what.cloud
    if (!readable || what.dir || kind === 'archive') show = 'plain'
    else if (kind === 'image' && (isWebImage(what.name) || !t.archive)) show = 'image'
    else if (kind === 'video' || kind === 'audio' || kind === 'pdf' || kind === 'font') show = kind
    else if (kind === 'app' || kind === 'image') show = 'plain'
    else {
      show = 'plain'
      void bridge.lookText(now).then((r) => {
        if (over || !r) return
        text = r
        show = 'text'
      })
    }
    if (what.dir && !t.archive && t.path !== BIN) void bridge.measure([now], id).then((m) => !over && (measured = m))
    return () => {
      over = true
      bridge.stop(id)
    }
  })

  const address = $derived(bridge.url(path, item))
  const picture = $derived(isWebImage(item?.name ?? '') ? address : bridge.thumb(path, 1600, { time: item?.time }))

  // pictures and films get a frame of their own shape
  let room = $state({ w: innerWidth, h: innerHeight })
  const frame = $derived.by(() => {
    const [mw, mh] = [Math.min(1100, room.w - 72), room.h - 96]
    if (show === 'text' || show === 'pdf') return { w: Math.min(820, mw), h: Math.min(860, mh) }
    if (show === 'font') return { w: Math.min(720, mw), h: Math.min(460, mh) }
    if ((show === 'image' || show === 'video') && size) {
      const k = Math.min(1, mw / size.w, (mh - 52) / size.h)
      return { w: Math.max(420, Math.round(size.w * k)), h: Math.max(240, Math.round(size.h * k)) + 52 }
    }
    if (show === 'image' || show === 'video') return { w: Math.min(720, mw), h: Math.min(520, mh) }
    return { w: 440, h: show === 'audio' ? 356 : 330 }
  })

  let family = $state('')
  $effect(() => {
    if (show !== 'font') return
    const name = `look-${++ask}`
    const face = new FontFace(name, `url("${address}")`)
    let over = false
    void face.load().then(
      () => {
        if (over) return
        document.fonts.add(face)
        family = name
      },
      () => !over && (show = 'plain'),
    )
    return () => {
      over = true
      document.fonts.delete(face)
      family = ''
    }
  })

  const facts = $derived.by(() => {
    if (!item) return []
    const all = [describe(item)]
    if (measured) all.push(`${files(measured[1])}, ${bytes(measured[0])}`)
    else if (item.size !== null && (!item.dir || t.archive)) all.push(bytes(item.size))
    return all
  })
  const code = $derived(kind === 'code')
  /** English has it in the line above already. */
  const latin = $derived(locale.code === 'en' ? '' : 'ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz ')

  const rise = (_: Element, { duration = 230 } = {}) => ({
    duration: calm() ? 0 : duration,
    easing: cubicOut,
    css: (k: number) => `opacity:${k}; transform: scale(${0.95 + 0.05 * k})`,
  })
</script>

<svelte:window onresize={() => (room = { w: innerWidth, h: innerHeight })} />

{#if item}
  <div class="layer" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && (app.quick = false)} in:rise={{ duration: 120 }}>
    <div class="look plate" role="dialog" aria-label={item.name} style:width="{frame.w}px" style:height="{frame.h}px" in:rise out:rise={{ duration: 120 }}>
      <header>
        <h1 dir="auto">{item.name}</h1>
        {#if show !== 'plain'}<span class="fact num">{facts.at(-1)}</span>{/if}
        {#if t.path !== BIN}
          <button
            class="btn"
            onclick={() => {
              app.quick = false
              void open(row!)
            }}>{T('open')}</button
          >
        {/if}
        <button class="round" aria-label={T('close')} onclick={() => (app.quick = false)}><Icon name="x" size={12} /></button>
      </header>

      {#if show === 'image'}
        <div class="stage">
          {#key picture}
            <img
              src={picture}
              alt=""
              draggable="false"
              class={[ready && 'ready']}
              onload={(e) => {
                const it = e.currentTarget as HTMLImageElement
                size = { w: it.naturalWidth, h: it.naturalHeight }
                ready = true
              }}
              onerror={() => (show = 'plain')}
            />
          {/key}
        </div>
      {:else if show === 'video'}
        <!-- svelte-ignore a11y_media_has_caption -->
        <video
          src={address}
          controls
          autoplay
          onloadedmetadata={(e) => (size = { w: e.currentTarget.videoWidth || 640, h: e.currentTarget.videoHeight || 360 })}
          onerror={() => (show = 'plain')}
        ></video>
      {:else if show === 'pdf'}
        {#await import('./Pdf.svelte') then { default: Pdf }}
          <Pdf url={address} onfail={() => (show = 'plain')} />
        {/await}
      {:else if show === 'text' && text}
        <pre class={['scroll', code && 'code']} dir={code ? 'ltr' : 'auto'}>{text.text}{#if text.more}<em>
{T('text_more')}</em>{/if}</pre>
      {:else if show === 'font'}
        <div class="letters" style:font-family="'{family}'">
          <p class="huge" dir="auto">{T('font_short')}</p>
          <p class="big" dir="auto">{T('font_line')}</p>
          <p dir="auto">{T('font_all')}</p>
          <p dir="ltr">{latin}0123456789 .,:;!?«»—</p>
        </div>
      {:else}
        <div class="card">
          {#if item.dir || kind === 'archive' || t.path === BIN}
            <svg viewBox="0 0 48 48" width="128" height="128" aria-hidden="true">{@html glyph(kind, ext(item.name), 128)}</svg>
          {:else}
            <Face {item} {path} size={128} />
          {/if}
          <p class="facts">{facts.join(', ')}</p>
          {#if item.time !== null}<p class="when">{fullDate(item.time)}</p>{/if}
          {#if show === 'audio'}
            <audio src={address} controls autoplay onerror={() => (show = 'plain')}></audio>
          {/if}
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  .layer {
    position: fixed;
    inset: 0;
    z-index: 30;
    display: grid;
    padding-top: 24px;
    background: color-mix(in srgb, var(--void) 62%, transparent);
    place-items: center;
  }
  .look {
    position: relative;
    display: flex;
    flex-direction: column;
    max-width: calc(100% - 48px);
    max-height: calc(100% - 56px);
    overflow: hidden;
    transition: width 0.24s var(--spring), height 0.24s var(--spring);
  }
  @supports (corner-shape: bevel) {
    .look {
      corner-shape: bevel;
      border-start-start-radius: 20px;
      border-end-end-radius: 20px;
    }
  }
  header {
    display: flex;
    flex: none;
    align-items: center;
    gap: 12px;
    height: 52px;
    padding-inline: 24px 10px;
  }
  h1 {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    font-size: 15px;
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .fact {
    font-size: 13px;
    color: var(--mute);
    white-space: nowrap;
  }
  .stage {
    display: grid;
    flex: 1;
    min-height: 0;
    background: var(--void);
    place-items: center;
  }
  img,
  video {
    width: 100%;
    height: 100%;
    min-height: 0;
    object-fit: contain;
  }
  img {
    object-fit: scale-down;
    opacity: 0;
    transition: opacity 0.15s;
  }
  img.ready {
    opacity: 1;
  }
  video {
    flex: 1;
    background: #000;
    outline: none;
  }
  pre {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 6px 24px 28px;
    font: inherit;
    font-size: 14.5px;
    line-height: 1.55;
    user-select: text;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    tab-size: 4;
  }
  .code {
    font-family: 'Cascadia Mono', Consolas, ui-monospace, monospace;
    font-size: 12.5px;
    letter-spacing: 0;
  }
  em {
    display: block;
    margin-top: 12px;
    font-style: normal;
    color: var(--mute);
  }
  .card {
    display: grid;
    flex: 1;
    align-content: center;
    padding-bottom: 26px;
    justify-items: center;
    text-align: center;
  }
  .facts {
    margin-top: 14px;
    font-size: 15px;
  }
  .when {
    color: var(--mute);
  }
  audio {
    width: 340px;
    height: 40px;
    margin-top: 14px;
  }
  .letters {
    flex: 1;
    padding: 4px 30px;
    overflow: hidden;
    font-size: 17px;
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .letters p {
    margin-bottom: 14px;
  }
  .huge {
    font-size: 84px;
    line-height: 1.15;
  }
  .big {
    font-size: 27px;
    line-height: 1.3;
  }
</style>
