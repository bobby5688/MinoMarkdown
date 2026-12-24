import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react'
import { pinchedZoom } from '../../app/pinchZoom'

const MIN_ZOOM = 0.1
const MAX_ZOOM = 8
const clamp = (zoom: number) => Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoom))

export type PanZoomOptions = {
  /** Space kept free around the content when it is fitted, across and down. */
  margin: [number, number]
  /** The largest zoom a fit may choose: 1 never enlarges a small picture. */
  maxFit: number
  /** Keeps the content from being moved out of sight: it can be panned only as far as it overflows the stage. */
  bounded?: boolean
  /** A press that was released without moving. */
  onTap?: (event: ReactPointerEvent<HTMLDivElement>) => void
  /** The part of the stage (a toolbar) where a press neither drags nor taps. */
  ignore?: string
}

/**
 * Moves and zooms one element inside a stage with a transform (T119, T156): a pinch or ⌘-scroll zooms about the
 * pointer, a scroll or a drag pans. The stage holds `content`, whose first child is what is measured; `key` names
 * what is shown, and the listeners are attached again when it changes. The zoom never goes through React state,
 * only the percentage shown does.
 */
export function usePanZoom(key: unknown, options: PanZoomOptions) {
  const stage = useRef<HTMLDivElement>(null)
  const content = useRef<HTMLDivElement>(null)
  const view = useRef({ zoom: 1, x: 0, y: 0 })
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null)
  const latest = useRef(options)
  latest.current = options
  /** True while the content is as `fit` placed it, so a stage that changes size can fit it again. */
  const fitted = useRef(false)
  const [percent, setPercent] = useState(100)

  /** The size of the content at 100%. */
  const natural = () => {
    const size = content.current?.firstElementChild?.getBoundingClientRect()
    return size && size.width > 0 ? { width: size.width / view.current.zoom, height: size.height / view.current.zoom } : null
  }
  const place = (zoom: number, x: number, y: number) => {
    const box = latest.current.bounded ? stage.current?.getBoundingClientRect() : null, size = box ? natural() : null
    if (box && size) {
      const reach = (length: number, room: number) => Math.max(0, (length * zoom - room) / 2 + 24)
      const [limitX, limitY] = [reach(size.width, box.width), reach(size.height, box.height)]
      x = Math.max(-limitX, Math.min(limitX, x))
      y = Math.max(-limitY, Math.min(limitY, y))
    }
    view.current = { zoom, x, y }
    fitted.current = false
    if (content.current) content.current.style.transform = `translate(${x}px, ${y}px) scale(${zoom})`
    setPercent(Math.round(zoom * 100))
  }
  /** Zooms about a point of the window, so what is under the pointer stays there. */
  const zoomAt = (next: number, clientX: number, clientY: number) => {
    const box = stage.current?.getBoundingClientRect()
    if (!box) return
    const { zoom, x, y } = view.current, px = clientX - box.left - box.width / 2, py = clientY - box.top - box.height / 2
    place(next, px - (px - x) * (next / zoom), py - (py - y) * (next / zoom))
  }
  /** All of the content in view, as large as the stage and `maxFit` allow. */
  const fit = () => {
    const box = stage.current?.getBoundingClientRect(), size = natural()
    if (!box || !size) return
    const [across, down] = latest.current.margin
    place(Math.max(MIN_ZOOM, Math.min(latest.current.maxFit, (box.width - across) / size.width, (box.height - down) / size.height)), 0, 0)
    fitted.current = true
  }
  /** Zooms by a factor about the middle of the stage. */
  const step = (factor: number) => { const box = stage.current?.getBoundingClientRect(); if (box) zoomAt(clamp(view.current.zoom * factor), box.left + box.width / 2, box.top + box.height / 2) }

  useEffect(() => {
    const element = stage.current
    if (!element) return
    let start = 1
    // The stage keeps these to itself: the reading page around it is pinched by the same events (`pinchZoom.ts`).
    const onWheel = (event: WheelEvent) => {
      event.preventDefault()
      event.stopPropagation()
      if (event.ctrlKey) zoomAt(clamp(pinchedZoom(view.current.zoom, Math.exp(-event.deltaY * 0.01))), event.clientX, event.clientY)
      else place(view.current.zoom, view.current.x - event.deltaX, view.current.y - event.deltaY)
    }
    const onGestureStart = (event: Event) => { event.preventDefault(); event.stopPropagation(); start = view.current.zoom }
    const onGestureChange = (event: Event) => {
      event.preventDefault()
      event.stopPropagation()
      const gesture = event as Event & { scale: number; clientX: number; clientY: number }
      zoomAt(clamp(start * gesture.scale), gesture.clientX, gesture.clientY)
    }
    element.addEventListener('wheel', onWheel, { passive: false })
    element.addEventListener('gesturestart', onGestureStart)
    element.addEventListener('gesturechange', onGestureChange)
    return () => {
      element.removeEventListener('wheel', onWheel)
      element.removeEventListener('gesturestart', onGestureStart)
      element.removeEventListener('gesturechange', onGestureChange)
    }
  }, [key])

  const ignored = (target: EventTarget) => Boolean(latest.current.ignore && (target as HTMLElement).closest(latest.current.ignore))
  const onPointerDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || ignored(event.target)) return
    drag.current = { x: event.clientX, y: event.clientY, moved: false }
    event.currentTarget.setPointerCapture(event.pointerId)
  }
  const onPointerMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    const from = drag.current
    if (!from) return
    const dx = event.clientX - from.x, dy = event.clientY - from.y
    if (!from.moved && Math.hypot(dx, dy) < 4) return
    drag.current = { x: event.clientX, y: event.clientY, moved: true }
    place(view.current.zoom, view.current.x + dx, view.current.y + dy)
  }
  const onPointerUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    const from = drag.current
    drag.current = null
    if (from && !from.moved && !ignored(event.target)) latest.current.onTap?.(event)
  }

  return { stage, content, view, fitted, percent, place, fit, step, handlers: { onPointerDown, onPointerMove, onPointerUp } }
}
