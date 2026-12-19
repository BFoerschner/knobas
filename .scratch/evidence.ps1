# #3121: what the executable's header says, what a 4 MB use of the stack does, and what the started app has.
param([string]$Leg, [long]$Reserve)
$ErrorActionPreference = 'Stop'
$ev = $PSScriptRoot
$check = Join-Path $ev '../scripts/check-main-stack.ps1'
$exe = (Resolve-Path target/release/knobas-app.exe).Path
New-Item -ItemType Directory -Force out | Out-Null
$script:red = 0; $script:ran = 0
function Part([string]$what) { $script:ran++; Write-Host "== part $($script:ran) ($Leg): $what" }
function Bad([string]$what) { $script:red = 1; Write-Host "NOT AS EXPECTED: $what" }
function Check([string]$path) {
    # In a process of its own, so its exit code is what a workflow step would see.
    $said = (& pwsh -NoProfile -File $check -Exe $path 2>&1 | Out-String); $code = $LASTEXITCODE
    Write-Host "exit $code`n$said"
    $n = if ($said -match 'reserves (\d+) bytes') { [long]$Matches[1] } else { -1 }
    return @{ code = $code; reserve = $n }
}
$passes = ($Reserve -eq 8MB)

Part "the check on the executable tauri build made"
$got = Check $exe
if ($got.reserve -ne $Reserve) { Bad "reserve $($got.reserve), expected $Reserve" }
if (($got.code -eq 0) -ne $passes) { Bad "exit $($got.code)" }

