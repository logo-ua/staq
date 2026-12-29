<script lang="ts">
  import { bridge } from '../lib/bridge'
  import { glyph } from '../lib/glyphs'
  import { T } from '../lib/i18n.svelte'
  import { hasIcon, hasPicture, isWebImage, kindOf } from '../lib/kinds'
  import { BIN, ext } from '../lib/path'
  import { tab } from '../lib/state.svelte'
  import type { Item } from '../lib/types'
  import Icon from './Icon.svelte'

  let { item, path, size }: { item: Item; path: string; size: number } = $props()

  const kind = $derived(kindOf(item))
  const inside = $derived(!!tab().archive)
  const dots = $derived(Math.ceil((size * devicePixelRatio) / 16) * 16)
  const source = $derived.by(() => {
    if (item.dir || item.cloud || tab().path === BIN) return ''
    // what is in an archive nobody but us can see
    if (inside) return isWebImage(item.name) && !item.locked && (item.size ?? 0) < 12 << 20 ? bridge.url(path, item) : ''
    if (hasPicture(item)) return bridge.thumb(path, dots, { time: item.time })
    if (hasIcon(item)) return bridge.thumb(path, dots, { icon: true, time: item.time })
    return ''
  })
  const framed = $derived(hasPicture(item))

  let seen = $state('')
</script>

<span class="face" style:width="{size}px" style:height="{size}px">
  {#if !source || seen !== source}
    <svg viewBox="0 0 48 48" width={size} height={size} aria-hidden="true">{@html glyph(kind, ext(item.name), size)}</svg>
  {/if}
  {#if source}
    <img src={source} alt="" decoding="async" draggable="false" class={[framed && 'framed', seen === source && 'seen']} onload={() => (seen = source)} onerror={() => (seen = '')} />
  {/if}
  {#if item.locked && !item.dir}
    <span class="badge" title={T('locked')}><Icon name="lock" size={size < 40 ? 8 : 11} /></span>
  {:else if item.cloud}
    <span class="badge" title={T('cloud')}><Icon name="cloud" size={size < 40 ? 9 : 12} /></span>
  {/if}
</span>

<style>
  .face {
    position: relative;
    display: grid;
    flex: none;
    place-items: center;
  }
  svg,
  img {
    grid-area: 1 / 1;
  }
  img {
    max-width: 100%;
    max-height: 100%;
    opacity: 0;
  }
  img.seen {
    opacity: 1;
  }
  .framed {
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--major) 55%, transparent);
  }
  @supports (corner-shape: bevel) {
    .framed {
      corner-shape: bevel;
      border-radius: clamp(3px, 9%, 9px);
    }
  }
  .badge {
    position: absolute;
    inset-inline-end: -4px;
    bottom: -3px;
    display: grid;
    padding: 3px;
    background: var(--void);
    box-shadow: 0 0 0 1px var(--line-solid);
    color: var(--sig-3);
  }
</style>
