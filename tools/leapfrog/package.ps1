<#
  larp-leapfrog: the release zip, with the same layout as Clancy's (tools\package.ps1 makes the folder).

  Usage (after: cargo build --locked --release -p clancy -p clancy-launcher):
    powershell -ExecutionPolicy Bypass -File tools\leapfrog\package.ps1 -Dist <empty folder> [-LauncherName "larp-leapfrog Launcher.exe"] [-Name <zip name without .zip>]

  The only packaging script of the fork (it replaces Fase 1's tools\package_zip.ps1): the local release
  and .github\workflows\build.yml / release.yml use it. -Name defaults to larp-leapfrog-<VERSION>; CI
  builds of a branch add the commit (larp-leapfrog-<VERSION>-<sha8>).

  Writes <Dist>\larp-leapfrog-<VERSION>\ (the folder), <Dist>\larp-leapfrog-<VERSION>.zip (its files at
  the zip's root, '/' separators, as Clancy's) and <Dist>\larp-leapfrog-<VERSION>.zip.sha256
  ("<hash>  <file>"). Fails if a .dll or anything of a player's (data, cache, logs, launcher.ini,
  clancy-fork.env) is in the folder: no third-party binary ships (Agility SDK, FSR, DLSS are
  downloaded by the launcher).
#>
param([Parameter(Mandatory = $true)][string]$Dist, [string]$LauncherName = 'larp-leapfrog Launcher.exe', [string]$Name)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path))
$version = ([IO.File]::ReadAllText((Join-Path $repo 'VERSION'))).Trim()
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "VERSION '$version' is not X.Y.Z (the launcher's update check needs it)" }
$name = if ($Name) { $Name } else { "larp-leapfrog-$version" }
if ($name -notmatch '^[A-Za-z0-9._-]+$') { throw "-Name '$name': letters, digits, '.', '_', '-' only" }
New-Item -ItemType Directory -Force $Dist | Out-Null
$Dist = (Resolve-Path -LiteralPath $Dist).Path
$out = Join-Path $Dist $name
if (Test-Path -LiteralPath $out) { throw "$out exists: give an empty -Dist" }

& (Join-Path $repo 'tools\package.ps1') -Out $out
if (-not $?) { throw 'tools\package.ps1 failed' }

# The launcher's name (the launcher's own commit decides it; Clancy.cmd opens it).
if ($LauncherName -ne 'Clancy Launcher.exe') {
    Rename-Item -LiteralPath (Join-Path $out 'Clancy Launcher.exe') -NewName $LauncherName
    $cmd = "@echo off`r`nrem Opens the launcher ($LauncherName beside this file).`r`nstart `"`" `"%~dp0$LauncherName`" %*`r`n"
    [IO.File]::WriteAllText((Join-Path $out 'Clancy.cmd'), $cmd)
}

# [fork, frente shaders] The opt-in replacements (shaders\replace-fork, compiled by build.rs into
# target\shader-replace-fork) beside the layer's own: used only for the hashes CLANCY_FORK_REPLACE names.
$forkReplace = Join-Path $repo 'target\shader-replace-fork'
if (Test-Path -LiteralPath $forkReplace) {
    Copy-Item -LiteralPath $forkReplace -Destination (Join-Path $out 'bin\shader-replace-fork') -Recurse
}
# The per-program card time tools (docs\LEAD_SHADERS.md): ranking script and how to run it.
$perfTools = Join-Path $repo 'tools\leapfrog\shaders'
if (Test-Path -LiteralPath $perfTools) {
    New-Item -ItemType Directory -Force (Join-Path $out 'perf') | Out-Null
    Copy-Item -Path (Join-Path $perfTools '*') -Destination (Join-Path $out 'perf') -Recurse
}

# The fork's marker: the launcher updates only a folder that has it, from a zip whose marker is the release's.
[IO.File]::WriteAllText((Join-Path $out 'LEAPFROG_VERSION'), "$version`r`n")

# README.txt: leapfrog's note on top of Clancy's.
$top = [IO.File]::ReadAllText((Join-Path $repo 'tools\leapfrog\README-leapfrog.txt')) -replace 'VERSION_HERE', $version
$readme = Join-Path $out 'README.txt'
[IO.File]::WriteAllText($readme, ($top -replace "`r?`n", "`r`n") + [IO.File]::ReadAllText($readme))

# [frente medicion] The measuring tools beside the game (docs/LEAD_MEDICION.md): py -3 tools\leapfrog_analisis.py ...
$tools = Join-Path $out 'tools'
New-Item -ItemType Directory -Force $tools | Out-Null
foreach ($f in 'leapfrog_analisis.py', 'bench_resumen.py', 'bench_ruta.md', 'leapfrog\sesion_larga.py') {
    Copy-Item -LiteralPath (Join-Path $repo "tools\$f") -Destination $tools
}

# Nothing that must not ship.
$bad = Get-ChildItem -LiteralPath $out -Recurse -File | Where-Object {
    $_.Extension -ieq '.dll' -or $_.Name -ieq 'clancy-fork.env' -or $_.Name -ieq 'launcher.ini'
}
$badDirs = 'data', 'cache', 'logs', 'backups' | Where-Object { Test-Path -LiteralPath (Join-Path $out $_) }
if ($bad -or $badDirs) { throw "must not ship: $($bad.FullName) $badDirs" }
foreach ($f in 'bin\clancy.exe', $LauncherName, 'VERSION', 'LEAPFROG_VERSION', 'LICENSE', 'NOTICE', 'README.txt', 'Clancy.cmd', 'bin\shader-replace') {
    if (-not (Test-Path -LiteralPath (Join-Path $out $f))) { throw "missing $f" }
}
# build.rs compiles shaders\replace into target\shader-replace: an empty folder means it did not.
$shaders = @(Get-ChildItem -LiteralPath (Join-Path $out 'bin\shader-replace') -File -Recurse).Count
if ($shaders -lt 1) { throw 'bin\shader-replace is empty: build.rs compiled no replacement shaders' }

# The zip: files only, at its root, '/' separators (as Clancy's zips).
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = Join-Path $Dist "$name.zip"
$stream = [IO.File]::Open($zip, [IO.FileMode]::CreateNew)
$archive = New-Object IO.Compression.ZipArchive($stream, [IO.Compression.ZipArchiveMode]::Create)
try {
    Get-ChildItem -LiteralPath $out -Recurse -File | Sort-Object FullName | ForEach-Object {
        $rel = $_.FullName.Substring($out.Length + 1).Replace('\', '/')
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $_.FullName, $rel, [IO.Compression.CompressionLevel]::Optimal)
    }
} finally {
    $archive.Dispose()
    $stream.Dispose()
}
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
[IO.File]::WriteAllText("$zip.sha256", "$hash  $name.zip`n")
$count = (Get-ChildItem -LiteralPath $out -Recurse -File).Count
"Ready: $zip ($count files, $shaders replacement shaders)"
"SHA-256: $hash"
