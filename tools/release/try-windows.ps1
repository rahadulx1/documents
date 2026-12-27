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
    $bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $picture = [Drawing.Bitmap]::new($bounds.Width, $bounds.Height)
    $graphics = [Drawing.Graphics]::FromImage($picture)
    $graphics.CopyFromScreen($bounds.Location, [Drawing.Point]::Empty, $bounds.Size)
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
}
finally {
    if (-not $app.HasExited) { $app.Kill() }
    $log = Join-Path $config 'crash.log'
    if (Test-Path $log) { Copy-Item $log $Out; Get-Content $log }
}
