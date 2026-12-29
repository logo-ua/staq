<script lang="ts">
  import icon from './icon.svg'
  import Gc from './Gc.svelte'
  import { host } from './host'
  import { maker } from './maker'
  import Mark from './Mark.svelte'
  import Sheet from './Sheet.svelte'
  import Sign from './Sign.svelte'
  import { ltr } from './speech.svelte'

  /** Looks the same in every program of the family. */
  let { version, note, onclose }: { version: string; note?: string; onclose: () => void } = $props()
</script>

<Sheet label={host.t('about')} width={440} {onclose}>
  <button class="round shut" aria-label={host.t('close')} title={host.t('close')} data-autofocus onclick={onclose}><Sign name="x" size={13} /></button>
  <div class="scroll whole">
    <div class="sky">
      <img src={icon} width="92" height="92" alt="" draggable="false" />
      <Mark word={host.name} height={25} />
      <p>{host.t('tagline')}</p>
      <p class="num low">{host.t('version', { v: ltr(version) })}</p>
    </div>
    <div class="console ground">
      <div class="maker">
        <Gc size={62} />
        <strong><bdi>{maker.name}</bdi></strong>
      </div>
      <div class="links">
        <button class="btn" title="https://{maker.telegram}" onclick={() => host.visit('telegram')}><Sign name="plane" size={17} /><bdi>{maker.telegram}</bdi></button>
        <button class="btn" title="https://{maker.site}" onclick={() => host.visit('site')}><Sign name="globe" size={17} /><bdi>{maker.site}</bdi></button>
      </div>
      <footer>{#if note}<span>{note}</span>{/if}<button class="link" onclick={() => host.licenses()}>{host.t('licenses')}</button></footer>
    </div>
  </div>
</Sheet>

<style>
  .shut {
    position: absolute;
    inset-block-start: 14px;
    inset-inline-end: 14px;
    z-index: 2;
  }
  .whole {
    scrollbar-gutter: auto;
  }
  .sky {
    display: grid;
    justify-items: center;
    padding: 34px 24px 26px;
    text-align: center;
    background: radial-gradient(52% 78% at 50% 36%, color-mix(in srgb, var(--sig-0) 34%, transparent), transparent);
  }
  .sky img {
    margin-bottom: 20px;
  }
  .sky p {
    margin-top: 14px;
    font-size: 15px;
    text-wrap: balance;
  }
  .sky .low {
    margin-top: 3px;
    font-size: 14px;
    color: var(--mute);
  }
  .ground {
    padding: 24px 28px 18px;
  }
  .maker {
    display: flex;
    align-items: center;
    gap: 18px;
  }
  /* as in the installers and on the cards of SYNQ and OPTRON, which are drawn by native/plate.h */
  .maker strong {
    font-size: 20px;
    font-weight: 560;
  }
  .links {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 20px;
  }
  .links .btn {
    flex: 1 1 auto;
    height: 36px;
  }
  footer {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    margin-top: 16px;
    font-size: 13px;
    color: var(--mute);
  }
</style>
