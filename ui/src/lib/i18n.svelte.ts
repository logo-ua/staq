import { counter, speaker } from '../dash/speech.svelte'
import { words, type Key } from './words'

export type { Key }
/** What the window says. It is not called t, because t is the tab in most places here. */
export const T = speaker<Key>(words)
export const many = counter<Key>(words)
/** A name in the quotation marks of the language. */
export const quote = (name: string) => T('q', { name })
export const isKey = (key: string): key is Key => key in words.en
