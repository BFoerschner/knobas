# Fail unless the Windows executable `tauri build` made reserves 8 MB of stack
# for its main thread, as Linux and the Mac give theirs
# (docs/decisions/2026-11-19-a-search-fits-the-windows-main-thread.md, #3121).
#
# `crates/knobas-app/build.rs` asks the linker for it. Nothing else notices when
# that goes missing: the executable builds and starts with the linker's default
# of 1 MB, and ends with 0xc00000fd once a command's future is large enough.
#
# Reads `SizeOfStackReserve` from the executable's own PE header, so it needs
# neither Visual Studio's dumpbin nor the program to run.
#
# Usage: pwsh scripts/check-main-stack.ps1 [-Exe <path>]
param([string]$Exe = "")

$ErrorActionPreference = 'Stop'
# The same number as `MAIN_STACK` in crates/knobas-app/build.rs.
$want = 8MB
if (-not $Exe) { $Exe = Join-Path (Split-Path -Parent $PSScriptRoot) 'target/release/knobas-app.exe' }
$Exe = (Resolve-Path -LiteralPath $Exe).Path

$reader = New-Object IO.BinaryReader([IO.File]::OpenRead($Exe))
try {
    function ReadAt([long]$offset, [int]$bytes) {
        $reader.BaseStream.Position = $offset
        $read = $reader.ReadBytes($bytes)
        if ($read.Length -ne $bytes) { throw "$Exe ends before byte $($offset + $bytes): no whole PE header" }
        return , $read
    }
    if ([BitConverter]::ToUInt16((ReadAt 0 2), 0) -ne 0x5A4D) { throw "$Exe does not begin as an executable (MZ)" }
    $pe = [BitConverter]::ToUInt32((ReadAt 0x3C 4), 0)
    if ([BitConverter]::ToUInt32((ReadAt $pe 4), 0) -ne 0x4550) { throw "$Exe has no PE header at $pe" }
    # Past the signature (4 bytes) and the file header (20).
    $optional = $pe + 24
    $magic = [BitConverter]::ToUInt16((ReadAt $optional 2), 0)
    if ($magic -ne 0x20B) { throw ("{0} is no 64-bit executable (PE32+): magic 0x{1:x}" -f $Exe, $magic) }
    $reserve = [BitConverter]::ToUInt64((ReadAt ($optional + 72) 8), 0)
} finally {
    $reader.Dispose()
}

if ($reserve -ne $want) {
    Write-Host "::error::$Exe reserves $reserve bytes of stack for its main thread, not $want. crates/knobas-app/build.rs links it with /STACK."
    exit 1
}
Write-Host "check-main-stack: $Exe reserves $reserve bytes of stack for its main thread"
