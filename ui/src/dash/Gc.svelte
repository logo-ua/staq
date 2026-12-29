<script lang="ts">
  /** The sign of the maker. */
  let { size = 56 }: { size?: number } = $props()
</script>

<!-- its own margins are cut off: the sign takes the whole box -->
<svg viewBox="196 189 888 888" width={size} height={size} role="img" aria-label="Gamer Centre">
  <path d="M823.910 189h-367.820L196 449.090v367.820l260.090 260.090h367.820l260.090-260.090v-243.910h-380.090l120 120h140.090v74.210l-189.790 189.790h-268.410l-189.800-189.790v-268.410l189.800-189.800h438.110L823.910 189Z" />
  <path d="M744.380 381h-208.760l-147.620 147.620v208.760l147.620 147.620h208.760l120-120h-279.060l-77.320-77.320v-109.360l77.320-77.320h279.060L744.380 381Z" />
</svg>

<style>
  svg {
    display: block;
    flex: none;
    fill: #fff;
  }
</style>
