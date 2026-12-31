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
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr hwnd, uint msg, UIntPtr wparam, IntPtr lparam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern IntPtr LoadCursor(IntPtr instance, int name);
    [DllImport("user32.dll")] public static extern bool GetCursorInfo(ref CursorInfo info);
    [DllImport("user32.dll")] public static extern int ShowCursor(bool show);
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct CursorInfo {
        public int cbSize, flags;
        public IntPtr hCursor;
        public Point ptScreenPos;
    }
}
'@

function Assert-True($condition, $message) {
    if (-not $condition) { throw $message }
}

# Verify the arrow cursor when Windows is showing the cursor; a suppressed
# cursor (flags = 2, hCursor = 0) is an OS/session state, not a Pulse cursor.
function Assert-ArrowCursor($label) {
    $arrow = [NativePulseTest]::LoadCursor([IntPtr]::Zero, 32512)
    $wait = [NativePulseTest]::LoadCursor([IntPtr]::Zero, 32514)
    for ($attempt = 0; $attempt -lt 10; $attempt++) {
        $cursor = New-Object NativePulseTest+CursorInfo
        $cursor.cbSize = [Runtime.InteropServices.Marshal]::SizeOf([type][NativePulseTest+CursorInfo])
        Assert-True ([NativePulseTest]::GetCursorInfo([ref]$cursor)) "Cannot read $label cursor state."
        if (($cursor.flags -band 1) -eq 0) {
            [void][NativePulseTest]::ShowCursor($true)
            Start-Sleep -Milliseconds 100
            continue
        }
        Assert-True ($cursor.hCursor -eq $arrow -and $cursor.hCursor -ne $wait) "$label showed a loading/wait cursor."
        return
    }
    Write-Host "SKIP: $label cursor check while the OS cursor is suppressed."
}

