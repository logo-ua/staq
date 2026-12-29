<script lang="ts">
  let { on, onchange, label }: { on: boolean; onchange: (v: boolean) => void; label: string } = $props()
</script>

<button type="button" class="switch" role="switch" aria-checked={on} aria-label={label} onclick={() => onchange(!on)}><span></span></button>

<style>
  /* a slanted frame, and in it a slanted plate that slides from dark into light */
  .switch {
    position: relative;
    width: 52px;
    height: 32px;
    flex: none;
  }
  .switch::before {
    content: '';
    position: absolute;
    inset: 5px;
    border: 1.5px solid var(--dim);
    background: var(--panel);
    transform: skewX(calc(var(--lean) * var(--way)));
    transition: background 0.2s, border-color 0.2s, box-shadow 0.2s;
  }
  .switch span {
    position: absolute;
    inset-block-start: 9.5px;
    inset-inline-start: 9.5px;
    width: 14px;
    height: 13px;
    background: var(--mute);
    transform: skewX(calc(var(--lean) * var(--way)));
    transition: transform 0.26s var(--spring), background 0.2s;
  }
  .switch:hover::before {
    border-color: var(--mute);
  }
  .switch[aria-checked='true']::before {
    border-color: var(--go);
    background: var(--go);
    box-shadow: 0 0 14px -1px color-mix(in srgb, var(--go) 62%, transparent);
  }
  .switch[aria-checked='true'] span {
    background: var(--on-go);
    transform: translateX(calc(19px * var(--way))) skewX(calc(var(--lean) * var(--way)));
  }
</style>
