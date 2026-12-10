# Memory report for the EasyCPTrans process tree.
#
# EasyCPTrans spawns WebView2 children (browser, renderer, GPU, utility), and the
# renderer is usually the largest consumer. Task Manager's per-process numbers
# therefore hide most of the footprint; this script walks the child tree by
# parent PID and reports working set, private bytes and peak working set for
# every process, plus the total.
#
# Usage (from the repository root):
#   powershell -ExecutionPolicy Bypass -File scripts/memory-report.ps1
#   powershell -ExecutionPolicy Bypass -File scripts/memory-report.ps1 -Launch -TextCopies 20 -ImageCopies 3 -HideAfterSettle
#   powershell -ExecutionPolicy Bypass -File scripts/memory-report.ps1 -Launch -JsonOut memory.json
#
# -Launch starts the app first and stops it afterwards (unless -KeepRunning).
# -HideAfterSettle measures twice: with the panel visible, then after focus goes
# back to the desktop so the app hides itself and runs its trim (WebView2 target
# level Low + EmptyWorkingSet), which is the state the app idles in.
# Clipboard workload: -TextCopies N sets N clipboard texts, -ImageCopies N sets a
# generated 1920x1080 screenshot N times (the auto-OCR path, the heaviest
# operation in the app).
param(
    [string]$ExePath = "",
    [switch]$Launch,
    [int]$SettleSeconds = 15,
    [switch]$HideAfterSettle,
    [int]$TextCopies = 0,
    [int]$ImageCopies = 0,
    [switch]$KeepRunning,
    [string]$JsonOut = ""
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

function Resolve-Exe {
    param([string]$Preferred)
    if ($Preferred -ne "") {
        if (-not (Test-Path $Preferred)) { throw "Executable not found: $Preferred" }
        return (Resolve-Path $Preferred).Path
    }
    foreach ($candidate in @(
            "src-tauri/target/release/easycptrans.exe",
            "src-tauri/target/debug/easycptrans.exe")) {
        if (Test-Path $candidate) { return (Resolve-Path $candidate).Path }
    }
    throw "No easycptrans.exe found. Build first: cargo build --manifest-path src-tauri/Cargo.toml"
}

function Get-ProcessTree {
    param([int]$RootPid)
    $result = @()
    $queue = @(@{ Pid = $RootPid; Depth = 0 })
    while ($queue.Count -gt 0) {
        $current = $queue[0]
        $queue = @($queue | Select-Object -Skip 1)
        $proc = Get-Process -Id $current.Pid -ErrorAction SilentlyContinue
        if (-not $proc) { continue }
        $result += [pscustomobject]@{
            Depth         = $current.Depth
            Name          = $proc.ProcessName
            Pid           = $proc.Id
            WorkingSetMB  = [math]::Round($proc.WorkingSet64 / 1MB, 1)
            PrivateMB     = [math]::Round($proc.PrivateMemorySize64 / 1MB, 1)
            PeakWorkingMB = [math]::Round($proc.PeakWorkingSet64 / 1MB, 1)
        }
        $children = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($proc.Id)" -ErrorAction SilentlyContinue
        foreach ($child in $children) {
            $queue += @{ Pid = [int]$child.ProcessId; Depth = $current.Depth + 1 }
        }
    }
    return $result
}

function Measure-Phase {
    param([int]$RootPid, [string]$Label)
    $tree = Get-ProcessTree -RootPid $RootPid
    $totalWs = ($tree | Measure-Object -Property WorkingSetMB -Sum).Sum
    $totalPrivate = ($tree | Measure-Object -Property PrivateMB -Sum).Sum
    $totalPeak = ($tree | Measure-Object -Property PeakWorkingMB -Sum).Sum

    Write-Host ""
    Write-Host "=== $Label ==="
    $tree | Sort-Object Depth, WorkingSetMB -Descending |
        Format-Table Depth, Name, Pid, WorkingSetMB, PrivateMB, PeakWorkingMB -AutoSize | Out-Host
    Write-Host ("Total working set: {0:N1} MB (private {1:N1} MB, peak sum {2:N1} MB, {3} processes)" -f `
            $totalWs, $totalPrivate, $totalPeak, $tree.Count)

    [pscustomobject]@{
        Phase              = $Label
        Processes          = $tree
        TotalWorkingSetMB  = $totalWs
        TotalPrivateMB     = $totalPrivate
        TotalPeakWorkingMB = $totalPeak
    }
}

$exe = Resolve-Exe -Preferred $ExePath
Write-Host "Executable: $exe"

$app = $null
if ($Launch) {
    Write-Host "Launching app, settling for $SettleSeconds s ..."
    $app = Start-Process -FilePath $exe -PassThru
    Start-Sleep -Seconds $SettleSeconds

    if ($TextCopies -gt 0) {
        Write-Host "Setting $TextCopies clipboard texts ..."
        for ($i = 1; $i -le $TextCopies; $i++) {
            Set-Clipboard -Value "memory probe text $i $([guid]::NewGuid().ToString('N').Substring(0,12))"
            Start-Sleep -Milliseconds 700
        }
    }

    if ($ImageCopies -gt 0) {
        Write-Host "Setting $ImageCopies clipboard images (1920x1080) ..."
        for ($i = 1; $i -le $ImageCopies; $i++) {
            $bmp = New-Object System.Drawing.Bitmap 1920, 1080
            $g = [System.Drawing.Graphics]::FromImage($bmp)
            $g.Clear([System.Drawing.Color]::FromArgb(30 + $i * 3, 90, 140 + $i * 5))
            $g.DrawString("memory probe $i $([guid]::NewGuid().ToString('N').Substring(0,8))",
                (New-Object System.Drawing.Font("Consolas", 48)),
                [System.Drawing.Brushes]::White, 100, 400)
            $g.Dispose()
            [System.Windows.Forms.Clipboard]::SetImage($bmp)
            $bmp.Dispose()
            # Auto-OCR runs on ingest; give it time to finish before the next one.
            Start-Sleep -Seconds 3
        }
    }

    if ($TextCopies -gt 0 -or $ImageCopies -gt 0) {
        Write-Host "Settling after clipboard workload ..."
        Start-Sleep -Seconds 8
    }

    $root = $app
} else {
    $root = Get-Process easycptrans -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $root) { throw "EasyCPTrans is not running. Pass -Launch or start it manually." }
}

$phases = @()
try { $phases += Measure-Phase -RootPid $root.Id -Label "visible" } catch {}

if ($HideAfterSettle) {
    # Hide the panel the way its own close button does: WM_CLOSE to the main
    # window. Tauri intercepts CloseRequested, hides the window instead of
    # quitting, and runs the idle trim (WebView2 Low + EmptyWorkingSet). This is
    # deterministic — keyboard toggles depend on focus, which headless runs
    # cannot guarantee.
    if (-not ("NativeMethods" -as [type])) {
        Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class NativeMethods {
    [DllImport("user32.dll")]
    public static extern bool PostMessage(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
}
"@
    }
    $proc = Get-Process -Id $root.Id -ErrorAction SilentlyContinue
    if ($proc -and $proc.MainWindowHandle -ne [IntPtr]::Zero) {
        [void][NativeMethods]::PostMessage($proc.MainWindowHandle, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero)
        Write-Host "WM_CLOSE sent; waiting 8 s for hide + idle trim ..."
    } else {
        Write-Host "Main window is already hidden; waiting 8 s for the idle trim ..."
    }
    Start-Sleep -Seconds 8
    $phases += Measure-Phase -RootPid $root.Id -Label "hidden"
}

if ($JsonOut -ne "") {
    $report = [pscustomobject]@{
        Timestamp   = (Get-Date).ToString("o")
        Executable  = $exe
        TextCopies  = $TextCopies
        ImageCopies = $ImageCopies
        Phases      = $phases
    }
    $report | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 $JsonOut
    Write-Host "JSON written to $JsonOut"
}

if ($Launch -and -not $KeepRunning) {
    Write-Host "Stopping app ..."
    Stop-Process -Id $root.Id -Force -ErrorAction SilentlyContinue
}
