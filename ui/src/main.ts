import { mount } from 'svelte'
import './app.css'
import App from './App.svelte'
import { bridge } from './lib/bridge'

mount(App, { target: document.getElementById('app')! })

addEventListener('error', (e) => bridge.note(`${e.message} ${e.filename}:${e.lineno}:${e.colno}`))
addEventListener('unhandledrejection', (e) => bridge.note(String((e.reason as Error)?.stack ?? e.reason)))
