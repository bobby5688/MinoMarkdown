import { lazy, Suspense, useRef } from 'react'
import { useDocumentWorkspace } from './useDocumentWorkspace'
import { usePinchZoom } from './pinchZoom'
import { DiffDialog } from './components/NoticeBar'
import { FileControls } from './components/FileControls'
import { FileSidebar } from './components/FileSidebar'
import { OutlinePanel } from './components/OutlinePanel'
import { TabBar } from './components/TabBar'
import { EditorToolbar } from './components/EditorToolbar'
import { EditorBody } from './components/EditorBody'
import { StatusBar, VerificationPanel } from './components/StatusBar'
import { FloatingControls } from './components/FloatingControls'

const Shelf = lazy(() => import('./components/Shelf'))
const Reader = lazy(() => import('./components/Reader'))
const ZoomViewer = lazy(() => import('./components/ZoomViewer').then((module) => ({ default: module.ZoomViewer })))
const DraftsDialog = lazy(() => import('./components/Dialogs').then((module) => ({ default: module.DraftsDialog })))
const DocumentRenameDialog = lazy(() => import('./components/Dialogs').then((module) => ({ default: module.DocumentRenameDialog })))
// The assistant is off until the user turns it on, so its drawer and its consent dialog load when first shown.
const AiDrawer = lazy(() => import('./components/AiDrawer').then((module) => ({ default: module.AiDrawer })))
const AiConsentDialog = lazy(() => import('./components/AiDrawer').then((module) => ({ default: module.AiConsentDialog })))
const SettingsDialog = lazy(() => import('./components/SettingsDialog').then((module) => ({ default: module.SettingsDialog })))

export function App() {
  const controller = useDocumentWorkspace()
  const { latinLayout, lightbox, openBodyMenu, openImageFromClick, reading, setLightbox, settings, t } = controller
  const panel = useRef<HTMLElement>(null)
  // Two fingers on the trackpad zoom the reading page; it is drawn straight into the page, not through this render.
  usePinchZoom(panel, (percent) => `${percent}%`)
  return (
    <main className="app-shell" data-reading={reading}>
      <FileControls workspace={controller} />
      <div className="workspace-layout">
        {controller.shelfOpen ? <Suspense fallback={null}><Shelf w={controller} /></Suspense> : <FileSidebar workspace={controller} />}
        <section ref={panel} className="editor-panel" data-editor-width={settings.editorWidth} data-reading={reading} data-image-captions={settings.imageCaptions} data-script={latinLayout ? 'latin' : 'cjk'} lang={latinLayout ? 'en' : undefined} aria-label={t('Markdown 编辑区域')} onClickCapture={openImageFromClick} onContextMenu={openBodyMenu}>
          <TabBar workspace={controller} />
          <EditorToolbar workspace={controller} />
          <div className="reading-progress" aria-hidden="true" hidden={!reading}><i /></div>
          <EditorBody workspace={controller} />
          <FloatingControls workspace={controller} />
          {reading && controller.document.kind === 'markdown' && (!controller.document.token || controller.dirty)
            && <small className="reader-unsaved">{t('保存文档后可划线批注')}</small>}
          {reading && controller.document.kind === 'markdown' && controller.document.token && !controller.sourceView && !controller.dirty
            && controller.readerReady === controller.document.id && !controller.previewPartial && !controller.previewPending
            && <Suspense fallback={null}><Reader key={controller.document.id + ':' + controller.document.token + ':' + controller.document.revision} workspace={controller} /></Suspense>}
        </section>
        {!controller.notesOpen && <OutlinePanel workspace={controller} />}
        <div style={{ display: 'contents' }} ref={controller.notesHost} />
        {controller.ai.open && controller.ai.config.enabled && <Suspense fallback={null}><AiDrawer workspace={controller} /></Suspense>}
      </div>
      <StatusBar workspace={controller} />
      {controller.documentRename && <Suspense fallback={null}><DocumentRenameDialog workspace={controller} /></Suspense>}
      {controller.draftsOpen && <Suspense fallback={null}><DraftsDialog workspace={controller} /></Suspense>}
      {/* Loaded when first opened: the settings pages are not needed to show a document (T124 kept the entry chunk in budget). */}
      {controller.settingsOpen && <Suspense fallback={null}><SettingsDialog workspace={controller} documentKind={controller.document.kind} /></Suspense>}
      {controller.ai.consentOpen && <Suspense fallback={null}><AiConsentDialog workspace={controller} /></Suspense>}
      <DiffDialog workspace={controller} />
      <VerificationPanel workspace={controller} />
      {lightbox && <Suspense fallback={null}><ZoomViewer lightbox={lightbox} onClose={() => setLightbox(null)} t={t} /></Suspense>}
    </main>
  )
}
