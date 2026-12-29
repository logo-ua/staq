<script lang="ts">
  // Everything that is under way, below the list it is happening to.
  import { untrack } from 'svelte'
  import { cubicOut } from 'svelte/easing'
  import { label } from '../lib/actions'
  import { bridge } from '../lib/bridge'
  import { bytes, duration, num } from '../lib/format'
  import { T } from '../lib/i18n.svelte'
  import { app } from '../lib/state.svelte'
  import type { Job } from '../lib/types'
  import Bar from '../dash/Bar.svelte'
  import { calm } from '../dash/motion'
  import Icon from './Icon.svelte'

  /** Short work does not flash by. */
  let seen = $state.raw<Record<number, { since: number; samples: [number, number][] }>>({})
  $effect(() => {
    const jobs = app.jobs
    const now = performance.now()
    const before = untrack(() => seen)
    const next: typeof seen = {}
    for (const j of jobs) {
      const old = before[j.id] ?? { since: now, samples: [] }
      const samples = [...old.samples, [now, j.done] as [number, number]].filter(([when]) => now - when < 4000)
      next[j.id] = { since: old.since, samples }
    }
    seen = next
  })
  const busy = $derived(app.jobs.filter((j) => seen[j.id] && (seen[j.id].samples.at(-1)?.[0] ?? 0) - seen[j.id].since > 400 && !j.asking))

  function left(j: Job): string {
    const s = seen[j.id]?.samples ?? []
    if (s.length < 6 || !j.total) return ''
    const speed = (s.at(-1)![1] - s[0][1]) / ((s.at(-1)![0] - s[0][0]) / 1000)
    return speed > 0 ? duration((j.total - j.done) / speed) : ''
  }
  function count(j: Job): string {
    if (j.kind === 'pack' || j.of < 2) return j.total > 1 ? T('of', { done: bytes(j.done), total: bytes(j.total) }) : ''
    const n = T('of', { done: num(Math.min(j.files, j.of)), total: num(j.of) })
    return j.total > 1 ? `${n}, ${bytes(j.done)}` : n
  }
  const part = (j: Job) => (j.total > 1 ? j.done / j.total : j.of > 1 ? j.files / j.of : null)

  const grow = (node: Element, { duration = 240 } = {}) => {
    const h = (node as HTMLElement).offsetHeight
    return { duration: calm() ? 0 : duration, easing: cubicOut, css: (k: number) => `height:${h * k}px; opacity:${k}; overflow: hidden` }
  }
</script>

{#each busy as j (j.id)}
  <div class="job" transition:grow>
    <div class="line">
      <strong>{label(j)}</strong>
      <span class="now" dir="auto">{j.now}</span>
      <span class="num">{count(j)}</span>
      {#if left(j)}<span class="num">{T('left', { time: left(j) })}</span>{/if}
      {#if part(j) !== null}<b class="num" dir="ltr">{Math.floor(part(j)! * 100)}<small>%</small></b>{/if}
      <button class="round small" aria-label={T('stop')} title={T('stop')} onclick={() => bridge.cancel(j.id)}><Icon name="x" size={11} /></button>
    </div>
    <Bar
      part={part(j)}
      role="progressbar"
      aria-valuenow={part(j) === null ? undefined : Math.round(part(j)! * 100)}
      aria-valuemin={0}
      aria-valuemax={100}
    />
  </div>
{/each}

<style>
  .job {
    position: relative;
    flex: none;
    padding: 12px 24px 13px;
    background:
      linear-gradient(90deg, transparent, var(--line-solid) 18%, color-mix(in srgb, var(--horizon) 70%, transparent) 50%, var(--line-solid) 82%, transparent) top / 100% 1px no-repeat,
      linear-gradient(180deg, color-mix(in srgb, var(--facet-2) 70%, transparent), transparent);
  }
  .line {
    display: flex;
    align-items: baseline;
    gap: 14px;
    margin-bottom: 9px;
    font-size: 13px;
    white-space: nowrap;
    color: var(--mute);
  }
  .line strong {
    font-size: 14.5px;
    font-weight: 500;
    color: var(--ink);
  }
  .now {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .line b {
    min-width: 46px;
    font-size: 20px;
    font-weight: 400;
    line-height: 1;
    text-align: end;
    color: var(--ink);
  }
  .line small {
    margin-left: 4px;
    font-size: 12px;
    color: var(--mute);
  }
  .small {
    align-self: center;
    width: 24px;
    height: 24px;
    margin-inline-end: -4px;
  }
</style>
