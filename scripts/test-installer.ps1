# Installs the built setup, checks what it did, installs over it, removes it and checks that
# nothing is left. It changes the machine it runs on, so it only runs on a CI machine.
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$Version
)
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This installs and removes Canal for real. It is meant for CI only.' }

$dir = Join-Path $env:LOCALAPPDATA 'Programs\Canal'
$exe = Join-Path $dir 'canal.exe'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$programs = Join-Path ([Environment]::GetFolderPath('Programs')) ''
$linkKey = 'HKCU:\Software\Classes\canal'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{62A84D16-9AFD-486B-B355-9B051657485E}_is1'
$origin = 'https://edisonthedev.github.io'
$api = 'http://127.0.0.1:47821'

function Assert($condition, [string]$what) {
    if (-not $condition) { throw "FAILED: $what" }
    "ok  $what"
}

function Wait-Until([scriptblock]$test) {
    foreach ($i in 1..120) {
        if (& $test) { return $true }
        Start-Sleep -Milliseconds 500
    }
    $false
}

# Not Start-Process -Wait: that waits for children too, and the installer leaves Canal running.
function Invoke-Quietly([string]$file, [string[]]$more = @()) {
    $p = Start-Process $file -ArgumentList (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') + $more) -PassThru
    Assert ($p.WaitForExit(120000) -and $p.ExitCode -eq 0) "$(Split-Path $file -Leaf) finished cleanly"
}

function Get-Canal { @(Get-Process canal -ErrorAction SilentlyContinue | Where-Object Path -eq $exe) }

function Get-Status([string]$path, [hashtable]$headers = @{}) {
    (Invoke-WebRequest "$api$path" -Headers $headers -SkipHttpErrorCheck -TimeoutSec 5).StatusCode
}

# Canal gives the pairing window to a browser navigation only, so ask the way one does.
function Get-PairStatus([string]$for) {
    Get-Status "/pair?origin=$([uri]::EscapeDataString($for))" @{ 'Sec-Fetch-Mode' = 'navigate'; 'Sec-Fetch-Dest' = 'document' }
}

function Get-RunValue { (Get-ItemProperty $runKey -ErrorAction SilentlyContinue).Canal }

Invoke-Quietly $Setup
Assert (Test-Path $exe) 'canal.exe is in the user''s Programs folder'
$info = (Get-Item $exe).VersionInfo
Assert ($info.FileDescription -eq 'Canal Headset Bridge' -and $info.ProductVersion -eq $Version) "it says it is version $Version"
$text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($exe))
Assert ($text -notmatch 'VCRUNTIME|api-ms-win-crt') 'it needs no Visual C++ runtime'
Assert ((Get-RunValue) -eq "`"$exe`" --allow-origin $origin") 'it starts at sign-in, for the hosted app'
Assert (Test-Path "${programs}Canal Headset Bridge.lnk") 'it has a Start menu entry under its own name'
$command = (Get-ItemProperty "$linkKey\shell\open\command").'(default)'
Assert ($command -eq "`"$exe`" --allow-origin $origin --link `"%1`"") 'canal: links start it, and nothing in the link becomes an option'
Add-Type -AssemblyName System.Drawing
Assert ([Drawing.Icon]::ExtractAssociatedIcon($exe).Width -gt 0) 'the program carries an icon'

Assert (Wait-Until { (Get-Canal).Count -eq 1 }) 'Canal is running after setup'
Assert ((Get-Status '/api/battery') -eq 401) 'it answers, and wants a token'
Assert ((Get-PairStatus $origin) -eq 200) 'it offers pairing to the hosted app'
Assert ((Get-PairStatus 'https://example.com') -eq 403) 'and to nobody else'

# Stop it, then start it the way the web app does.
Get-Canal | Stop-Process -Force
Assert (Wait-Until { (Get-Canal).Count -eq 0 }) 'Canal is stopped'
Start-Process 'canal:start'
Assert (Wait-Until { (Get-Canal).Count -eq 1 }) 'a canal: link starts it again'
Assert (Wait-Until { try { (Get-PairStatus $origin) -eq 200 } catch { $false } }) 'ready to pair with the hosted app'

$first = (Get-Canal).Id
Invoke-Quietly $Setup
Assert (Wait-Until { $now = Get-Canal; $now.Count -eq 1 -and $now.Id -ne $first }) 'installing over it replaces the running copy'

# A downloaded copy run from elsewhere holds the port. Setup closes it, under another name too,
# and leaves alone a program that only has a similar one.
Get-Canal | Stop-Process -Force
Assert (Wait-Until { (Get-Canal).Count -eq 0 }) 'the installed copy is stopped'
$copy = Join-Path $env:RUNNER_TEMP 'canal (1).exe'
$other = Join-Path $env:RUNNER_TEMP 'canal-other.exe'
Copy-Item $exe $copy
Copy-Item "$env:SystemRoot\System32\PING.EXE" $other
$stray = Start-Process $copy -ArgumentList '--allow-origin', $origin -PassThru
$unrelated = Start-Process $other -ArgumentList '-t', '127.0.0.1' -WindowStyle Hidden -PassThru
Assert (Wait-Until { try { (Get-PairStatus $origin) -eq 200 } catch { $false } }) 'a copy from elsewhere is serving'
Invoke-Quietly $Setup
Assert ($stray.WaitForExit(10000)) 'setup closes it'
Assert (Wait-Until { (Get-Canal).Count -eq 1 }) 'and starts the installed one'
Assert (-not $unrelated.HasExited) 'a program that is not Canal is left running'
$unrelated | Stop-Process -Force

Invoke-Quietly $Setup '/MERGETASKS=!startup'
Assert (-not (Get-RunValue)) 'clearing the box removes the sign-in entry'
Invoke-Quietly $Setup '/MERGETASKS=startup'
Assert ([bool](Get-RunValue)) 'and ticking it brings it back'

# What Settings, Apps, Installed apps reads to list Canal and to remove it.
$entry = Get-ItemProperty $uninstallKey
Assert ($entry.DisplayName -eq 'Canal' -and $entry.DisplayVersion -eq $Version -and $entry.Publisher -eq 'edisonthedev') 'it is listed under installed apps with its name, version and publisher'
Assert ($entry.DisplayIcon -eq $exe -and $entry.EstimatedSize -gt 0) 'with its icon and size'
Assert ($entry.UninstallString -eq "`"$(Join-Path $dir 'unins000.exe')`"") 'and an uninstaller behind the button'

# Run exactly the command Windows is given for removing it silently.
if ($entry.QuietUninstallString -notmatch '^"([^"]+)"\s+(.+)$') { throw "FAILED: unexpected command $($entry.QuietUninstallString)" }
$p = Start-Process $Matches[1] -ArgumentList $Matches[2] -PassThru
Assert ($p.WaitForExit(120000) -and $p.ExitCode -eq 0) 'the registered uninstall command runs cleanly'
Assert (Wait-Until { -not (Test-Path $dir) }) 'removing it removes the folder'
Assert ((Get-Canal).Count -eq 0) 'and stops Canal'
Assert (-not (Get-RunValue)) 'and the sign-in entry'
Assert (-not (Test-Path "${programs}Canal Headset Bridge.lnk")) 'and the Start menu entry'
Assert (-not (Test-Path $linkKey)) 'and the canal: links'
Assert (-not (Test-Path $uninstallKey)) 'and the entry under installed apps'
