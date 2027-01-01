import { currentPlace, restorePlace, type Passage, type Place } from './anchors'

export type ReaderBridge = {
  flush?: () => Promise<void>
  page?: Passage[]
  jump?: (index: number) => void
  speaking?: boolean
  interrupt?: () => void
  saveTime?: () => Promise<void>
  mark?: (color: string) => void
  selected?: () => string
  comparing?: boolean
  paused?: boolean
  reset?: () => void
}

export function trackPosition(root: HTMLElement, page: Passage[], bridge: ReaderBridge, session: boolean,
  load: () => Promise<Place | null>, save: (place: Place) => Promise<void>, failed: () => void, remember?: (place: Place) => void) {
  let awaiting = !session
  let pending: Place | null = null
  let timer: number | undefined
  let writing = Promise.resolve()
  const interrupt = () => { awaiting = false }
  function flush() {
    window.clearTimeout(timer)
    const place = pending
    pending = null
    if (place) writing = writing.then(() => save(place)).catch(failed)
    return writing
  }
  const onScroll = () => {
    interrupt()
    if (bridge.paused || bridge.comparing) return
    pending = currentPlace(root, page)
    if (pending) remember?.(pending)
    window.clearTimeout(timer)
    timer = window.setTimeout(flush, 650)
  }
  const reset = () => {
    interrupt()
    bridge.paused = false
    root.scrollTop = 0
    onScroll()
    void flush()
  }
  bridge.interrupt = interrupt
  bridge.flush = flush
  bridge.page = page
  bridge.reset = reset
  root.addEventListener('scroll', onScroll)
  for (const event of ['pointerdown', 'wheel', 'touchstart']) root.addEventListener(event, interrupt, { passive: true })
  if (awaiting) void load().then(place => {
    if (awaiting && place && !bridge.paused && !bridge.comparing) restorePlace(root, page, place)
  }).catch(failed)
  return () => {
    interrupt()
    void flush()
    root.removeEventListener('scroll', onScroll)
    for (const event of ['pointerdown', 'wheel', 'touchstart']) root.removeEventListener(event, interrupt)
    if (bridge.flush === flush) {
      bridge.interrupt = undefined
      bridge.page = undefined
      bridge.reset = undefined
      bridge.paused = false
    }
  }
}