$modePath = 'HKCU:\Software\Winova\Pulse'
$originalMode = $null
$originalKeyExisted = Test-Path $modePath
if ($originalKeyExisted) {
    $originalMode = (Get-ItemProperty -Path $modePath -Name Mode -ErrorAction SilentlyContinue).Mode
}
function Set-Mode($value) {
    if ($null -eq $value) {
        Remove-ItemProperty -Path $modePath -Name Mode -ErrorAction SilentlyContinue
    } else {
        New-Item -Path $modePath -Force | Out-Null
        New-ItemProperty -Path $modePath -Name Mode -Value ([int]$value) -PropertyType DWord -Force | Out-Null
    }
}
# The island assertions below are deterministic; notch mode is verified separately.
Set-Mode 0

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
    $required = 0x08080088 # NOACTIVATE | LAYERED | TOOLWINDOW | TOPMOST
    Assert-True (($style -band $required) -eq $required) 'Interactive overlay styles are missing.'
    Assert-True (($style -band 0x00000020) -eq 0) 'TRANSPARENT must not block capsule hit testing.'
    Assert-True (($style -band 0x00040000) -eq 0) 'APPWINDOW must not be set.'
    Assert-True ([NativePulseTest]::GetForegroundWindow() -ne $hwnd) 'Pulse took focus.'

    $rect = New-Object NativePulseTest+Rect
    Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$rect)) 'Cannot read overlay bounds.'
    # Hovering the overlay must show the standard arrow, never the wait/busy cursor.
    [void][NativePulseTest]::SetCursorPos([int](($rect.Left + $rect.Right) / 2), [int](($rect.Top + $rect.Bottom) / 2))
    Start-Sleep -Milliseconds 150
    Assert-ArrowCursor 'Overlay'
    [void][NativePulseTest]::SetCursorPos(100, 600)
    $dpi = [NativePulseTest]::GetDpiForWindow($hwnd)
    $screenWidth = [NativePulseTest]::GetSystemMetrics(0)
    $screenHeight = [NativePulseTest]::GetSystemMetrics(1)
    $scale = [Math]::Min($dpi, 768)
    $width = [Math]::Min($screenWidth, [Math]::Floor((184 * $scale + 48) / 96))
    $height = [Math]::Min([Math]::Min($screenHeight, $width), [Math]::Floor((24 * $scale + 48) / 96))
    $expandedWidth = [Math]::Min($screenWidth, [Math]::Floor((240 * $scale + 48) / 96))
    $expandedHeight = [Math]::Min([Math]::Min($screenHeight, $expandedWidth), [Math]::Floor((36 * $scale + 48) / 96))
    $maxWidth = [Math]::Min($screenWidth, [Math]::Floor((344 * $scale + 48) / 96))
    $maxHeight = [Math]::Min([Math]::Min($screenHeight, $maxWidth), [Math]::Floor((50 * $scale + 48) / 96))
    $gap = [Math]::Min($screenHeight - $maxHeight, [Math]::Floor((4 * $scale + 48) / 96))
    # Persistent music/privacy activity may widen the resting capsule on the
    # test desktop; validate the actual resting state against legal widths.
    $legalWidths = @($width, $expandedWidth, $maxWidth,
        [Math]::Min($screenWidth, [Math]::Floor((240 * $scale + 48) / 96)))
    # Startup activity (music/privacy/volume) can still be animating; wait for
    # a settled resting height and a legal persistent width before sampling.
    $settle = [Diagnostics.Stopwatch]::StartNew()
    $stable = 0
    while ($settle.ElapsedMilliseconds -lt 4000) {
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$rect)) 'Cannot read overlay bounds.'
        $settledWidth = $rect.Right - $rect.Left
        $settledHeight = $rect.Bottom - $rect.Top
        if (($legalWidths -contains $settledWidth) -and $settledHeight -eq $height) {
            $stable++
            if ($stable -ge 3) { break }
        } else {
            $stable = 0
        }
        Start-Sleep -Milliseconds 60
    }
    Assert-True ($stable -ge 3) "Incorrect settled bounds: $settledWidth x $settledHeight, legal widths $($legalWidths -join ','), height $height (dpi $dpi, screen $screenWidth x $screenHeight)."
    $baselineWidth = $rect.Right - $rect.Left
    Assert-True (($rect.Bottom - $rect.Top) -eq $height) 'Incorrect capsule height.'
    Assert-True ($rect.Left -eq [Math]::Floor(($screenWidth - $baselineWidth) / 2)) 'Capsule is not centred.'
    Assert-True ($rect.Top -eq $gap) 'Incorrect top margin.'

    # All points of the layered window accept pointer input (HTCLIENT = 1):
    # no corner or padding is click-through, while the alpha remains rounded.
    $makeLparam = { param([int]$x, [int]$y) [IntPtr]((([int64]$y -band 0xffff) -shl 16) -bor ([int64]$x -band 0xffff)) }
    $centerHit = [NativePulseTest]::SendMessageW($hwnd, 0x0084, [UIntPtr]::Zero,
        (& $makeLparam ([int](($rect.Left + $rect.Right) / 2)) ([int]($rect.Top + $height / 2)))).ToInt64()
    $cornerHit = [NativePulseTest]::SendMessageW($hwnd, 0x0084, [UIntPtr]::Zero,
        (& $makeLparam $rect.Left $rect.Top)).ToInt64()
    Assert-True ($centerHit -eq 1) 'Capsule centre did not hit-test as client.'
    Assert-True ($cornerHit -eq 1) 'Transparent corner hit-tested as pass-through.'

    $second = Start-Process -FilePath $exe -PassThru
    Assert-True ($second.WaitForExit(5000)) 'Second instance failed to exit.'
    Assert-True ($second.ExitCode -eq 0) 'Second instance exited with an error.'
    Assert-True (-not $process.HasExited) 'First instance unexpectedly exited.'
    Write-Host "PASS: interactive styles, non-click-through hit testing, focus, primary-screen layout, single instance. DPI: $dpi"

    # Send the overlay's pointer-free brightness notification (no OS setting
    # change or hardware simulation). Baseline + changed value guarantees a
    # transient activity even on headless CI. Sample the real HWND geometry.
    $brightnessMessage = 0x8004
    Assert-True ([NativePulseTest]::PostMessageW($hwnd, $brightnessMessage, [UIntPtr]::new(10), [IntPtr]::Zero)) 'Could not post brightness baseline.'
    Assert-True ([NativePulseTest]::PostMessageW($hwnd, $brightnessMessage, [UIntPtr]::new(60), [IntPtr]::Zero)) 'Could not post brightness change.'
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
        if ($h -gt $height -and $h -lt $expandedHeight) {
            if ($clock.ElapsedMilliseconds -lt 1000) { $openingIntermediate = $true }
            elseif ($settledOpen) { $closingIntermediate = $true }
        }
        if ($clock.ElapsedMilliseconds -gt 450 -and $clock.ElapsedMilliseconds -lt 1500 -and $w -ge $expandedWidth -and $h -eq $expandedHeight) {
            $settledOpen = $true
        }
        if ($settledOpen -and $closingIntermediate -and $h -eq $height -and ($legalWidths -contains $w)) {
            $settledClosed = $true
            break
        }
        Start-Sleep -Milliseconds 5
    }
    Assert-True ($openingIntermediate -and $settledOpen -and $closingIntermediate -and $settledClosed) 'Animation did not show intermediate opening/closing bounds and exact resting sizes.'
    Write-Host 'PASS: native animated opening and closing, fixed top anchor, centering and exact settled bounds.'

    # Elastic press/drag feedback in all 8 directions: grow slightly, follow the
    # pointer, and spring back to the exact resting bounds on release.
    Start-Sleep -Milliseconds 300
    $directions = @(
        @(0,-1), @(1,-1), @(1,0), @(1,1),
        @(0,1), @(-1,1), @(-1,0), @(-1,-1)
    )
    foreach ($d in $directions) {
        $restRect = New-Object NativePulseTest+Rect
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$restRect)) 'Cannot read bounds before drag.'
        $rw = $restRect.Right - $restRect.Left
        $rh = $restRect.Bottom - $restRect.Top
        $sx = [int]($rw / 2)
        $sy = [int]($rh / 2)
        $ex = [Math]::Max(2, [Math]::Min($rw - 3, $sx + $d[0] * 70))
        $ey = [Math]::Max(2, [Math]::Min($rh - 3, $sy + $d[1] * 50))
        [void][NativePulseTest]::PostMessageW($hwnd, 0x0201, [UIntPtr]::Zero, (& $makeLparam $sx $sy))
        $followed = $false
        $grew = $false
        $current = New-Object NativePulseTest+Rect
        for ($step = 1; $step -le 5; $step++) {
            $mx = [int]($sx + ($ex - $sx) * $step / 5)
            $my = [int]($sy + ($ey - $sy) * $step / 5)
            [void][NativePulseTest]::PostMessageW($hwnd, 0x0200, [UIntPtr]::Zero, (& $makeLparam $mx $my))
            Start-Sleep -Milliseconds 25
            Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$current)) 'Cannot read animated drag bounds.'
            if ($d[0] -gt 0 -and $current.Left -gt $restRect.Left) { $followed = $true }
            if ($d[0] -lt 0 -and $current.Left -lt $restRect.Left) { $followed = $true }
            if ($d[1] -gt 0 -and $current.Top -gt $restRect.Top) { $followed = $true }
            if ($d[1] -lt 0 -and $current.Top -lt $restRect.Top) { $followed = $true }
            if (($current.Right - $current.Left) -gt $rw -or ($current.Bottom - $current.Top) -gt $rh) {
                $grew = $true
            }
        }
        [void][NativePulseTest]::PostMessageW($hwnd, 0x0202, [UIntPtr]::Zero, (& $makeLparam $ex $ey))
        $clock.Restart()
        $settled = $false
        while ($clock.ElapsedMilliseconds -lt 1200) {
            Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$current)) 'Cannot read settled drag bounds.'
            if ($current.Left -eq $restRect.Left -and $current.Top -eq $restRect.Top -and
                $current.Right -eq $restRect.Right -and $current.Bottom -eq $restRect.Bottom) {
                $settled = $true
                break
            }
            Start-Sleep -Milliseconds 10
        }
        Assert-True ($followed -and $grew -and $settled) "Elastic drag $($d[0]),$($d[1]) failed (follow=$followed grow=$grew settle=$settled)."
    }
    Write-Host 'PASS: 8-direction elastic drag follow, growth, and bounce-back.'

    # Edge-to-center hides displayed content; center-out restores it.
    [void][NativePulseTest]::PostMessageW($hwnd, $brightnessMessage, [UIntPtr]::new(10), [IntPtr]::Zero)
    [void][NativePulseTest]::PostMessageW($hwnd, $brightnessMessage, [UIntPtr]::new(60), [IntPtr]::Zero)
    $openClock = [Diagnostics.Stopwatch]::StartNew()
    while ($openClock.ElapsedMilliseconds -lt 1500) {
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$sample)) 'Cannot read popup bounds.'
        if (($sample.Right - $sample.Left) -eq $expandedWidth -and
            ($sample.Bottom - $sample.Top) -eq $expandedHeight) { break }
        Start-Sleep -Milliseconds 10
    }
    Assert-True (($sample.Right - $sample.Left) -eq $expandedWidth -and
        ($sample.Bottom - $sample.Top) -eq $expandedHeight) 'Popup did not settle before hide gesture.'
    $openW = $sample.Right - $sample.Left
    $hideY = [int]($height / 2)
    $hideCenter = [int]($openW / 2)
    [void][NativePulseTest]::PostMessageW($hwnd, 0x0201, [UIntPtr]::Zero, (& $makeLparam 6 $hideY))
    for ($step = 1; $step -le 8; $step++) {
        [void][NativePulseTest]::PostMessageW($hwnd, 0x0200, [UIntPtr]::Zero,
            (& $makeLparam ([int](6 + ($hideCenter - 6) * $step / 8)) $hideY))
        Start-Sleep -Milliseconds 20
    }
    [void][NativePulseTest]::PostMessageW($hwnd, 0x0202, [UIntPtr]::Zero, (& $makeLparam $hideCenter $hideY))
    $hidden = $false
    $hideClock = [Diagnostics.Stopwatch]::StartNew()
    while ($hideClock.ElapsedMilliseconds -lt 1200) {
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$sample)) 'Cannot read hidden bounds.'
        if (($sample.Right - $sample.Left) -eq $width -and
            ($sample.Bottom - $sample.Top) -eq $height) { $hidden = $true; break }
        Start-Sleep -Milliseconds 10
    }
    Assert-True $hidden 'Edge-to-center gesture did not hide displayed content.'
    # Start slightly off-centre (as a real drag continuing from the hide does).
    $start = [int]($width / 2) + [Math]::Max(8, [int]($height / 3))
    $midY = [int]($height / 2)
    [void][NativePulseTest]::PostMessageW($hwnd, 0x0201, [UIntPtr]::Zero, (& $makeLparam $start $midY))
    for ($step = 1; $step -le 8; $step++) {
        [void][NativePulseTest]::PostMessageW($hwnd, 0x0200, [UIntPtr]::Zero,
            (& $makeLparam ([int]($start + 100 * $step / 8)) $midY))
        Start-Sleep -Milliseconds 20
    }
    [void][NativePulseTest]::PostMessageW($hwnd, 0x0202, [UIntPtr]::Zero, (& $makeLparam ($start + 100) $midY))
    $restored = $false
    $restoreClock = [Diagnostics.Stopwatch]::StartNew()
    while ($restoreClock.ElapsedMilliseconds -lt 1200) {
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$sample)) 'Cannot read restored bounds.'
        if (($sample.Right - $sample.Left) -eq $expandedWidth -and
            ($sample.Bottom - $sample.Top) -eq $expandedHeight) { $restored = $true; break }
        Start-Sleep -Milliseconds 10
    }
    Assert-True $restored 'Center-out gesture did not restore displayed content.'
    Assert-True ([NativePulseTest]::GetForegroundWindow() -ne $hwnd) 'Gestures took focus.'
    Write-Host 'PASS: edge-to-center hide and center-out restore gestures.'

    # Registry-selected notch presentation: same dimensions and style, snapped
    # to the monitor top, square top corners with concave bottom flares.
    $restClock = [Diagnostics.Stopwatch]::StartNew()
    while ($restClock.ElapsedMilliseconds -lt 2500) {
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$sample)) 'Cannot read resting bounds.'
        if (($sample.Bottom - $sample.Top) -eq $height -and ($sample.Right - $sample.Left) -eq $baselineWidth) { break }
        Start-Sleep -Milliseconds 20
    }
    Assert-True (($sample.Bottom - $sample.Top) -eq $height -and ($sample.Right - $sample.Left) -eq $baselineWidth) 'Capsule did not settle before notch switch.'
    Set-Mode 1
    $notchClock = [Diagnostics.Stopwatch]::StartNew()
    $notchSnapped = $false
    while ($notchClock.ElapsedMilliseconds -lt 2000) {
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$sample)) 'Cannot read notch bounds.'
        if ($sample.Top -eq 0 -and ($sample.Right - $sample.Left) -eq $baselineWidth -and
            ($sample.Bottom - $sample.Top) -eq $height) {
            $notchSnapped = $true
            break
        }
        Start-Sleep -Milliseconds 20
    }
    Assert-True $notchSnapped 'Notch mode did not snap to the monitor top with island dimensions.'
    [void][NativePulseTest]::SetCursorPos([int](($sample.Left + $sample.Right) / 2), [int]($sample.Top + $height / 2))
    Start-Sleep -Milliseconds 150
    Assert-ArrowCursor 'Notch'
    [void][NativePulseTest]::SetCursorPos(100, 600)
    $notchCornerHit = [NativePulseTest]::SendMessageW($hwnd, 0x0084, [UIntPtr]::Zero,
        (& $makeLparam $sample.Left $sample.Top)).ToInt64()
    Assert-True ($notchCornerHit -eq 1) 'Notch corner hit-tested as pass-through.'
    # Downward elastic drag must grow the notch without detaching it from the top.
    [void][NativePulseTest]::PostMessageW($hwnd, 0x0201, [UIntPtr]::Zero,
        (& $makeLparam ([int]($baselineWidth / 2)) ([int]($height / 2))))
    $notchGrew = $false
    for ($step = 1; $step -le 5; $step++) {
        [void][NativePulseTest]::PostMessageW($hwnd, 0x0200, [UIntPtr]::Zero,
            (& $makeLparam ([int]($baselineWidth / 2 + 50 * $step / 5)) ([int]($height / 2 + 30 * $step / 5))))
        Start-Sleep -Milliseconds 25
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$sample)) 'Cannot read notch drag bounds.'
        Assert-True ($sample.Top -eq 0) 'Elastic drag detached the notch from the top edge.'
        if (($sample.Bottom - $sample.Top) -gt $height) { $notchGrew = $true }
    }
    [void][NativePulseTest]::PostMessageW($hwnd, 0x0202, [UIntPtr]::Zero,
        (& $makeLparam ([int]($baselineWidth / 2 + 50)) ([int]($height / 2 + 30))))
    Assert-True $notchGrew 'Notch did not show elastic growth.'
    Write-Host 'PASS: registry notch mode, top snap, same dimensions, arrow cursor, hit testing, and top-clamped elastic drag.'

    # Invalid or missing Mode falls back to island (Mode 0).
    Set-Mode 7
    $defaultClock = [Diagnostics.Stopwatch]::StartNew()
    while ($defaultClock.ElapsedMilliseconds -lt 2000) {
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$sample)) 'Cannot read fallback bounds.'
        if ($sample.Top -eq $gap) { break }
        Start-Sleep -Milliseconds 20
    }
    Assert-True ($sample.Top -eq $gap) 'Invalid Mode did not default to island.'
    Set-Mode $null
    $defaultClock.Restart()
    while ($defaultClock.ElapsedMilliseconds -lt 2000) {
        Assert-True ([NativePulseTest]::GetWindowRect($hwnd, [ref]$sample)) 'Cannot read default bounds.'
        if ($sample.Top -eq $gap) { break }
        Start-Sleep -Milliseconds 20
    }
    Assert-True ($sample.Top -eq $gap) 'Missing Mode did not default to island.'
    Assert-True ([NativePulseTest]::GetForegroundWindow() -ne $hwnd) 'Notch mode took focus.'
    Write-Host 'PASS: invalid and missing registry Mode values default to island.'

    if ($VolumeInteractive) {
        Write-Host 'Change the Windows master volume now using your volume keys or Quick Settings.'
        $expanded = $false
        $activeRect = New-Object NativePulseTest+Rect
        for ($i = 0; $i -lt 300; $i++) {
            if ([NativePulseTest]::GetWindowRect($hwnd, [ref]$activeRect) -and
                ($activeRect.Right - $activeRect.Left) -ge $expandedWidth -and
                ($activeRect.Bottom - $activeRect.Top) -eq $expandedHeight) {
                $expanded = $true
                break
            }
            Start-Sleep -Milliseconds 100
        }
        Assert-True $expanded 'No volume expansion detected after 30 seconds.'
        Assert-True ($activeRect.Top -eq $rect.Top) 'Expansion changed the original top gap.'
        Assert-True ($activeRect.Left -eq [Math]::Floor(($screenWidth - ($activeRect.Right - $activeRect.Left)) / 2)) 'Expansion is not centred.'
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
    if ($null -eq $originalMode) {
        Remove-ItemProperty -Path $modePath -Name Mode -ErrorAction SilentlyContinue
        if (-not $originalKeyExisted) { Remove-Item -Path $modePath -ErrorAction SilentlyContinue }
    } else {
        Set-Mode $originalMode
    }
    [void][NativePulseTest]::SetThreadDpiAwarenessContext($previousDpi)
}
