import { spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, unlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

// No real installer, registry writes, process management or build tools in this fixture.
describe.skipIf(process.platform !== 'win32')('Windows one-click install', () => {
  let dir: string
  const file = (path: string) => join(dir, path)
  const run = (scenario: string, ...options: string[]) => spawnSync('powershell.exe',
    ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', file('driver.ps1'), ...options],
    { cwd: dir, env: { ...process.env, SCENARIO: scenario, LOCALAPPDATA: file('local') }, encoding: 'utf8', windowsHide: true, timeout: 10000 })

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), 'mino install '))
    for (const folder of ['scripts', 'local/Mino', 'dist', 'node_modules/.vite', 'src-tauri/target/release/bundle/nsis']) {
      mkdirSync(file(folder), { recursive: true })
    }
    copyFileSync('install.bat', file('install.bat'))
    copyFileSync('scripts/install-windows.ps1', file('scripts/install-windows.ps1'))
    writeFileSync(file('src-tauri/tauri.conf.json'), '{"version":"1.2.3"}')
    writeFileSync(file('local/Mino/mino-markdown.exe'), 'old')
    writeFileSync(file('driver.ps1'), String.raw`
function Get-Item($LiteralPath) {
    if ($LiteralPath -like 'HKCU:*') { return }
    $entry = Microsoft.PowerShell.Management\Get-Item -LiteralPath $LiteralPath -Force
    if ($entry.Extension -eq '.exe') {
        return [pscustomobject]@{ LastWriteTimeUtc = $entry.LastWriteTimeUtc
            VersionInfo = @{ ProductName = 'Mino'; ProductVersion = '1.2.3' } }
    }
    return $entry
}
function Get-Process {
    if ($env:SCENARIO -ne 'running' -or (Test-Path -LiteralPath 'closed')) { return }
    $app = [pscustomobject]@{ Path = $target; MainWindowHandle = [IntPtr]42 }
    $app | Add-Member ScriptMethod CloseMainWindow {
        [IO.File]::WriteAllText((Join-Path $root 'closed'), 'yes')
        return $true
    }
    return $app
}
function Start-Process($FilePath, $ArgumentList, [switch]$Wait) {
    if ($FilePath -eq $setup) {
        if ($env:SCENARIO -eq 'running' -and !(Test-Path -LiteralPath 'closed')) { throw 'App still open' }
        if (!$Wait -or ($ArgumentList -join ' ') -ne '/S /UPDATE') { throw 'Wrong NSIS options' }
        [IO.File]::WriteAllText($target, 'wrong')
        if ($env:SCENARIO -eq 'failed') { return @{ ExitCode = 7 } }
        if ($env:SCENARIO -ne 'mismatch') { [IO.File]::Copy($built, $target, $true) }
        return @{ ExitCode = 0 }
    }
    if ($FilePath -ne $target) { throw 'Wrong launch path' }
    [IO.File]::WriteAllText((Join-Path $root 'launched'), 'yes')
}
& "$PSScriptRoot\scripts\install-windows.ps1" @args
`)
    writeFileSync(file('build.ps1'), String.raw`
if ($target -ne (Join-Path $PSScriptRoot 'local\Mino\mino-markdown.exe')) { throw 'Unexpected target' }
if ($env:SCENARIO -eq 'build-error') { throw 'Build failed' }
[IO.File]::WriteAllText($built, 'new')
[IO.File]::WriteAllText($setup, 'dummy')
if ($env:SCENARIO -eq 'stale') { [IO.File]::SetLastWriteTimeUtc($setup, [DateTime]::UtcNow.AddDays(-1)) }
$global:LASTEXITCODE = 0
`)
  })

  afterEach(() => rmSync(dir, { recursive: true, force: true }))

  it('supports preview and returns a nonzero status for unknown options', () => {
    const bat = (arg: string) => spawnSync('cmd.exe', ['/d', '/c', 'install.bat', arg], { cwd: dir, windowsHide: true, encoding: 'utf8' })
    expect(bat('--dry-run').status).toBe(0)
    expect(bat('--help').stdout).toContain('Usage:')
    expect(bat('--unknown').status).toBe(2)
    expect(existsSync(file('launched'))).toBe(false)
  })

  it.each([true, false])('updates the binary and launches it, keep-build=%s', keep => {
    const result = run('ok', ...(keep ? ['--keep-build'] : []))
    expect(result.status, result.stderr).toBe(0)
    expect(readFileSync(file('local/Mino/mino-markdown.exe'), 'utf8')).toBe('new')
    expect(existsSync(file('launched'))).toBe(true)
    expect(existsSync(file('node_modules'))).toBe(true)
    for (const folder of ['dist', 'src-tauri/target', 'node_modules/.vite']) expect(existsSync(file(folder))).toBe(keep)
  })

  it.each(['fresh', 'running'])('installs and launches for a %s app', scenario => {
    if (scenario === 'fresh') unlinkSync(file('local/Mino/mino-markdown.exe'))
    const result = run(scenario)
    expect(result.status, result.stderr).toBe(0)
    expect(existsSync(file('closed'))).toBe(scenario === 'running')
    expect(existsSync(file('launched'))).toBe(true)
    expect(readFileSync(file('local/Mino/mino-markdown.exe'), 'utf8')).toBe('new')
  })

  it.each(['failed', 'mismatch', 'build-error', 'stale'])('preserves the previous app on %s', scenario => {
    const result = run(scenario)
    expect(result.status).toBe(1)
    expect(readFileSync(file('local/Mino/mino-markdown.exe'), 'utf8')).toBe('old')
    expect(existsSync(file('launched'))).toBe(false)
    expect(existsSync(file('dist'))).toBe(true)
  })
})
