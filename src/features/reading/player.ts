import type { Line, SpeechEvent } from './speech'

type Mode = 'playing' | 'paused' | 'idle'
export type Playback = { index: number; mode: Mode; error?: string }
export type Command = 'speak' | 'pause' | 'resume' | 'stop'

/** Each utterance gets its own session. Late callbacks cannot advance a newer queue. */
export function player(queue: Line[], send: (session: string, action: Command, line?: Line) => Promise<unknown>,
  change: (next: Playback) => void) {
  let index = 0
  let paused = false
  let session = ''
  let gap: ReturnType<typeof setTimeout> | undefined
  let between = false
  function stop(error?: string) {
    clearTimeout(gap)
    between = false
    const old = session
    session = ''
    if (old) void send(old, 'stop').catch(() => {})
    change({ mode: 'idle', index, error })
  }
  function command(action: Command) {
    const current = session
    void send(current, action, queue[index]).catch(e => {
      if (session === current) stop(String(e).includes('BUSY') ? '另一窗口正在朗读' : '无法朗读，请检查本机语音')
    })
  }
  function play(next: number) {
    clearTimeout(gap)
    if (!queue[next]) { stop(); return }
    if (session && paused && !between) void send(session, 'stop').catch(() => {})
    session = crypto.randomUUID()
    between = paused = false
    index = next
    change({ mode: 'playing', index })
    command('speak')
  }
  function event(e: SpeechEvent) {
    if (!session || e.session !== session || between) return
    if (e.status !== 'done') { stop(e.status === 'error' ? '语音播放失败' : undefined); return }
    between = true
    if (!paused) gap = setTimeout(() => play(index + 1), queue[index].pause)
  }
  function toggle() {
    if (!session) return
    if (between && paused) { play(index + 1); return }
    paused = !paused
    if (between) clearTimeout(gap)
    else command(paused ? 'pause' : 'resume')
    change({ mode: paused ? 'paused' : 'playing', index })
  }
  return { play, stop, toggle, event }
}
