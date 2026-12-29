<script lang="ts">
  import { host } from './host'
  import Sign from './Sign.svelte'

  /** In the corner next to the name: the menu of the program itself. */
  let { onopen }: { onopen: (x: number, y: number) => void } = $props()

  function open(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect()
    onopen(document.documentElement.dir === 'rtl' ? r.right : r.left, r.bottom + 4)
  }
</script>

<button class="round" aria-label={host.t('menu')} title={host.t('menu')} aria-haspopup="menu" onclick={open}><Sign name="lines" size={20} /></button>
