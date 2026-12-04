<#
.SYNOPSIS
  Memory gate for the resident mode: idle, picker shown, after close + trim, after N open/close cycles.

.DESCRIPTION
  Runs the release exe against a temporary APPDATA (a copy of %APPDATA%\BrowserSelectorRust with
  AlwaysResidentInTray=true, DefaultDelay=0 and no URL rules), so no browser can be launched and
  the real settings are untouched. Each cycle starts a second process with a URL (which forwards it
  to the resident one), waits for the picker window, then closes it with WM_CLOSE.
  Nothing presses Enter, so no browser is started.

.EXAMPLE
  .\scripts\measure-memory.ps1 -Cycles 100

.EXAMPLE
  .\scripts\measure-memory.ps1 -Window Settings -Cycles 20   # settings window instead of the picker
#>
param(
    [string]$Exe = (Join-Path $PSScriptRoot '..\target\release\browser-selector.exe'),
    [int]$Cycles = 100,
    [int]$SampleEvery = 10,
    # Which window to open and close each cycle (the settings window is found by its English title).
    [ValidateSet('Picker', 'Settings')][string]$Window = 'Picker'
)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
$WindowTitle = if ($Window -eq 'Settings') { 'Settings' } else { 'BrowserSelector' }
$OpenArgs = if ($Window -eq 'Settings') { '--settings' } else { 'https://measure.invalid/1' }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Native {
    [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr process, uint flags);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

    delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr lParam);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder s, int max);

    // The window is the visible top-level window with this title (Process.MainWindowHandle
    // would return winit's hidden helper window instead).
    public static IntPtr FindWindowOf(uint pid, string wanted) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            var title = new StringBuilder(64); GetWindowText(h, title, 64);
            if (p == pid && IsWindowVisible(h) && title.ToString() == wanted) { found = h; return false; }
            return true;
        }, IntPtr.Zero);
        return found;
    }
}
'@

# ---- temporary APPDATA with resident mode on and nothing that could launch a browser
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("bs-measure-" + [guid]::NewGuid().ToString('N'))
$settingsDir = Join-Path $tmp 'BrowserSelectorRust'
New-Item -ItemType Directory -Path $settingsDir | Out-Null
$real = Join-Path $env:APPDATA 'BrowserSelectorRust'
if (Test-Path $real) {
    Get-ChildItem $real -File | Where-Object Extension -eq '.json' | Copy-Item -Destination $settingsDir
}
$appFile = Join-Path $settingsDir 'appsettings.json'
# Minimal appsettings (everything else defaults). Written without a BOM (serde_json rejects one,
# which Windows PowerShell 5.1's `Set-Content -Encoding UTF8` would add).
[IO.File]::WriteAllText($appFile, '{"AlwaysResidentInTray": true, "DefaultDelay": 0, "RegisterProtocol": false}')
[IO.File]::WriteAllText((Join-Path $settingsDir 'urlrules.json'), '[]')       # no rule can match

function Get-Sample([System.Diagnostics.Process]$p, [string]$label, [bool]$withPrivateWs = $false) {
    $p.Refresh()
    $pws = $null
    if ($withPrivateWs) {
        $pws = (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$($p.Id)").WorkingSetPrivate / 1MB
    }
    [pscustomobject]@{
        State        = $label
        'Private MB' = [math]::Round($p.PrivateMemorySize64 / 1MB, 2)
        'PrivWS MB'  = if ($null -ne $pws) { [math]::Round($pws, 2) } else { '' }
        'WS MB'      = [math]::Round($p.WorkingSet64 / 1MB, 2)
        Handles      = $p.HandleCount
        GDI          = [Native]::GetGuiResources($p.Handle, 0)
        USER         = [Native]::GetGuiResources($p.Handle, 1)
        Threads      = $p.Threads.Count
    }
}

function Wait-Window([System.Diagnostics.Process]$p, [bool]$present) {
    for ($i = 0; $i -lt 300; $i++) {
        if (([Native]::FindWindowOf([uint32]$p.Id, $WindowTitle) -ne [IntPtr]::Zero) -eq $present) { return }
        Start-Sleep -Milliseconds 10
    }
    throw "timeout waiting for window present=$present"
}

$oldAppData = $env:APPDATA
$env:APPDATA = $tmp
$proc = $null
$rows = @()
try {
    # --silent: resident, tray only, no picker
    $proc = Start-Process $Exe -ArgumentList '--silent' -PassThru
    Start-Sleep -Seconds 3
    if ($proc.HasExited) { throw "exe exited immediately (exit code $($proc.ExitCode))" }
    $rows += Get-Sample $proc 'idle (3 s after start)' $true

    for ($i = 1; $i -le $Cycles; $i++) {
        Start-Process $Exe -ArgumentList $OpenArgs -Wait   # forwards the command line to the resident process
        Wait-Window $proc $true
        if ($i -eq 1) {
            Start-Sleep -Milliseconds 500
            $rows += Get-Sample $proc "$Window shown" $true
        }
        [void][Native]::PostMessage([Native]::FindWindowOf([uint32]$proc.Id, $WindowTitle), 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) # WM_CLOSE
        Wait-Window $proc $false
        if ($i -eq 1) {
            Start-Sleep -Milliseconds 500
            $rows += Get-Sample $proc 'after close + trim (1st)' $true
        }
        if ($i % $SampleEvery -eq 0) {
            Start-Sleep -Milliseconds 300
            $rows += Get-Sample $proc "after $i cycles" ($i -eq $Cycles)
        }
    }
} finally {
    $env:APPDATA = $oldAppData
    if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}

$rows | Format-Table -AutoSize
$a = $rows | Where-Object State -eq "after $SampleEvery cycles"
$z = $rows | Where-Object State -eq "after $Cycles cycles"
if ($a -and $z -and $a -ne $z) {
    "Growth from cycle $SampleEvery to cycle ${Cycles}: Private {0:+0.00;-0.00;0} MB, Handles {1:+0;-0;0}, GDI {2:+0;-0;0}, USER {3:+0;-0;0}" -f `
        ($z.'Private MB' - $a.'Private MB'), ($z.Handles - $a.Handles), ($z.GDI - $a.GDI), ($z.USER - $a.USER)
}

