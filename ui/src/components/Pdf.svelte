<script lang="ts">
  import * as pdf from 'pdfjs-dist/legacy/build/pdf.min.mjs'
  import worker from 'pdfjs-dist/legacy/build/pdf.worker.min.mjs?url'

  import { T } from '../lib/i18n.svelte'

  let { url, onfail }: { url: string; onfail: () => void } = $props()

  pdf.GlobalWorkerOptions.workerSrc = worker

  let width = $state(700)
  let pages = $state.raw<{ page: pdf.PDFPageProxy; ratio: number }[]>([])
  let count = $state(0)

  $effect(() => {
    const address = url
    let over = false
    let task: pdf.PDFDocumentLoadingTask | undefined
    pages = []
    count = 0
    void (async () => {
      try {
        const answer = await fetch(address)
        if (!answer.ok) throw new Error()
        const data = await answer.arrayBuffer()
        if (over) return
        task = pdf.getDocument({ data, useSystemFonts: true, wasmUrl: new URL('./wasm/', location.href).href })
        const doc = await task.promise
        if (over) return
        count = doc.numPages
        // a long book is not needed whole to have a look at it
        for (let i = 1; i <= Math.min(count, 60) && !over; i++) {
          const page = await doc.getPage(i)
          const v = page.getViewport({ scale: 1 })
          pages = [...pages, { page, ratio: v.height / v.width }]
        }
      } catch {
        if (!over) onfail()
      }
    })()
    return () => {
      over = true
      void task?.destroy()
    }
  })

  /** Draws a page when it comes near. */
  function draw(canvas: HTMLCanvasElement, page: pdf.PDFPageProxy) {
    let work: pdf.RenderTask | undefined
    const eye = new IntersectionObserver(
      ([seen]) => {
        if (!seen.isIntersecting) return
        eye.disconnect()
        const plain = page.getViewport({ scale: 1 })
        const viewport = page.getViewport({ scale: (canvas.clientWidth * devicePixelRatio) / plain.width })
        canvas.width = viewport.width
        canvas.height = viewport.height
        work = page.render({ canvas, viewport })
        work.promise.catch(() => {})
      },
      { root: canvas.parentElement, rootMargin: '600px' },
    )
    eye.observe(canvas)
    return {
      destroy() {
        eye.disconnect()
        work?.cancel()
      },
    }
  }
</script>

<div class="pages scroll" bind:clientWidth={width}>
  {#each pages as { page, ratio }, i (page)}
    <canvas use:draw={page} aria-label={T('page_n', { n: i + 1 })} style:aspect-ratio={1 / ratio} style:width="{Math.min(width - 48, 900)}px"></canvas>
  {/each}
  {#if pages.length && pages.length < count && pages.length >= 60}
    <p>{T('pages_more', { n: count - pages.length })}</p>
  {/if}
</div>

<style>
  .pages {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    height: 100%;
    padding: 18px 0;
    background: var(--void);
  }
  canvas {
    flex: none;
    background: #fff;
  }
  p {
    padding: 8px 0 14px;
    color: var(--mute);
  }
</style>
