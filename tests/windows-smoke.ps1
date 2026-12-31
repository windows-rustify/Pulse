param([switch]$VolumeInteractive)

$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot '..\target\release\pulse.exe'
if (-not (Test-Path $exe)) { throw 'Build the release executable first.' }
if (Get-Process -Name pulse -ErrorAction SilentlyContinue) {
    throw 'Stop any existing Pulse instance before running this test.'
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class NativePulseTest {
    [StructLayout(LayoutKind.Sequential)] public struct Rect {
        public int Left, Top, Right, Bottom;
    }
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr hwnd, int index);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd, uint msg, UIntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
}
'@

function Assert-True($condition, $message) {
    if (-not $condition) { throw $message }
}

$process = $null
$second = $null
$previousDpi = [NativePulseTest]::SetThreadDpiAwarenessContext([IntPtr](-4))
if ($previousDpi -eq [IntPtr]::Zero) { throw 'Could not set test DPI awareness.' }
try {
    $process = Start-Process -FilePath $exe -PassThru
    $hwnd = [IntPtr]::Zero
    for ($i = 0; $i -lt 50; $i++) {
        $hwnd = [NativePulseTest]::FindWindow('Winova.Pulse.Static', 'Pulse')
        if ($hwnd -ne [IntPtr]::Zero -and [NativePulseTest]::IsWindowVisible($hwnd)) { break }
        if ($process.HasExited) { throw "Pulse exited during startup: $($process.ExitCode)" }
        Start-Sleep -Milliseconds 100
    }
    Assert-True ($hwnd -ne [IntPtr]::Zero) 'Pulse window not found.'
    Assert-True ([NativePulseTest]::IsWindowVisible($hwnd)) 'Pulse is not visible.'
    [uint32]$ownerPid = 0
    [void][NativePulseTest]::GetWindowThreadProcessId($hwnd, [ref]$ownerPid)
    Assert-True ($ownerPid -eq $process.Id) 'The window does not belong to the launched process.'
    $style = [NativePulseTest]::GetWindowLongW($hwnd, -20)
    $required = 0x080800A8 # NOACTIVATE | LAYERED | TOOLWINDOW | TRANSPARENT | TOPMOST
    Assert-True (($style -band $required) -eq $required) 'Passive overlay styles are missing.'
    Assert-True (($style -band 0x00040000) -eq 0) 'APPWINDOW must not be set.'
    Assert-True ([NativePulseTest]::GetForegroundWindow() -ne $hwnd) 'Pulse took focus.'

    $rect = New-Object NativePulseTest+Rect
    Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$rect)) 'Cannot read overlay bounds.'
    $dpi = [NativePulseTest]::GetDpiForWindow($hwnd)
    $screenWidth = [NativePulseTest]::GetSystemMetrics(0)
    $screenHeight = [NativePulseTest]::GetSystemMetrics(1)
    $scale = [Math]::Min($dpi, 768)
    $width = [Math]::Min($screenWidth, [Math]::Floor((184 * $scale + 48) / 96))
    $height = [Math]::Min([Math]::Min($screenHeight, $width), [Math]::Floor((24 * $scale + 48) / 96))
    $expandedWidth = [Math]::Min($screenWidth, [Math]::Floor((276 * $scale + 48) / 96))
    $expandedHeight = [Math]::Min([Math]::Min($screenHeight, $expandedWidth), [Math]::Floor((36 * $scale + 48) / 96))
    $maxWidth = [Math]::Min($screenWidth, [Math]::Floor((344 * $scale + 48) / 96))
    $maxHeight = [Math]::Min([Math]::Min($screenHeight, $maxWidth), [Math]::Floor((46 * $scale + 48) / 96))
    $gap = [Math]::Min($screenHeight - $maxHeight, [Math]::Floor((4 * $scale + 48) / 96))
    Assert-True (($rect.Right - $rect.Left) -eq $width) 'Incorrect capsule width.'
    Assert-True (($rect.Bottom - $rect.Top) -eq $height) 'Incorrect capsule height.'
    Assert-True ($rect.Left -eq [Math]::Floor(($screenWidth - $width) / 2)) 'Capsule is not centred.'
    Assert-True ($rect.Top -eq $gap) 'Incorrect top margin.'

    $second = Start-Process -FilePath $exe -PassThru
    Assert-True ($second.WaitForExit(5000)) 'Second instance failed to exit.'
    Assert-True ($second.ExitCode -eq 0) 'Second instance exited with an error.'
    Assert-True (-not $process.HasExited) 'First instance unexpectedly exited.'
    Write-Host "PASS: passive styles, focus, primary-screen layout, single instance. DPI: $dpi"

    # Send the overlay's pointer-free brightness notification (no OS setting
    # change or hardware simulation). Baseline + changed value guarantees a
    # transient activity even on headless CI. Sample the real HWND geometry.
    $brightnessMessage = 0x8004
    Assert-True ([NativePulseTest]::PostMessageW($hwnd, $brightnessMessage, [UIntPtr]10, [IntPtr]::Zero)) 'Could not post brightness baseline.'
    Assert-True ([NativePulseTest]::PostMessageW($hwnd, $brightnessMessage, [UIntPtr]60, [IntPtr]::Zero)) 'Could not post brightness change.'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $sample = New-Object NativePulseTest+Rect
    $openingIntermediate = $false
    $closingIntermediate = $false
    $settledOpen = $false
    $settledClosed = $false
    while ($clock.ElapsedMilliseconds -lt 3200) {
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$sample)) 'Cannot read animated bounds.'
        $w = $sample.Right - $sample.Left
        $h = $sample.Bottom - $sample.Top
        Assert-True ($sample.Top -eq $gap) 'Animated frame moved the top anchor.'
        Assert-True ($sample.Left -eq [Math]::Floor(($screenWidth - $w) / 2)) 'Animated frame is not centred.'
        Assert-True ($w -ge $width -and $h -ge $height) 'Animation shrank the reserved resting capsule.'
        if ($w -gt $width -and $w -lt $expandedWidth) {
            if ($clock.ElapsedMilliseconds -lt 1000) { $openingIntermediate = $true }
            elseif ($settledOpen) { $closingIntermediate = $true }
        }
        if ($clock.ElapsedMilliseconds -gt 450 -and $clock.ElapsedMilliseconds -lt 1500 -and $w -eq $expandedWidth -and $h -eq $expandedHeight) {
            $settledOpen = $true
        }
        if ($settledOpen -and $closingIntermediate -and $w -eq $width -and $h -eq $height) {
            $settledClosed = $true
            break
        }
        Start-Sleep -Milliseconds 5
    }
    Assert-True ($openingIntermediate -and $settledOpen -and $closingIntermediate -and $settledClosed) 'Animation did not show intermediate opening/closing bounds and exact resting sizes.'
    Write-Host 'PASS: native animated opening and closing, fixed top anchor, centering and exact settled bounds.'

    if ($VolumeInteractive) {
        Write-Host 'Change the Windows master volume now using your volume keys or Quick Settings.'
        $expanded = $false
        $activeRect = New-Object NativePulseTest+Rect
        for ($i = 0; $i -lt 300; $i++) {
            if ([NativePulseTest]::GetWindowRect($hwnd, [ref]$activeRect) -and
                ($activeRect.Right - $activeRect.Left) -eq $expandedWidth -and
                ($activeRect.Bottom - $activeRect.Top) -eq $expandedHeight) {
                $expanded = $true
                break
            }
            Start-Sleep -Milliseconds 100
        }
        Assert-True $expanded 'No volume expansion detected after 30 seconds.'
        Assert-True ($activeRect.Top -eq $rect.Top) 'Expansion changed the original top gap.'
        Assert-True ($activeRect.Left -eq [Math]::Floor(($screenWidth - $expandedWidth) / 2)) 'Expansion is not centred.'
        Assert-True ([NativePulseTest]::GetForegroundWindow() -ne $hwnd) 'Volume expansion took focus.'
        Write-Host 'Release the volume controls and wait for Pulse to collapse.'
        $collapsed = $false
        for ($i = 0; $i -lt 100; $i++) {
            if ([NativePulseTest]::GetWindowRect($hwnd, [ref]$activeRect) -and
                $activeRect.Left -eq $rect.Left -and $activeRect.Top -eq $rect.Top -and
                $activeRect.Right -eq $rect.Right -and $activeRect.Bottom -eq $rect.Bottom) {
                $collapsed = $true
                break
            }
            Start-Sleep -Milliseconds 100
        }
        Assert-True $collapsed 'Pulse did not return to its resting bounds.'
        Write-Host 'PASS: volume-triggered expansion, fixed top anchor, centering and collapse.'
    }
} finally {
    if ($second -and -not $second.HasExited) { Stop-Process -Id $second.Id }
    if ($process -and -not $process.HasExited) { Stop-Process -Id $process.Id }
    [void][NativePulseTest]::SetThreadDpiAwarenessContext($previousDpi)
}
