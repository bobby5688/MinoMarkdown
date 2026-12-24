import { useEffect, useRef, useState } from 'react'
import { activeStyle } from '../../src/app/readingSettings'
import { isTextKind, kindOfName } from '../../src/features/document/kinds'
import type { ListPage, Root, ReaderApi, RemoteDocument } from './api'
import { placeKey } from './memory'
import { readingSettingsFor, type usePhoneLook } from './look'
import { join, nameOf, type Reader } from './useReader'

/** A document fetched ahead is fetched again after this long, in case it changed on the Mac. */
const FRESH_MS = 5 * 60_000
/** At most this many files of the folders open in the tree are fetched ahead at a time, the newest folder first. */
const FOLDER_FILES = 40

/** The copy of whole folders stops when the copies on the phone take this much: half of `LIMIT_BYTES` in `offline.rs`. */
export const SYNC_BUDGET_BYTES = 512 * 1024 * 1024
/** A computer's folders are walked again this long after the last walk ended, for what changed or was added. */
const SYNC_EVERY_MS = 10 * 60_000
/** The pause between two requests of the walk, so it stays in the background. */
const SYNC_PAUSE_MS = 150
/** How often the walk looks again whether it may go on (a file is being read, or the Mac is away). */
const SYNC_IDLE_MS = 1000

/** What the copy of whole folders is doing, by computer: the documents saved so far in the walk going on. */
export type Syncing = Record<string, number>

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))
const readable = (name: string) => { const kind = kindOfName(name); return kind !== null && isTextKind(kind) }

/** A document to fetch ahead; `draw` also lays its page out in memory (the documents open in Mino). */
type Job = { id: string; computer: string; root: Root; path: string; draw: boolean }
const jobKey = (job: Job) => JSON.stringify([job.id, job.root.id, job.path])

/**
 * Documents are fetched ahead, one at a time, while the phone is not reading (T148), so opening one shows the copy
 * kept on the phone at once and it can be read when the Mac is away: the documents open in Mino on a connected Mac,
 * whose pages are also laid out in memory, and the files of the folders open in the tree, with their images. The
 * phone's Rust keeps the copies (`file` and `image` answers); a PDF is read a piece at a time and is not fetched.
 */
