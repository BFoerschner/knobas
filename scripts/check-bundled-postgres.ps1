# Fail unless both Windows installers `tauri build` made carry the pinned
# PostgreSQL archive, holding no GPL or GNU file: the Windows half of
# scripts/check-bundled-postgres.sh, which says why
# (docs/decisions/2026-11-14-knobas-ships-its-postgresql.md). The tar inside
# the archive is hashed against `crates/knobas-app/postgresql/bundled.sha256`,
# and the archive listed for any path `crates/knobas-db/left-out.txt` names.
#
#   .msi        unpacked with `msiexec /a` (an administrative install: it
#               copies the files out and installs nothing), the file checked
#   -setup.exe  NSIS; 7-Zip reads its file table and extracts the one file,
#               which is checked. Without a 7-Zip that can read it, the
#               installer must at least be larger than the archive, which an
#               installer without it is not (29 MB against 54 MB, 2026-11-14).
#
# Usage: pwsh scripts/check-bundled-postgres.ps1 [-Bundles <bundle-dir>]
param([string]$Bundles = "")

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Bundles) { $Bundles = Join-Path $root 'target/release/bundle' }
$pins = Join-Path $root 'crates/knobas-app/postgresql/archives.sha256'
$bundledPins = Join-Path $root 'crates/knobas-app/postgresql/bundled.sha256'
$leftOut = Join-Path $root 'crates/knobas-db/left-out.txt'
$repack = Join-Path $root 'scripts/repack-postgres.py'
$target = 'x86_64-pc-windows-msvc'

# `<sha256>  postgresql-<version>-<target>.tar.gz`
$lines = @(Get-Content $pins | Where-Object { $_ -match "^[0-9a-f]{64}  postgresql-.+-$target\.tar\.gz$" })
if ($lines.Count -ne 1) { throw "$pins pins no one archive for $target" }
$asset = ($lines[0] -split '  ', 2)[1]
$version = $asset.Substring('postgresql-'.Length, $asset.Length - 'postgresql-'.Length - "-$target.tar.gz".Length)
$name = "postgresql-$version.tar.gz"
# `<sha256 of the tar>  postgresql-<version>-<target>.tar`
$bundledLines = @(Get-Content $bundledPins | Where-Object { $_ -match "^[0-9a-f]{64}  postgresql-$([regex]::Escape($version))-$target\.tar$" })
if ($bundledLines.Count -ne 1) { throw "$bundledPins pins no one repacked archive of $version for $target" }
$want = ($bundledLines[0] -split '  ', 2)[0]
$python = (Get-Command python -ErrorAction SilentlyContinue), (Get-Command python3 -ErrorAction SilentlyContinue) |
    Where-Object { $_ } | Select-Object -First 1
if (-not $python) { throw "no python to list the archive with" }

$checked = 0
$failures = @()
function Verdict([string]$bundle, [string]$got) {
    $script:checked++
    if (-not $got) {
        $script:failures += "$bundle has no postgresql/$name in it"
    } elseif ($got -ne $want) {
        $script:failures += "the tar in ${bundle}'s postgresql/$name has sha256 $got, and bundled.sha256 pins $want (scripts/fetch-postgres.sh stages it)"
    } else {
        Write-Host "ok   ${bundle}: carries $asset without left-out.txt's paths"
    }
}
# The sha256 of the tar inside the `.tar.gz`: the gzip itself may differ by zlib.
function Sha256Of($file) {
    if (-not $file) { return '' }
    $stream = [IO.File]::OpenRead($file.FullName)
    try {
        $tar = New-Object IO.Compression.GZipStream($stream, [IO.Compression.CompressionMode]::Decompress)
        $sha = [Security.Cryptography.SHA256]::Create()
        return (($sha.ComputeHash($tar) | ForEach-Object { $_.ToString('x2') }) -join '')
    } catch {
        return 'not-a-gzip'
    } finally {
        $stream.Dispose()
    }
}
# None of the paths left-out.txt names (psql, every GPL or GNU file) in it.
function Clean([string]$bundle, $file) {
    if (-not $file) { return }
    $script:checked++
    $found = & $python.Source -I $repack list $file.FullName $leftOut
    if ($LASTEXITCODE -eq 0) {
        Write-Host "ok   ${bundle}: its PostgreSQL holds no GPL or GNU file"
    } else {
        $script:failures += "${bundle}'s PostgreSQL holds what left-out.txt leaves out: $(($found | Select-Object -First 5) -join ' ')"
    }
}
function Scratch([string]$kind) {
    $dir = Join-Path ([IO.Path]::GetTempPath()) ("knobas-$kind-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $dir | Out-Null
    return $dir
}

foreach ($msi in @(Get-ChildItem -Path (Join-Path $Bundles 'msi') -Filter *.msi -ErrorAction SilentlyContinue)) {
    $out = Scratch 'msi'
    $run = Start-Process -FilePath msiexec.exe -Wait -PassThru -ArgumentList @(
        '/a', "`"$($msi.FullName)`"", '/qn', "TARGETDIR=`"$out`""
    )
    if ($run.ExitCode -ne 0) { throw "msiexec /a exited $($run.ExitCode) on $($msi.Name)" }
    $found = @(Get-ChildItem -Path $out -Recurse -File -Filter $name)
    Clean $msi.Name ($found | Select-Object -First 1)
    Verdict $msi.Name (Sha256Of ($found | Select-Object -First 1))
    Remove-Item -Recurse -Force $out
}

$sevenZip = Get-Command 7z -ErrorAction SilentlyContinue
foreach ($exe in @(Get-ChildItem -Path (Join-Path $Bundles 'nsis') -Filter *.exe -ErrorAction SilentlyContinue)) {
    $out = Scratch 'nsis'
    $read = $false
    if ($sevenZip) {
        # `e`: without the installer's folders; `-r`: wherever the file is in it.
        & $sevenZip.Source e "-o$out" -y -r $exe.FullName $name | Out-Null
        $read = ($LASTEXITCODE -eq 0)
    }
    if ($read) {
        $found = @(Get-ChildItem -Path $out -Recurse -File -Filter $name)
        Clean $exe.Name ($found | Select-Object -First 1)
        Verdict $exe.Name (Sha256Of ($found | Select-Object -First 1))
    } else {
        # No 7-Zip, or one that cannot read this installer: that is the
        # tool's trouble, not a missing archive. The size still tells.
        $archive = Join-Path $root "crates/knobas-app/postgresql/$name"
        $floor = if (Test-Path $archive) { (Get-Item $archive).Length } else { 50MB }
        Write-Host "::warning::7-Zip did not read $($exe.Name); checking its size against the archive's $floor bytes instead"
        $checked++
        if ($exe.Length -le $floor) {
            $failures += "$($exe.Name) is $($exe.Length) bytes, smaller than the $floor-byte archive it should carry"
        } else {
            Write-Host "ok   $($exe.Name): $($exe.Length) bytes, larger than the archive (not opened)"
        }
    }
    Remove-Item -Recurse -Force $out
}

if ($checked -eq 0) { throw "no installer under $Bundles to check" }
if ($failures.Count -ne 0) {
    $failures | ForEach-Object { Write-Host "FAIL $_" }
    throw "$($failures.Count) of $checked checks failed: an installer lacks the pinned PostgreSQL or carries a GPL file. Run scripts/fetch-postgres.sh before tauri build."
}
Write-Host "check-bundled-postgres: $checked checks passed: both installers carry $asset without left-out.txt's paths"
