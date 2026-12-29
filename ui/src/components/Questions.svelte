<script lang="ts">
  import Sheet from '../dash/Sheet.svelte'
  import Switch from '../dash/Switch.svelte'
  import { answer } from '../lib/actions'
  import { bytes, date } from '../lib/format'
  import { glyph } from '../lib/glyphs'
  import { quote, T, type Key } from '../lib/i18n.svelte'
  import { kindOf } from '../lib/kinds'
  import { ext } from '../lib/path'
  import { app, reason } from '../lib/state.svelte'
  import type { Question, Side } from '../lib/types'
  import Icon from './Icon.svelte'

  /** Work that cannot go on without an answer. One question at a time. */
  let { q }: { q: Question } = $props()

  let all = $state(false)
  let password = $state('')
  let open = $state(false)
  $effect(() => {
    void q.id
    all = false
    password = ''
  })

  const clash = (choice: string) => answer(q, { choice, all })

  const newer = (a: Side, b: Side) => a.time !== null && b.time !== null && Math.abs(a.time - b.time) > 2000 && a.time > b.time
  const same = (a: Side, b: Side) => a.size === b.size && a.time !== null && b.time !== null && Math.abs(a.time - b.time) <= 2000

  const failed = $derived(
    T(
      ({ copy: 'fail_copy', move: 'fail_move', erase: 'fail_erase', unpack: 'fail_unpack', drag: 'fail_unpack' } as Record<string, Key>)[
        app.jobs.find((j) => j.id === q.job)?.kind as string
      ] ?? 'fail_read',
    ),
  )
  const space = $derived(q.kind === 'trouble' && q.about.why.kind === 'space' ? q.about.why.text.split(' ').map(Number) : null)
</script>

