import { lazy, Suspense } from 'react'
import { createRoot } from 'react-dom/client'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { App } from './app/App'
import { SETTINGS_WINDOW } from './app/useSettingsWindow'
import './features/reading/bundledFonts.css'
import './styles.css'
import { installReadingStyles } from './features/reading/install'
import { isWindows, wording } from './core/platform'

installReadingStyles()

const SettingsWindow = lazy(() => import('./app/SettingsWindow').then((module) => ({ default: module.SettingsWindow })))

// The settings window (T113) loads the same page and shows the settings alone.
const label = isTauri() ? getCurrentWindow().label : ''
const settingsWindow = label === SETTINGS_WINDOW
// `mino export` draws a page in a window that is never shown (T150; the label is EXPORT_WINDOW in cli.rs).
if (label === 'export') void import('./app/exportRunner').then((module) => module.runExport())
else if (isWindows) void import('./core/windowsWords').then((words) => { Object.assign(wording, words) }).finally(render)
else render()

function render() {
  createRoot(document.getElementById('root')!).render(settingsWindow ? <Suspense fallback={null}><SettingsWindow /></Suspense> : <App />)
}
