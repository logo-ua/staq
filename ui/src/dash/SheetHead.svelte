<script lang="ts">
  import { host } from './host'
  import Sign from './Sign.svelte'

  let { title, onclose }: { title: string; onclose: () => void } = $props()
</script>

<header>
  <h2>{title}</h2>
  <button class="round" aria-label={host.t('close')} title={host.t('close')} onclick={onclose}><Sign name="x" size={13} /></button>
</header>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex: none;
    padding-block: 18px 8px;
    padding-inline: 28px 18px;
  }
  h2 {
    font-size: 21px;
    font-weight: 500;
  }
</style>
