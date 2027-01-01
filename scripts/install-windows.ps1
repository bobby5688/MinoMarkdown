# Windows counterpart of install.sh. Keep ASCII for Windows PowerShell 5.1.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root
$keepBuild = $false
$dryRun = $false
foreach ($option in $args) {
    switch ($option) {
        '--keep-build' { $keepBuild = $true }
        '--dry-run' { $dryRun = $true }
        { $_ -in '--help', '-h', '/?' } {
            Write-Host 'Usage: install.bat [--keep-build] [--dry-run]'
            Write-Host 'Build, install or update Mino for this user, open it, then clean Windows build output.'
            Write-Host '  --keep-build   Keep the installer, dist and build caches.'
            Write-Host '  --dry-run      Show the plan without building, closing Mino or changing files.'
            exit 0
        }
        default { [Console]::Error.WriteLine("Unknown option: $option"); exit 2 }
    }
}

# NSIS restores this per-user directory, including a custom choice from an earlier install.
function Get-MinoInstallDirectory {
    $key = Get-Item -LiteralPath 'HKCU:\Software\mino\Mino' -ErrorAction SilentlyContinue
    $dir = if ($key) { $key.GetValue('') }
    if (!$dir) { $dir = Join-Path $env:LOCALAPPDATA 'Mino' }
    return [IO.Path]::GetFullPath($dir)
}

function Close-MinoNormally([string]$target) {
    $deadline = [DateTime]::UtcNow.AddSeconds(120)
    $asked = @{}
    while ($true) {
        $running = Get-Process -Name 'mino-markdown' -ErrorAction SilentlyContinue |
            Where-Object { $_.Path -eq $target }
        if (!$running) { return }
        if ([DateTime]::UtcNow -ge $deadline) { throw 'Mino is still running. Installation cancelled.' }
        foreach ($app in $running) {
            $handle = $app.MainWindowHandle
            if ($handle -ne 0 -and !$asked.ContainsKey($handle)) {
                Write-Host 'Please save or discard changes in Mino when prompted.'
                if ($app.CloseMainWindow()) { $asked[$handle] = $true }
            }
        }
        Start-Sleep -Seconds 1
    }
}

# Remove only the desktop build directories under this checkout. Do not follow junctions.
function Clear-MinoBuildOutput([string]$relative) {
    $path = $root
    foreach ($part in $relative.Split('\')) {
        $path = Join-Path $path $part
        if (!(Test-Path -LiteralPath $path)) { return }
        $item = Get-Item -LiteralPath $path -Force
        if (!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Unexpected build directory: $path"
        }
    }
    if ($item.FullName -ne (Join-Path $root $relative)) { throw "Unexpected path: $path" }
    if (Get-ChildItem -LiteralPath $path -Force -Recurse -Attributes ReparsePoint | Select-Object -First 1) {
        throw "Skipping directory containing links: $path"
    }
    Remove-Item -LiteralPath $item.FullName -Recurse -Force
}

$version = (Get-Content -Raw -Encoding UTF8 -LiteralPath 'src-tauri\tauri.conf.json' | ConvertFrom-Json).version
$release = Join-Path $root 'src-tauri\target\release'
$setup = Join-Path $release "bundle\nsis\Mino_$($version)_x64-setup.exe"
$built = Join-Path $release 'mino-markdown.exe'
$installDir = Get-MinoInstallDirectory
$target = Join-Path $installDir 'mino-markdown.exe'
$outputs = 'dist', 'src-tauri\target', 'src-tauri\gen\schemas', 'node_modules\.vite', 'node_modules\.vite-temp'
foreach ($relative in $outputs) {
    if ($target.StartsWith((Join-Path $root "$relative\"), [StringComparison]::OrdinalIgnoreCase)) {
        throw "Mino is installed inside build output: $target"
    }
}
Write-Host "Mino $version | build.ps1 -> $setup -> $target"
if ($dryRun) {
    if (!$keepBuild) { Write-Host "Clean after launch: $($outputs -join ', ')" }
    exit 0
}

Write-Host '[1/4] Building the Windows release'
$started = [DateTime]::UtcNow
& (Join-Path $root 'build.ps1')
if ($LASTEXITCODE -ne 0) { throw 'Build failed. Installation cancelled.' }
$installer = Get-Item -LiteralPath $setup
if ($installer.LastWriteTimeUtc -lt $started -or $installer.VersionInfo.ProductName -ne 'Mino' -or
    $installer.VersionInfo.ProductVersion -ne $version -or (Get-Item -LiteralPath $built).VersionInfo.ProductVersion -ne $version) {
    throw 'Expected a fresh Mino installer and matching release binary.'
}
$expected = (Get-FileHash -LiteralPath $built -Algorithm SHA256).Hash

Write-Host '[2/4] Installing for the current user'
Close-MinoNormally $target
$backup = $null
if (Test-Path -LiteralPath $target -PathType Leaf) {
    $backup = "$target.previous.$([Guid]::NewGuid())"
    [IO.File]::Copy($target, $backup)
}
try {
    # /UPDATE also replaces same-version builds without uninstalling first.
    $result = Start-Process -FilePath $setup -ArgumentList '/S', '/UPDATE' -WindowStyle Hidden -Wait -PassThru
    if ($result.ExitCode -ne 0) { throw "Setup exited with code $($result.ExitCode)." }
    if ((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -ne $expected) {
        throw 'Installed executable does not match this build.'
    }
} catch {
    if ($backup) {
        Write-Warning "Restoring the previous executable from $backup"
        [IO.File]::Copy($backup, $target, $true)
        Remove-Item -LiteralPath $backup
    }
    throw
}
if ($backup) { Remove-Item -LiteralPath $backup -ErrorAction Continue }

Write-Host '[3/4] Opening Mino'
Start-Process -FilePath $target -WorkingDirectory $installDir
if (!$keepBuild) {
    Write-Host '[4/4] Cleaning Windows build output'
    foreach ($relative in $outputs) {
        try { Clear-MinoBuildOutput $relative } catch { Write-Warning $_.Exception.Message }
    }
}
Write-Host "Installed Mino $version at $target"