{#snippet side(what: string, s: Side, name: string, other: Side)}
  <div class="side">
    <svg viewBox="0 0 48 48" width="52" height="52" aria-hidden="true">{@html glyph(kindOf({ name, dir: s.dir }), ext(name), 52)}</svg>
    <strong>{what}</strong>
    <span class="num">{s.size === null ? '' : bytes(s.size)}</span>
    <span class={['num', newer(s, other) && 'newer']}>{s.time === null ? '' : date(s.time)}</span>
    {#if newer(s, other)}<span class="tag">{T('newer')}</span>{/if}
  </div>
{/snippet}

{#if q.kind === 'password'}
  <Sheet label={T('password')} width={400} step={q.id} onclose={() => answer(q, null)}>
    <form
      onsubmit={(e) => {
        e.preventDefault()
        if (password) answer(q, password)
      }}
    >
      <h1>{T('ask_locked')}</h1>
      <p class="about">{quote(q.about.name)}</p>
      <label class={['secret', q.about.wrong && 'wrong']}>
        <input class="field" type={open ? 'text' : 'password'} bind:value={password} data-autofocus placeholder={T('password')} aria-label={T('password')} autocomplete="off" spellcheck="false" />
        <button type="button" class="round" aria-label={T(open ? 'hide_password' : 'show_password')} onclick={() => (open = !open)}><Icon name={open ? 'eyeOff' : 'eye'} size={15} /></button>
      </label>
      {#if q.about.wrong}<p class="no" role="alert">{T('wrong_password')}</p>{/if}
      <footer>
        <button type="button" class="btn tall" onclick={() => answer(q, null)}>{T('cancel')}</button>
        <button class="btn tall primary" disabled={!password}>{T('open')}</button>
      </footer>
    </form>
  </Sheet>
{:else if q.kind === 'clash'}
  {@const { name, folder, old, many } = q.about}
  {@const fresh = q.about.new}
  {@const folders = fresh.dir && old.dir}
  <Sheet label={T('same_name')} width={524} step={q.id} onclose={() => clash('stop')}>
    <div class="body">
      <h1>{T(folders ? 'same_folder' : 'same_file')}</h1>
      <p class="about">{folder ? T('clash_in', { name, folder }) : quote(name)}</p>
      <div class="sides">
        {@render side(T('side_old'), old, name, fresh)}
        <span class="way"><Icon name="back" size={14} /></span>
        {@render side(T('side_new'), fresh, name, old)}
      </div>
      {#if same(old, fresh) && !folders}<p class="note">{T('same_note')}</p>{/if}
      {#if many}
        <!-- svelte-ignore a11y_label_has_associated_control -->
        <label class="all"><Switch on={all} onchange={(v) => (all = v)} label={T('same_way')} /><span>{T('same_way')}</span></label>
      {/if}
      <footer>
        <button class="btn tall plain" onclick={() => clash('stop')}>{T('stop')}</button>
        <button class="btn tall" onclick={() => clash('skip')}>{T('skip')}</button>
        <button class="btn tall" onclick={() => clash('both')}>{T(folders ? 'keep_both_f' : 'keep_both')}</button>
        {#if fresh.dir === old.dir}
          <button class="btn tall primary" data-autofocus onclick={() => clash('replace')}>{T(folders ? 'merge' : 'replace')}</button>
        {/if}
      </footer>
    </div>
  </Sheet>
{:else}
  <Sheet label={T('trouble')} width={504} step={q.id} onclose={() => answer(q, 'stop')}>
    <div class="body">
      {#if space}
        <h1>{T('no_space')}</h1>
        <p class="about">{T('space_need', { need: bytes(space[0]), free: bytes(space[1]) })}</p>
      {:else}
        <h1>{failed}</h1>
        <p class="about">{quote(q.about.name)}: {reason(q.about.why)}.</p>
      {/if}
      <footer>
        <button class="btn tall plain" onclick={() => answer(q, 'stop')}>{T('stop')}</button>
        {#if !space && q.about.many}<button class="btn tall" onclick={() => answer(q, 'skipall')}>{T('skip_all')}</button>{/if}
        <button class="btn tall" onclick={() => answer(q, 'skip')}>{T(space ? 'start_anyway' : 'skip')}</button>
        <button class="btn tall primary" data-autofocus onclick={() => answer(q, 'retry')}>{T('again')}</button>
      </footer>
    </div>
  </Sheet>
{/if}

<style>
  form,
  .body {
    padding: 26px 26px 24px;
  }
  h1 {
    font-size: 19px;
    font-weight: 500;
  }
  .about {
    margin-top: 4px;
    color: var(--mute);
    overflow-wrap: anywhere;
  }
  footer {
    display: flex;
    flex-wrap: wrap;
    gap: 9px;
    justify-content: flex-end;
    margin-top: 24px;
  }
  footer .plain {
    margin-inline: -12px auto;
  }
  footer .btn {
    padding: 0 16px;
  }
  footer .btn.plain {
    padding: 0 12px;
  }
  .secret {
    position: relative;
    display: block;
    margin-top: 18px;
  }
  .secret input {
    padding-inline-end: 42px;
  }
  .secret button {
    position: absolute;
    top: 2px;
    inset-inline-end: 4px;
  }
  .wrong {
    animation: no 0.34s;
  }
  @keyframes no {
    25% {
      transform: translateX(-6px);
    }
    50% {
      transform: translateX(5px);
    }
    75% {
      transform: translateX(-3px);
    }
  }
  .no {
    margin-top: 8px;
    color: var(--danger);
  }
  .sides {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    margin-top: 20px;
    color: var(--dim);
  }
  .way {
    transform: scaleX(var(--way));
  }
  .side {
    display: grid;
    align-self: start;
    justify-items: center;
    gap: 1px;
    color: var(--mute);
  }
  .side strong {
    margin-top: 8px;
    font-weight: 500;
    color: var(--ink);
  }
  .side span {
    min-height: 18px;
  }
  .newer {
    color: var(--ink);
  }
  .tag {
    margin-top: 4px;
    padding: 0 12px;
    background: linear-gradient(90deg, transparent, var(--wash) 30%, var(--wash) 70%, transparent);
    font-size: 12.5px;
    color: var(--sig-3);
  }
  .note {
    margin-top: 14px;
    color: var(--mute);
    text-align: center;
  }
  .all {
    display: flex;
    align-items: center;
    gap: 11px;
    margin-top: 20px;
  }
</style>
