#!/usr/bin/env node
// Runs `mino export` of a built app on fixed samples and checks what it writes (T154).
//   node scripts/check-cli-export.mjs [path of a mino command or executable]     default: the app build.sh made
// It opens no window. The settings are its own (a HOME in the temporary folder), and everything is removed at the end.
import { spawnSync } from 'node:child_process'
import { cp, mkdir, mkdtemp, readFile, readdir, realpath, rm, symlink, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { basename, join, resolve } from 'node:path'
import { getDocument } from 'pdfjs-dist/legacy/build/pdf.mjs'
import { project, releaseApp } from './common.mjs'

const command = resolve(process.argv[2] ?? join(project, releaseApp, 'Contents/Resources/bin/mino'))
const root = await realpath(await mkdtemp(join(tmpdir(), 'mino-cli-')))
const docs = join(root, 'docs')
const temporary = join(root, 'tmp')
const home = join(root, 'home')
const data = join(home, 'Library/Application Support/app.mino.markdown')
let failures = 0

function check(name, passed, detail = '') {
  if (!passed) failures++
  console.log(`${passed ? 'ok  ' : 'FAIL'} ${name}${passed || !detail ? '' : `\n     ${detail}`}`)
}
function mino(args, program = command) {
  const { status, stdout, stderr } = spawnSync(program, args, { cwd: docs, encoding: 'utf8', timeout: 120_000, env: { ...process.env, HOME: home, TMPDIR: `${temporary}/` } })
  return { status, stdout, stderr }
}
const settings = (values) => writeFile(join(data, 'settings.json'), JSON.stringify({ schemaVersion: 1, theme: 'white', language: 'en-US', ...values }))
const fails = (name, args, status, code) => { const run = mino(args); check(name, run.status === status && run.stdout === '' && run.stderr.includes(code), JSON.stringify(run)) }

/** Anything a page would load from outside itself; links the reader may click are not among it. */
function outsideReferences(html) {
  const page = html.replace(/<(pre|code)\b[\s\S]*?<\/\1>/g, '')
  return [...page.matchAll(/<(?:img|script|iframe|source|video|audio|image|use)\b[^>]*?\s(?:src|srcset|href|xlink:href)="([^"]*)"|<link\b[^>]*href="([^"]*)"|url\(\s*["']?([^"')]+)|@import\s+["']([^"']+)/g)]
    .map((match) => match.slice(1).find((value) => value !== undefined)).filter((url) => !/^(data:|#|&quot;#)/.test(url))
}
async function readPdf(path) {
  const loading = getDocument({ data: new Uint8Array(await readFile(path)), verbosity: 0 })
  const document = await loading.promise
  const page = await document.getPage(1)
  const [, , width, height] = page.view
  let text = ''
  for (let number = 1; number <= document.numPages; number++) text += (await (await document.getPage(number)).getTextContent()).items.map((item) => item.str ?? '').join('')
  const found = { pages: document.numPages, width: Math.round(width), height: Math.round(height), text: text.replace(/\s/g, '') }
  await loading.destroy()
  return found
}
/** The color of the first page's corner, `#rrggbb`: macOS draws the PDF, and a BMP needs no decoder. */
async function corner(path) {
  const image = join(root, 'corner.bmp')
  spawnSync('sips', ['-s', 'format', 'bmp', path, '--out', image])
  const bytes = await readFile(image)
  const start = bytes.readUInt32LE(10)
  return `#${[2, 1, 0].map((channel) => bytes[start + channel].toString(16).padStart(2, '0')).join('')}`
}

try {
  for (const folder of [docs, temporary, data]) await mkdir(folder, { recursive: true })
  const fixtures = join(project, 'tests/fixtures')
  const samples = ['F01-basic.md', 'F02-lists.md', 'F03-code.md', 'F05-table.md']
  for (const name of samples) await cp(join(fixtures, 'markdown', name), join(docs, name))
  for (const name of ['novel-gb18030.txt', 'config.json', 'table.csv', 'not-a.pdf']) await cp(join(fixtures, 'formats', name), join(docs, name))
  await cp(join(fixtures, 'assets/synthetic-2x2.png'), join(docs, '图 1.png'))
  await writeFile(join(docs, '完整.md'), '# 命令行导出\n\n正文与 $a^2$。\n\n![图](<图 1.png>)\n\n```mermaid\ngraph TD\n  A[开始] --> B[结束]\n```\n')
  await writeFile(join(docs, 'missing.md'), '![x](none.png)\n')
  await writeFile(join(docs, 'remote.md'), '![x](https://example.com/x.png)\n')
  await settings({})

  check('--version', mino(['--version']).stdout.startsWith('mino '))
  check('--help', mino(['--help']).status === 0 && mino(['--help']).stdout.includes('mino export'))
  fails('an unknown option is a usage error', ['export', 'F01-basic.md', '--pdf'], 2, '--pdf')
  fails('a missing format is a usage error', ['export', 'F01-basic.md'], 2, '--to')
  fails('an unknown style lists the styles', ['export', 'F01-basic.md', '--to', 'html', '--style', 'neon'], 2, 'kraft')
  fails('a missing file', ['export', 'none.md', '--to', 'pdf'], 1, 'NOT_FOUND')
  fails('a PDF is not exported', ['export', 'not-a.pdf', '--to', 'html'], 1, 'UNSUPPORTED_FORMAT')
  fails('a missing image is named', ['export', 'missing.md', '--to', 'html'], 1, 'none.png')
  fails('a remote image is named, not loaded', ['export', 'remote.md', '--to', 'pdf'], 1, 'https://example.com/x.png')
  check('a failed export leaves no file', !(await readdir(docs)).some((name) => /^(missing|remote|none)\.(html|pdf)$/.test(name) || name.startsWith('.mino')))

  for (const name of [...samples, '完整.md', 'novel-gb18030.txt', 'config.json', 'table.csv']) {
    const stem = name.slice(0, name.lastIndexOf('.'))
    const html = mino(['export', name, '--to', 'html'])
    const page = html.status === 0 ? await readFile(join(docs, `${stem}.html`), 'utf8') : ''
    check(`${name} to HTML`, html.stdout === `${join(docs, `${stem}.html`)}\n` && page.length > 1000, JSON.stringify(html))
    check(`${name}: the page loads nothing`, page !== '' && outsideReferences(page).length === 0, outsideReferences(page).slice(0, 3).join(' '))
    const pdf = mino(['export', name, '-o', `${stem}.pdf`])
    const found = pdf.status === 0 ? await readPdf(join(docs, `${stem}.pdf`)) : null
    check(`${name} to PDF`, Boolean(found) && pdf.stdout === `${join(docs, `${stem}.pdf`)}\n` && found.pages > 0 && found.text.length > 0, JSON.stringify(pdf))
  }
  const full = await readFile(join(docs, '完整.html'), 'utf8')
  check('the diagram is drawn, the image and the formula are inside', /<svg[^>]*mino-mermaid|<svg[\s\S]*开始/.test(full) && full.includes('data:image/png;base64,') && full.includes('katex'))
  check('the text of the PDF can be read', (await readPdf(join(docs, '完整.pdf'))).text.includes('命令行导出'))

  const before = await readFile(join(docs, 'F01-basic.html'))
  fails('an existing file is kept', ['export', 'F01-basic.md', '--to', 'html', '--style', 'kraft'], 1, 'EXISTS')
  check('and unchanged', before.equals(await readFile(join(docs, 'F01-basic.html'))))
  const saved = await readFile(join(data, 'settings.json'), 'utf8')
  check('--force replaces it', mino(['export', 'F01-basic.md', '--to', 'html', '--style', 'kraft', '--force']).status === 0)
  check('--style changes the page', !before.equals(await readFile(join(docs, 'F01-basic.html'))))
  check('and not the settings', saved === await readFile(join(data, 'settings.json'), 'utf8') && (await readdir(data)).length === 1, (await readdir(data)).join(' '))

  mino(['export', 'F01-basic.md', '-o', 'kraft.pdf', '--style', 'kraft'])
  const [white, kraft] = [await corner(join(docs, 'F01-basic.pdf')), await corner(join(docs, 'kraft.pdf'))]
  check('the paper color reaches the edge of the page', white === '#ffffff' && kraft !== '#ffffff', `${white} ${kraft}`)
  const a4 = await readPdf(join(docs, 'F01-basic.pdf'))
  await settings({ pageSize: 'letter' })
  mino(['export', 'F01-basic.md', '-o', 'letter.pdf'])
  const letter = await readPdf(join(docs, 'letter.pdf'))
  check('the paper size follows the settings', a4.width === 595 && a4.height === 842 && letter.width === 612 && letter.height === 792, JSON.stringify([a4.width, a4.height, letter.width, letter.height]))

  if (basename(command) === 'mino') {
    const link = join(root, 'mino-link')
    await symlink(command, link)
    check('works through a link', mino(['--version'], link).stdout.startsWith('mino ') && mino(['export', 'F01-basic.md', '-o', 'linked.html'], link).status === 0)
  }
  const left = (await readdir(temporary)).filter((name) => name.startsWith('mino-'))
  check('no temporary file is left', left.length === 0 && !(await readdir(docs)).some((name) => name.startsWith('.mino')), left.join(' '))
} finally {
  await rm(root, { recursive: true, force: true })
}
console.log(failures ? `${failures} check(s) failed` : 'All checks passed')
process.exitCode = failures ? 1 : 0
