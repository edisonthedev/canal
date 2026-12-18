<#
.SYNOPSIS
  One-command quality check for Canal: build, tests, load, and leak monitoring.

.DESCRIPTION
  Default run (about a minute, never touches the headset):
    1. build the release binaries
    2. run every unit and end-to-end test
    3. start Canal with --no-device and hit it with a few thousand requests while sampling its
       memory, handles and threads; fail if any of them keep growing

  -Hardware adds a read-only pass against the real headset: repeated battery and state reads,
  a leak check on that path, and a before/after comparison that proves nothing changed.
  Nothing is written to the headset. Audible checks are not part of this script.

  Exit code 0 means everything passed.

.EXAMPLE
  .\scripts\qa.ps1
  .\scripts\qa.ps1 -Hardware
  .\scripts\qa.ps1 -Soak 10
#>
[CmdletBinding()]
param(
    [switch]$Hardware,           # also run read-only checks against the real headset
    [int]$Soak = 0,              # minutes of extra steady load with leak sampling (0 = skip)
    [int]$Requests = 6000,       # requests for the load stage
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
. (Join-Path $root 'env.ps1') | Out-Null
$bridge = Join-Path $root 'bridge'
$exe = Join-Path $bridge 'target\x86_64-pc-windows-gnullvm\release\canal.exe'
$results = New-Object System.Collections.Generic.List[object]

function Record($name, $ok, $detail) {
    $results.Add([pscustomobject]@{ Check = $name; Result = $(if ($ok) { 'pass' } else { 'FAIL' }); Detail = $detail })
    $mark = if ($ok) { 'pass' } else { 'FAIL' }
    Write-Host ("  [{0}] {1}  {2}" -f $mark, $name, $detail)
}

function Free-Port {
    $l = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $l.Start(); $p = $l.LocalEndpoint.Port; $l.Stop(); $p
}

function Start-Canal([string[]]$extra) {
    $port = Free-Port
    $p = Start-Process -FilePath $exe -ArgumentList (@('--port', $port) + $extra) -PassThru -WindowStyle Hidden
    $base = "http://127.0.0.1:$port"
    $page = $null
    for ($i = 0; $i -lt 100 -and -not $page; $i++) {
        try { $page = (Invoke-WebRequest "$base/" -UseBasicParsing -TimeoutSec 2).Content } catch { Start-Sleep -Milliseconds 50 }
    }
    if (-not $page) { try { $p.Kill() } catch {}; throw 'Canal did not start' }
    $token = [regex]::Match($page, 'const TOKEN = "([0-9a-f]+)"').Groups[1].Value
    [pscustomobject]@{ Process = $p; Base = $base; Token = $token; Headers = @{ 'X-Bridge-Token' = $token } }
}

function Stop-Canal($svc) {
    # Only the process this script started.
    try {
        Invoke-WebRequest "$($svc.Base)/api/quit" -Method Post -Headers $svc.Headers -ContentType 'application/json' -Body '{}' -UseBasicParsing -TimeoutSec 5 | Out-Null
    } catch {}
    if (-not $svc.Process.WaitForExit(4000)) { try { $svc.Process.Kill() } catch {} }
}

function Sample($p) {
    $p.Refresh()
    [pscustomobject]@{ Private = $p.PrivateMemorySize64; Handles = $p.HandleCount; Threads = $p.Threads.Count; Cpu = $p.TotalProcessorTime.TotalSeconds }
}

# Compares a sample taken after warm-up with the last one. Small wobble is normal; steady growth is not.
function Check-Leak($label, $first, $last) {
    $growKB = [int](($last.Private - $first.Private) / 1KB)
    $dh = $last.Handles - $first.Handles
    $dt = $last.Threads - $first.Threads
    $ok = ($growKB -le 512) -and ($dh -le 4) -and ($dt -le 2)
    Record "$label leak check" $ok ("private {0:N0} -> {1:N0} KB ({2} KB), handles {3} -> {4}, threads {5} -> {6}" -f ($first.Private / 1KB), ($last.Private / 1KB), $growKB, $first.Handles, $last.Handles, $first.Threads, $last.Threads)
}

function Hit($base, $path, $headers) {
    try {
        $r = Invoke-WebRequest "$base$path" -Headers $headers -UseBasicParsing -TimeoutSec 15 -SkipHttpErrorCheck
        [int]$r.StatusCode
    } catch { 0 }
}

# ---------------------------------------------------------------------------------------------
Write-Host "`n== Build and tests"
if (-not $SkipBuild) {
    Push-Location $bridge
    try {
        $b = cargo build --release 2>&1
        Record 'release build' ($LASTEXITCODE -eq 0) (($b | Select-String 'Finished|error' | Select-Object -First 1).Line)
        $warn = @($b | Select-String '^warning').Count
        Record 'no compiler warnings' ($warn -eq 0) "$warn warnings"
        $t = cargo test --release 2>&1
        $testExit = $LASTEXITCODE
        $summary = @($t | Select-String 'test result: (\w+)\. (\d+) passed; (\d+) failed')
        $passed = ($summary | ForEach-Object { [int]$_.Matches[0].Groups[2].Value } | Measure-Object -Sum).Sum
        $failed = ($summary | ForEach-Object { [int]$_.Matches[0].Groups[3].Value } | Measure-Object -Sum).Sum
        Record 'cargo test' (($testExit -eq 0) -and ($failed -eq 0)) "$passed passed, $failed failed"
    } finally { Pop-Location }
}
if (-not (Test-Path $exe)) { throw "canal.exe not found at $exe" }
$size = (Get-Item $exe).Length
Record 'binary size' ($size -lt 700KB) ("{0:N0} KB" -f ($size / 1KB))

# ---------------------------------------------------------------------------------------------
Write-Host "`n== Load and leak check (no headset involved)"
$svc = Start-Canal @('--no-device')
try {
    for ($i = 0; $i -lt 300; $i++) { Hit $svc.Base '/' @{} | Out-Null }   # warm-up
    $first = Sample $svc.Process
    $bad = 0
    $mix = @(
        @{ Path = '/'; H = @{}; Want = 200 },
        @{ Path = '/api/state'; H = @{}; Want = 401 },
        @{ Path = '/api/state'; H = @{ 'X-Bridge-Token' = ('0' * 32) }; Want = 401 },
        @{ Path = '/nope'; H = @{}; Want = 404 },
        @{ Path = '/'; H = @{ 'Origin' = 'http://evil.example' }; Want = 403 }
    )
    $sw = [Diagnostics.Stopwatch]::StartNew()
    for ($i = 0; $i -lt $Requests; $i++) {
        $m = $mix[$i % $mix.Count]
        if ((Hit $svc.Base $m.Path $m.H) -ne $m.Want) { $bad++ }
    }
    $sw.Stop()
    $last = Sample $svc.Process
    Record "$Requests mixed requests" ($bad -eq 0) ("{0} wrong answers, {1:N0} requests/s" -f $bad, ($Requests / $sw.Elapsed.TotalSeconds))
    Check-Leak 'request path' $first $last
    Record 'still alive' (-not $svc.Process.HasExited) ''

    if ($Soak -gt 0) {
        Write-Host "  soaking for $Soak minutes..."
        $end = (Get-Date).AddMinutes($Soak)
        $series = @()
        while ((Get-Date) -lt $end) {
            for ($i = 0; $i -lt 200; $i++) { Hit $svc.Base '/' @{} | Out-Null }
            $series += (Sample $svc.Process)
            Start-Sleep -Seconds 5
        }
        Check-Leak "soak ($Soak min)" $series[0] $series[-1]
        $maxPriv = ($series | Measure-Object Private -Maximum).Maximum
        Record 'soak peak memory' ($maxPriv -lt 8MB) ("{0:N0} KB private at peak" -f ($maxPriv / 1KB))
    }
} finally { Stop-Canal $svc }

# ---------------------------------------------------------------------------------------------
if ($Hardware) {
    Write-Host "`n== Real headset, read-only"
    $svc = Start-Canal @()
    try {
        $before = Invoke-RestMethod "$($svc.Base)/api/state" -Headers $svc.Headers -TimeoutSec 30
        Record 'first state read' ($null -ne $before) ''
        $first = Sample $svc.Process
        $errors = 0
        $sw = [Diagnostics.Stopwatch]::StartNew()
        for ($i = 0; $i -lt 40; $i++) {
            try {
                Invoke-RestMethod "$($svc.Base)/api/battery" -Headers $svc.Headers -TimeoutSec 15 | Out-Null
                Invoke-RestMethod "$($svc.Base)/api/state" -Headers $svc.Headers -TimeoutSec 30 | Out-Null
            } catch { $errors++ }
        }
        $sw.Stop()
        $last = Sample $svc.Process
        Record '40 battery + 40 state reads' ($errors -eq 0) ("{0} errors, {1:N1} s total" -f $errors, $sw.Elapsed.TotalSeconds)
        Check-Leak 'device path' $first $last
        $after = Invoke-RestMethod "$($svc.Base)/api/state" -Headers $svc.Headers -TimeoutSec 30
        $same = ($before | ConvertTo-Json -Depth 8 -Compress) -eq ($after | ConvertTo-Json -Depth 8 -Compress)
        Record 'headset settings unchanged' $same 'state before and after the reads is identical'
    } finally { Stop-Canal $svc }
}

# ---------------------------------------------------------------------------------------------
Write-Host "`n== Summary"
$results | Format-Table -AutoSize | Out-String | Write-Host
$failedChecks = @($results | Where-Object Result -eq 'FAIL').Count
if ($failedChecks) { Write-Host "$failedChecks check(s) failed." -ForegroundColor Red; exit 1 }
Write-Host 'All checks passed.' -ForegroundColor Green
exit 0