Part "the check on the executable inside the installer"
$setup = @(Get-ChildItem target/release/bundle/nsis/*.exe); $inside = Join-Path $env:RUNNER_TEMP "inside-$Leg"
if ($setup.Count -ne 1) { Bad "$($setup.Count) installers" } else {
    & 7z e "-o$inside" -y -r $setup[0].FullName knobas-app.exe | Out-Null
    $shipped = @(Get-ChildItem $inside -Filter knobas-app.exe -ErrorAction SilentlyContinue)
    if ($shipped.Count -ne 1) { Bad "no knobas-app.exe in $($setup[0].Name)" } else {
        $in = Check $shipped[0].FullName
        if ($in.reserve -ne $Reserve) { Bad "the installer's executable reserves $($in.reserve)" }
    }
}

Part "a probe that uses 4 MB on its main thread, linked with the app's reserve ($($got.reserve))"
& rustc --edition 2024 -O -C "link-arg=/STACK:$($got.reserve)" -o "$env:RUNNER_TEMP/probe.exe" (Join-Path $ev 'probe.rs')
if ($LASTEXITCODE -ne 0) { Bad "the probe did not build" } else {
    $said = (& "$env:RUNNER_TEMP/probe.exe" 2>&1 | Out-String); $code = $LASTEXITCODE
    Write-Host ("exit 0x{0:x8}`n{1}" -f $code, $said)
    if ($passes) { if ($code -ne 0 -or $said -notmatch 'ALIVE') { Bad "the probe died" } }
    elseif ($code -ne -1073741571) { Bad "the probe should end with 0xc00000fd" }
}

Part "the app, started once"
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class MainStack {
    [StructLayout(LayoutKind.Sequential)] struct Info { public int Exit; public IntPtr Teb, Pid, Tid, Affinity; public int Prio, Base; }
    [DllImport("ntdll.dll")] static extern int NtQueryInformationThread(IntPtr t, int c, ref Info i, int n, IntPtr r);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr OpenThread(uint a, bool b, uint id);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr OpenProcess(uint a, bool b, uint id);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool ReadProcessMemory(IntPtr p, IntPtr at, byte[] to, IntPtr n, out IntPtr read);
    static long At(IntPtr p, long at) {
        var to = new byte[8]; IntPtr read;
        if (!ReadProcessMemory(p, new IntPtr(at), to, new IntPtr(8), out read)) throw new Exception("ReadProcessMemory " + Marshal.GetLastWin32Error());
        return BitConverter.ToInt64(to, 0);
    }
    // StackBase (TEB + 0x8) less DeallocationStack (TEB + 0x1478): the whole reservation.
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
    // The thread that owns the app's window, which on Windows is the one its event loop runs on.
    public static uint OwnerOf(IntPtr w) { uint pid; return GetWindowThreadProcessId(w, out pid); }
    public static long Of(uint pid, uint tid) {
        var t = OpenThread(0x40, false, tid); var p = OpenProcess(0x410, false, pid); var i = new Info();
        if (t == IntPtr.Zero || p == IntPtr.Zero) throw new Exception("open " + Marshal.GetLastWin32Error());
        int s = NtQueryInformationThread(t, 0, ref i, Marshal.SizeOf(i), IntPtr.Zero);
        if (s != 0) throw new Exception("NtQueryInformationThread 0x" + s.ToString("x"));
        return At(p, i.Teb.ToInt64() + 0x8) - At(p, i.Teb.ToInt64() + 0x1478);
    }
}
'@
$listen = Start-Process node -ArgumentList (Join-Path $ev 'ask.mjs') -NoNewWindow -PassThru -RedirectStandardOutput "$PWD/out/asks.txt"; $null = $listen.Handle
$app = Start-Process -FilePath $exe -PassThru; $null = $app.Handle; $began = Get-Date
$window = $null
while (((Get-Date) - $began).TotalSeconds -lt 30 -and -not $app.HasExited) {
    $app.Refresh()
    if (-not $window -and $app.MainWindowHandle -ne [IntPtr]::Zero) {
        $window = "`"$($app.MainWindowTitle)`" after $([int]((Get-Date) - $began).TotalSeconds) s"
    }
    Start-Sleep -Milliseconds 500
}
if ($app.HasExited) { Bad ("the app ended with 0x{0:x8} within 30 s" -f $app.ExitCode) } else {
    Write-Host "ALIVE after 30 s, pid $($app.Id); window: $(if ($window) { $window } else { 'none seen' })"
    Write-Host "WebView2 processes: $(@(Get-Process msedgewebview2 -ErrorAction SilentlyContinue).Count)"
    $main = $app.Threads | Sort-Object StartTime | Select-Object -First 1
    $owner = [MainStack]::OwnerOf($app.MainWindowHandle)
    Write-Host "first thread $($main.Id), the window's thread $owner"
    if ($owner -ne $main.Id) { Bad "the first thread is not the one that owns the window" }
    $has = [MainStack]::Of([uint32]$app.Id, [uint32]$main.Id)
    Write-Host "MAIN THREAD of the running app ($($main.Id)): $has bytes of stack reserved"
    if ($has -ne $Reserve) { Bad "the running main thread has $has, expected $Reserve" }
    # A smoke test, the same on both legs (the searches are boxed on both): the launcher's own command answers.
    while (-not $listen.HasExited -and -not $app.HasExited) { Start-Sleep -Milliseconds 500 }
    if (-not $listen.WaitForExit(5000)) { Stop-Process -Id $listen.Id -Force; $asked = 9 } else { $asked = $listen.ExitCode }
    Write-Host "ask.mjs: exit $asked"
    if ($asked -ne 0) { Bad "the search was not answered (ask.mjs $asked)" }
    if ($app.WaitForExit(5000)) { Bad ("the app ended with 0x{0:x8} at the search" -f $app.ExitCode) } else { Write-Host "ALIVE after the asks" }
    try {
        Add-Type -AssemblyName System.Windows.Forms, System.Drawing
        $b = [Windows.Forms.SystemInformation]::VirtualScreen; $shot = New-Object Drawing.Bitmap $b.Width, $b.Height
        [Drawing.Graphics]::FromImage($shot).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size); $shot.Save("$PWD/out/screen.png")
    } catch { Write-Host "no picture: $_" }
    $null = $app.CloseMainWindow()
    if (-not $app.WaitForExit(30000)) { Write-Host "still there 30 s after its window was closed; stopped by its pid"; Stop-Process -Id $app.Id -Force }
    else { Write-Host ("closed by its window, exit 0x{0:x8}" -f $app.ExitCode) }
}
if (-not $listen.HasExited) { Stop-Process -Id $listen.Id -Force; $listen.WaitForExit() }
Write-Host '-- what was asked and answered'
Get-Content out/asks.txt
$logs = Join-Path $env:LOCALAPPDATA 'dev.knobas.desktop/logs'
Write-Host "-- the app's log"
Get-ChildItem $logs -File -ErrorAction SilentlyContinue | ForEach-Object { Copy-Item $_.FullName out/; Get-Content $_.FullName -TotalCount 60 }

if ($script:ran -ne 4) { Bad "$($script:ran) parts ran" }
Write-Host "== ${Leg}: $($script:ran) of 4 parts ran, all $(if ($script:red) { 'NOT AS EXPECTED' } else { 'as expected' })"
exit $script:red
