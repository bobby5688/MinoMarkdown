import { useEffect, useMemo } from 'react'
import { usePanZoom } from '../../features/image/panZoom'

export type Lightbox = { src: string; alt: string } | { svg: string; alt: string; paper: string }

/**
 * An image or a diagram on its own, over the document (T119): it opens fitted to the window, so a wide
 * diagram that the page had to shrink can be read, and it can be pinched, scrolled about and dragged. A click
 * that was not a drag, or Escape, closes it. Loaded when first opened.
 */
export function ZoomViewer({ lightbox, onClose, t }: { lightbox: Lightbox; onClose: () => void; t: (text: string) => string }) {
  const { stage, content, view, percent, place, fit, step, handlers } = usePanZoom(lightbox, { margin: [64, 96], maxFit: 4, onTap: onClose, ignore: '.zoom-viewer-bar' })
  // One object per diagram: React 19 rewrites the markup whenever this prop is a new object, which on every
  // zoom would throw away the width the drawing is given below and leave it at an unsized SVG's few hundred pixels.
  const markup = useMemo(() => ({ __html: 'svg' in lightbox ? lightbox.svg : '' }), [lightbox])

  useEffect(() => {
    // Mermaid states a diagram's real width only as a `max-width`; without a width of its own the drawing
    // would fall back to the 300 px of an unsized SVG, and 100% would not be its real size.
    const drawing = content.current?.querySelector<SVGSVGElement>('.zoom-viewer-diagram svg')
    if (drawing) {
      const real = parseFloat(drawing.style.maxWidth) || drawing.viewBox.baseVal?.width || 0
      if (real > 0) drawing.style.width = `${real}px`
    }
    // Either opens fitted to the window: all of it in view, as large as the window allows.
    view.current = { zoom: 1, x: 0, y: 0 }
    fit()
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape') { event.stopPropagation(); onClose() } }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [lightbox])

  return <div ref={stage} className="zoom-viewer" role="dialog" aria-modal="true" aria-label={lightbox.alt || t('svg' in lightbox ? '查看图表' : '查看图片')} {...handlers}>
    <div ref={content} className="zoom-viewer-content">
      {'src' in lightbox
        ? <img src={lightbox.src} alt={lightbox.alt} draggable={false} />
        // The diagram's own markup, taken from the page, where it was sanitized before it was shown.
        : <div className="zoom-viewer-diagram" style={{ background: lightbox.paper }} dangerouslySetInnerHTML={markup} />}
    </div>
    <div className="zoom-viewer-bar" role="toolbar" aria-label={t('缩放')}>
      <button type="button" aria-label={t('缩小')} onClick={() => step(1 / 1.25)}>−</button>
      <output>{percent}%</output>
      <button type="button" aria-label={t('放大')} onClick={() => step(1.25)}>+</button>
      <button type="button" onClick={() => place(1, 0, 0)}>{t('实际大小')}</button>
      <button type="button" onClick={fit}>{t('适合窗口')}</button>
      <button type="button" aria-label={t('关闭')} onClick={onClose}>×</button>
    </div>
  </div>
}
