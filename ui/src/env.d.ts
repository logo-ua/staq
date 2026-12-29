/// <reference types="vite/client" />
declare const __DEMO__: boolean
declare const __VERSION__: string

declare module 'pdfjs-dist/legacy/build/pdf.min.mjs' {
  export * from 'pdfjs-dist'
}
