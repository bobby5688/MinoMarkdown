// @vitest-environment jsdom
import { act, createElement } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { FileSidebar } from '../src/app/components/FileSidebar'
import { useDocumentWorkspace, type DocumentWorkspace } from '../src/app/useDocumentWorkspace'

vi.mock('../src/core/platform', async (original) => ({
  ...await original<typeof import('../src/core/platform')>(), isWindows: true,
}))
vi.mock('@tauri-apps/api/core', async (original) => ({
  ...await original<typeof import('@tauri-apps/api/core')>(), invoke: vi.fn(), isTauri: () => false,
}))
vi.mock('../src/features/editor/EditorAdapter', () => ({ EditorAdapter: class {} }))

const host = document.createElement('div')
let root: Root
let workspace: DocumentWorkspace

function Workspace() {
  workspace = useDocumentWorkspace()
  return createElement(FileSidebar, { workspace: { ...workspace, desktop: true, sidebarOpen: true } })
}

beforeEach(async () => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true)
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {} }))
  root = createRoot(host)
  await act(async () => root.render(createElement(Workspace)))
})

afterEach(() => {
  act(() => root.unmount())
  vi.unstubAllGlobals()
  vi.resetAllMocks()
})

it('explains unsupported exports before the editor is ready and without staging images', async () => {
  for (const mode of ['pdf', 'print'] as const) {
    await act(() => workspace.exportPage(mode))
    expect(workspace.notice?.message).toContain('UNSUPPORTED_PLATFORM')
  }
  expect(invoke).not.toHaveBeenCalled()
})

it('hides the macOS path prompt with and without a folder open', async () => {
  expect(host.textContent).not.toContain('打开路径')
  vi.mocked(invoke).mockResolvedValueOnce({ token: 'root', name: 'Notes' })
    .mockResolvedValueOnce({ listingId: 1, entries: [], nextOffset: null })
  await act(() => workspace.chooseWorkspace())
  expect(host.textContent).toContain('Notes')
  expect(host.querySelector('[title="打开路径"]')).toBeNull()
})

it('appends matching pages, replaces a changed listing and ignores late responses', async () => {
  const page = (listingId: number, token: string) => ({
    listingId, entries: [{ token, name: token, directory: false }], nextOffset: 1,
  })
  const names = () => workspace.tree.root.entries.map((entry) => entry.name)
  vi.mocked(invoke).mockResolvedValueOnce(page(1, 'a')).mockResolvedValueOnce(page(1, 'b')).mockResolvedValueOnce(page(2, 'c'))
  await act(() => workspace.loadChildren('root'))
  await act(() => workspace.loadChildren('root', 1))
  expect(invoke).toHaveBeenLastCalledWith('list_children', { directoryToken: 'root', offset: 1, listingId: 1 })
  expect(names()).toEqual(['a', 'b'])
  await act(() => workspace.loadChildren('root', 2))
  expect(names()).toEqual(['c'])

  let finish!: (value: unknown) => void
  vi.mocked(invoke).mockReturnValueOnce(new Promise((resolve) => { finish = resolve })).mockResolvedValueOnce(page(3, 'fresh'))
  let pending!: Promise<void>
  act(() => { pending = workspace.loadChildren('root', 1) })
  await act(() => workspace.loadChildren('root'))
  await act(async () => { finish(page(2, 'late')); await pending })
  expect(names()).toEqual(['fresh'])
})