export function usePrefetch(api: ReaderApi, reader: Reader, phoneLook: ReturnType<typeof usePhoneLook>, syncAfterMs = 3000): Syncing {
  const [syncing, setSyncing] = useState<Syncing>({})
  const fetched = useRef(new Map<string, number>())
  const queue = useRef<Job[]>([])
  const running = useRef(false)
  const latest = useRef({ reader, phoneLook })
  latest.current = { reader, phoneLook }
  const { screen, tree } = reader
  const reading = screen.kind === 'file'

  const wanted: Job[] = []
  if (!reading) {
    for (const computer of reader.computers) {
      if (reader.reach[computer.id]?.state !== 'online') continue
      for (const file of reader.openFilesOf(computer.id)) wanted.push({ id: computer.id, computer: computer.name, root: file.root, path: file.path, draw: true })
    }
    if (screen.kind === 'folder' && tree) {
      const computer = reader.computers.find((known) => known.id === screen.id)?.name ?? ''
      const folders = [...tree.expanded].reverse().concat('')
      const files = folders.flatMap((folder) => (tree.branches[folder]?.entries ?? [])
        .filter((entry) => !entry.directory && readable(entry.name))
        .map((entry) => ({ id: screen.id, computer, root: screen.root, path: join(folder, entry.name), draw: false })))
      wanted.push(...files.slice(0, FOLDER_FILES))
    }
  }
  const signature = JSON.stringify(wanted.map((job) => [jobKey(job), job.draw]))

  useEffect(() => {
    const now = Date.now()
    const queued = new Set(queue.current.map(jobKey))
    queue.current.push(...wanted.filter((job) => !queued.has(jobKey(job)) && now - (fetched.current.get(jobKey(job)) ?? 0) > FRESH_MS))
    if (running.current || reading || queue.current.length === 0) return
    running.current = true
    void (async () => {
      const { fetchAhead } = await import('./page')
      // Reading comes first: the queue waits while a file is on screen and goes on when the phone is back.
      while (queue.current.length > 0 && latest.current.reader.screen.kind !== 'file') {
        const job = queue.current.shift()!
        fetched.current.set(jobKey(job), Date.now())
        try {
          const document = await api.request<RemoteDocument>(job.id, 'file', { root: job.root.id, path: job.path }, { computer: job.computer, rootName: job.root.name })
          if (document.kind === 'pdf') continue
          const { reader: now, phoneLook: look } = latest.current
          const settings = readingSettingsFor(now.infos[job.id]?.reading ?? {}, look.look)
          await fetchAhead(api, { id: job.id, root: job.root.id, path: job.path, name: nameOf(job.path), document }, job.draw ? { settings, style: activeStyle(settings, look.systemDark) } : null)
        } catch {
          // Fetched again when the reader opens it.
        }
      }
    })().finally(() => { running.current = false })
  }, [signature, reading])

  // Then every folder a computer shares is walked, slowly and one request at a time, and each document that has no
  // copy on the phone, or changed on the Mac since its copy was kept, is fetched with its images. The listings are
  // kept as well (`offline.rs`), so the whole tree can be walked and read while the Mac is away. Reading, the
  // documents fetched ahead above, and a Mac going away pause it.
  useEffect(() => {
    if (!Number.isFinite(syncAfterMs)) return
    let live = true
    const walked = new Map<string, number>()
    const online = (id: string) => latest.current.reader.reach[id]?.state === 'online'
    /** Waits until the walk may make its next request; false when it must stop. */
    async function turn(id: string) {
      await sleep(SYNC_PAUSE_MS)
      while (live && online(id) && (running.current || latest.current.reader.screen.kind === 'file')) await sleep(SYNC_IDLE_MS)
      return live && online(id)
    }
    async function walk(id: string): Promise<void> {
      const { reader: now } = latest.current
      const computer = now.computers.find((known) => known.id === id)?.name ?? ''
      const roots = [...(now.infos[id]?.roots ?? [])].sort((a, b) => Number(Boolean(b.open)) - Number(Boolean(a.open)))
      const copies = await api.offlineList()
      const saved = new Map(copies.map((copy) => [placeKey(copy.id, copy.root, copy.path), copy.saved]))
      let used = copies.reduce((sum, copy) => sum + copy.size, 0)
      let count = 0
      const { fetchAhead } = await import('./page')
      for (const root of roots) {
        const folders = ['']
        while (folders.length > 0) {
          const folder = folders.shift()!
          for (let offset: number | null = 0; offset !== null;) {
            if (!await turn(id)) return
            const page: ListPage = await api.request<ListPage>(id, 'list', { root: root.id, path: folder, offset })
            offset = page.nextOffset
            for (const entry of page.entries) {
              const path = join(folder, entry.name)
              if (entry.directory) { folders.push(path); continue }
              if (!readable(entry.name)) continue
              const kept = saved.get(placeKey(id, root.id, path))
              if (kept !== undefined && (entry.modified === undefined || entry.modified <= kept)) continue
              if (used >= SYNC_BUDGET_BYTES || !await turn(id)) return
              try {
                const document = await api.request<RemoteDocument>(id, 'file', { root: root.id, path }, { computer, rootName: root.name })
                if (document.kind === 'pdf') continue
                await fetchAhead(api, { id, root: root.id, path, name: entry.name, document }, null)
                used += document.size
                count += 1
                if (live) setSyncing((current) => ({ ...current, [id]: count }))
              } catch {
                // A file that cannot be read now is tried again on the next walk.
              }
            }
          }
        }
      }
    }
    void (async () => {
      await sleep(syncAfterMs)
      while (live) {
        const id = latest.current.reader.computers.map((computer) => computer.id).find((candidate) => online(candidate) && Date.now() - (walked.get(candidate) ?? 0) > SYNC_EVERY_MS)
        if (!id) { await sleep(SYNC_IDLE_MS); continue }
        setSyncing((current) => ({ ...current, [id]: 0 }))
        try { await walk(id) } catch { /* the Mac went away or refused: walked again later */ }
        walked.set(id, Date.now())
        if (live) setSyncing(({ [id]: _done, ...others }) => others)
      }
    })()
    return () => { live = false }
  }, [api, syncAfterMs])
  return syncing
}
