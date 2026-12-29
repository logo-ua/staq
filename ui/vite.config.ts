import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'

export default defineConfig(({ mode }) => ({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5198, strictPort: true },
  define: { __DEMO__: JSON.stringify(mode === 'demo'), __VERSION__: JSON.stringify(process.env.npm_package_version ?? '') },
  build: {
    target: 'chrome125',
    outDir: mode === 'demo' ? 'dist-demo' : 'dist',
    emptyOutDir: true,
    assetsInlineLimit: 0,
    chunkSizeWarningLimit: 2000,
    rollupOptions: {
      // some servers do not know what .mjs is
      output: { assetFileNames: (a) => (a.names[0]?.endsWith('.mjs') ? 'assets/[name]-[hash].js' : 'assets/[name]-[hash][extname]') },
    },
  },
}))
