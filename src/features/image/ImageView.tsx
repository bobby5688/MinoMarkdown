import { useEffect, useLayoutEffect, useState } from 'react'
import { Maximize2, ZoomIn, ZoomOut } from 'lucide-react'
import { usePanZoom } from './panZoom'
import './ImageView.css'
import { wording } from '../../core/platform'

/** What the app's menu asks of the view: ⌘+ and ⌘− zoom, ⌘0 fits the picture to the window again. */
export type ImageHandle = { zoom(action: 'zoom-in' | 'zoom-out' | 'zoom-reset'): void }

// The view carries its own English text: it is loaded on demand and the app's table is in the entry chunk.
const english: Record<string, string> = {
  '正在打开图片…': 'Opening image…',
  '无法显示这张图片：文件可能已损坏，或者这台 Mac 的系统不支持这种格式。': 'This image cannot be shown. The file may be damaged, or this Mac’s system does not support the format.',
  '图片控制': 'Image controls', '缩小': 'Zoom Out', '放大': 'Zoom In', '实际大小': 'Actual Size', '适合窗口': 'Fit Window',
}

/** The size shown at 100% for an SVG that states none. */
const UNSIZED = 640
/** From this zoom on single pixels are drawn as squares, so an icon can be inspected. */
const PIXEL_ZOOM = 4

/**
 * An image file opened as a document (T156). It opens fitted to the window and never enlarged; a pinch or
 * ⌘-scroll zooms about the pointer, a scroll or a drag pans, and a double click switches between the fit and
 * actual size. `src` is loaded as an `<img>` and nothing else, so an SVG can neither run script nor load anything.
 */
export default function ImageView({ src, name, englishText, register }: { src: string; name: string; englishText: boolean; register: (handle: ImageHandle | null) => void }) {
  const t = (text: string) => wording.text(englishText ? english[text] ?? text : text, englishText)
  const [phase, setPhase] = useState<'loading' | 'ready' | 'failed'>('loading')
  const [size, setSize] = useState<{ width: number; height: number } | null>(null)
  const { stage, content, fitted, percent, place, fit, step, handlers } = usePanZoom(src, { margin: [48, 48], maxFit: 1, bounded: true, ignore: '.image-bar' })

  // Fitted before it is painted, and again whenever the window gives the view another size while it is still fitted.
  useLayoutEffect(() => {
    if (phase !== 'ready') return
    fit()
    const element = stage.current
    if (!element || typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(() => { if (fitted.current) fit() })
    observer.observe(element)
    return () => observer.disconnect()
  }, [phase])

  useEffect(() => {
    register({ zoom: (action) => { if (action === 'zoom-reset') fit(); else step(action === 'zoom-in' ? 1.25 : 1 / 1.25) } })
    return () => register(null)
  }, [])

  return <div ref={stage} className="image-view" data-phase={phase} data-pixels={percent >= PIXEL_ZOOM * 100} aria-label={name} {...handlers} onDoubleClick={(event) => { if (!(event.target as HTMLElement).closest('.image-bar')) { if (fitted.current) place(1, 0, 0); else fit() } }}>
    <div ref={content} className="image-view-content">
      {phase !== 'failed' && <img src={src} alt={name} draggable={false}
        onLoad={(event) => {
          const image = event.currentTarget
          // An SVG without a size of its own reports none (or WebKit's 300 × 150 box): it is given a width to be drawn at.
          if (!image.naturalWidth) image.style.width = `${UNSIZED}px`
          setSize(image.naturalWidth ? { width: image.naturalWidth, height: image.naturalHeight } : null)
          setPhase('ready')
        }}
        onError={() => setPhase('failed')} />}
    </div>
    {phase === 'loading' && <p className="image-view-message" role="status">{t('正在打开图片…')}</p>}
    {phase === 'failed' && <p className="image-view-message" role="alert">{t('无法显示这张图片：文件可能已损坏，或者这台 Mac 的系统不支持这种格式。')}</p>}
    {phase === 'ready' && <div className="image-bar" role="toolbar" aria-label={t('图片控制')}>
      {size && <><span className="image-bar-size">{size.width} × {size.height}</span><span className="image-bar-divider" aria-hidden="true" /></>}
      <button type="button" className="icon-button" title={t('缩小')} aria-label={t('缩小')} onClick={() => step(1 / 1.25)}><ZoomOut aria-hidden="true" /></button>
      <button type="button" className="image-bar-zoom" title={t('实际大小')} aria-label={t('实际大小')} onClick={() => place(1, 0, 0)}>{percent}%</button>
      <button type="button" className="icon-button" title={t('放大')} aria-label={t('放大')} onClick={() => step(1.25)}><ZoomIn aria-hidden="true" /></button>
      <button type="button" className="icon-button" title={t('适合窗口')} aria-label={t('适合窗口')} onClick={fit}><Maximize2 aria-hidden="true" /></button>
    </div>}
  </div>
}
