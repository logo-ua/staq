<script lang="ts" generics="T extends string | number">
  import Sign from './Sign.svelte'

  let { value, options, onchange, label }: { value: T; options: { value: T; label: string }[]; onchange: (v: T) => void; label: string } = $props()
</script>

<span class="select">
  <select aria-label={label} value={String(value)} onchange={(e) => onchange(options[e.currentTarget.selectedIndex].value)}>
    {#each options as o (o.value)}<option value={String(o.value)}>{o.label}</option>{/each}
  </select>
  <Sign name="updown" size={13} />
</span>

<style>
  .select {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-width: 0;
  }
  select {
    height: 32px;
    max-width: 100%;
    padding-block: 0;
    padding-inline: 14px 34px;
    border: 1px solid var(--dim);
    background: transparent;
    font-weight: 500;
    text-overflow: ellipsis;
    appearance: none;
  }
  select:hover {
    border-color: var(--sig-2);
    background: var(--fill);
  }
  @supports (corner-shape: bevel) {
    select {
      corner-shape: bevel;
      border-start-start-radius: 9px;
      border-end-end-radius: 9px;
    }
  }
  option {
    background: var(--panel);
  }
  .select :global(.sign) {
    position: absolute;
    inset-inline-end: 12px;
    pointer-events: none;
    color: var(--mute);
  }
</style>
