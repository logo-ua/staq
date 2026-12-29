<script lang="ts">
  // How much of something: a flat bar with square ends. Without `part` nobody knows
  // how much, and a light runs along instead.
  import type { HTMLAttributes } from 'svelte/elements'
  import { glider } from './glide'

  let { part, tone, thin = false, ...rest }: { part: number | null; tone?: 'full' | 'stopped'; thin?: boolean } & Omit<HTMLAttributes<HTMLElement>, 'part'> = $props()

  const far = glider(0.003, 600)
  const glides = $derived(far(part ?? 0))
</script>

<span class={['bar', thin && 'thin', part === null && 'lost']} {...rest}>
  <i class={[tone, glides && 'glides']} style:transform={part === null ? null : `scaleX(${Math.min(1, Math.max(0, part))})`}></i>
</span>
