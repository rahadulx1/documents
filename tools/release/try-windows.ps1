# Opens a document in an installed Documents, works in it with the
# keyboard and keeps a picture of each step. Fails when Documents closes or does
# not open a window. For a runner or a spare desktop: it takes the keyboard
# while it runs, and stops when another program's window comes in front.
param(
    [Parameter(Mandatory)] [string] $Exe,
    [Parameter(Mandatory)] [string] $Sample,
    [Parameter(Mandatory)] [string] $Out
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Documents -Name Window -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
[DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
[DllImport("user32.dll")] public static extern int GetSystemMetrics(int which);
'@
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path

# Settings of its own, dark, so nobody's are read or changed.
$config = Join-Path ([IO.Path]::GetTempPath()) "documents-try-$PID"
New-Item -ItemType Directory -Force $config | Out-Null
$env:DOCUMENTS_SETTINGS = Join-Path $config 'settings.json'
'{"mode":"Dark"}' | Set-Content -Encoding ascii $env:DOCUMENTS_SETTINGS

$file = Join-Path $config 'sample.pdf'
Copy-Item $Sample $file

$app = Start-Process $Exe -ArgumentList "`"$file`"" -PassThru

# Whether the window that would get the keys is Documents's.
function Test-InFront {
    [uint32] $process = 0
    [Documents.Window]::GetWindowThreadProcessId([Documents.Window]::GetForegroundWindow(), [ref] $process) | Out-Null
    $process -eq $app.Id
}

function Send-Keys([string] $name, [string] $keys) {
    if (-not (Test-InFront)) {
        (New-Object -ComObject WScript.Shell).AppActivate($app.Id) | Out-Null
        Start-Sleep -Milliseconds 500
        if (-not (Test-InFront)) { throw "Another window is in front of Documents at '$name'" }
    }
    [Windows.Forms.SendKeys]::SendWait($keys)
}

function Step([string] $name, [string] $keys, [int] $wait = 1500) {
    if ($keys) { Send-Keys $name $keys }
    Start-Sleep -Milliseconds $wait
    $app.Refresh()
    if ($app.HasExited) { throw "Documents closed at '$name' with code $($app.ExitCode)" }
    # Asked in the screen's own dots: at a scale of 125% the usual answer is a smaller screen, and
    # the right and the bottom were missing from the pictures.
    $before = [Documents.Window]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
    $size = [Drawing.Size]::new([Documents.Window]::GetSystemMetrics(0), [Documents.Window]::GetSystemMetrics(1))
    $picture = [Drawing.Bitmap]::new($size.Width, $size.Height)
    $graphics = [Drawing.Graphics]::FromImage($picture)
    $graphics.CopyFromScreen([Drawing.Point]::Empty, [Drawing.Point]::Empty, $size)
    if ($before -ne [IntPtr]::Zero) { [Documents.Window]::SetThreadDpiAwarenessContext($before) | Out-Null }
    $picture.Save((Join-Path $Out "$name.png"))
    $graphics.Dispose()
    $picture.Dispose()
    Write-Host ("{0}: window '{1}', {2:N0} MB, {3:N1} s of CPU" -f $name, $app.MainWindowTitle, ($app.WorkingSet64 / 1MB), $app.CPU)
}

try {
    Step '1-opened' '' 10000
    if ($app.MainWindowHandle -eq 0) { throw 'Documents opened no window' }
    (New-Object -ComObject WScript.Shell).AppActivate($app.Id) | Out-Null
    Step '2-next-page' '{END}'
    Step '3-find' '^f'
    Step '4-found' 'the' 3000
    Step '5-find-closed' '{ESC}'
    Step '6-turned' '^+{LEFT}' 2500
    Step '7-undone' '^z' 2500
    Step '8-everything' '^a'
    Step '9-properties' '^d'
    Step '10-closed' '{ESC}'
    Step '11-print' '^p'
    Step '12-print-closed' '{ESC}'

    # A second document, opened as Explorer does, goes to the window that is there.
    $second = Join-Path $config 'second.pdf'
    Copy-Item $Sample $second
    $launch = Start-Process $Exe -ArgumentList "`"$second`"" -PassThru
    if (-not $launch.WaitForExit(15000)) { $launch.Kill(); throw 'A second launch stayed open beside the first' }
    Step '13-second-document' '' 3000
    if ($app.MainWindowTitle -notlike '*second*') { throw "The second document isn't shown: '$($app.MainWindowTitle)'" }

    # What it uses while nothing happens, and that it still wakes at a key after that.
    Start-Sleep 5
    $app.Refresh(); $cpu = $app.TotalProcessorTime.TotalMilliseconds; $clock = [Diagnostics.Stopwatch]::StartNew()
    Start-Sleep 20
    $app.Refresh(); $used = $app.TotalProcessorTime.TotalMilliseconds - $cpu
    $share = $used / $clock.ElapsedMilliseconds * 100
    Write-Host ("Idle: {0:N2}% of one core, {1:N2}% of the processor" -f $share, ($share / [Environment]::ProcessorCount))
    Step '14-after-idle' '^f'
    Step '15-found-after-idle' 'the' 1000
}
finally {
    if (-not $app.HasExited) { $app.Kill() }
    $log = Join-Path $config 'crash.log'
    if (Test-Path $log) { Copy-Item $log $Out; Get-Content $log }
}
