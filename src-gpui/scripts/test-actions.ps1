# Run after cargo build. Send input only to the newly started debug demo.
# Assertions read its synthetic state, not the user's service or clipboard.
$ErrorActionPreference = 'Stop'
if (-not ('ProxyBoxActionTest' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class ProxyBoxActionTest {
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window,uint msg,int key,int position);
    public static void Send(IntPtr window, uint process, uint msg, int key, int position) {
        uint pid;
        if(GetWindowThreadProcessId(window, out pid) == 0 || process!=pid || !PostMessageW(window,msg,key,position))
            throw new Exception("Demo window is no longer available");
    }
}
"@
}
function Send-DemoClick([int]$X,[int]$Y,[switch]$Right) {
    $button = if ($Right) { 0x204 } else { 0x201 }
    $mask = if ($Right) { 2 } else { 1 }
    $scale = [ProxyBoxActionTest]::GetDpiForWindow($window) / 96.0
    $pos = ([int]($Y*$scale) -shl 16) + [int]($X*$scale)
    [ProxyBoxActionTest]::Send($window,$demo.Id,0x200,0,$pos)
    Start-Sleep -Milliseconds 45
    [ProxyBoxActionTest]::Send($window,$demo.Id,$button,$mask,$pos)
    Start-Sleep -Milliseconds 50
    [ProxyBoxActionTest]::Send($window,$demo.Id,($button+1),0,$pos)
    Start-Sleep -Milliseconds 150
}
function Send-DemoDrag([int]$X,[int]$Y,[int]$EndX) {
    $scale = [ProxyBoxActionTest]::GetDpiForWindow($window) / 96.0
    $row = ([int]($Y*$scale) -shl 16)
    $start = $row + [int]($X*$scale)
    $end = $row + [int]($EndX*$scale)
    [ProxyBoxActionTest]::Send($window,$demo.Id,0x200,0,$start)
    Start-Sleep -Milliseconds 60
    [ProxyBoxActionTest]::Send($window,$demo.Id,0x201,1,$start)
    Start-Sleep -Milliseconds 70
    [ProxyBoxActionTest]::Send($window,$demo.Id,0x200,1,$end)
    Start-Sleep -Milliseconds 100
    [ProxyBoxActionTest]::Send($window,$demo.Id,0x202,0,$end)
    Start-Sleep -Milliseconds 120
}
function Send-DemoKey([int]$Code) {
    [ProxyBoxActionTest]::Send($window,$demo.Id,0x100,$Code,1)
    Start-Sleep -Milliseconds 55
    [ProxyBoxActionTest]::Send($window,$demo.Id,0x101,$Code,(-1073741823))
    Start-Sleep -Milliseconds 125
}
function Assert-DemoState([string]$Label,[hashtable]$Expected) {
    for ($i=0; $i -lt 24; $i++) {
        if ($demo.HasExited) { throw "Demo exited during $Label" }
        $line=Get-Content -LiteralPath $log -Tail 10 | Where-Object { $_ -like 'UI *' } | Select-Object -Last 1
        if ($line) {
            $state=$line.Substring(3) | ConvertFrom-Json
            $matchesAll=$true
            foreach ($key in $Expected.Keys) {
                $actual=$state
                foreach($part in $key.Split('.')) { $actual=$actual.$part }
                if ($actual -ne $Expected[$key]) { $matchesAll=$false; break }
            }
            if ($matchesAll) { Write-Output "PASS $Label"; return }
        }
        Start-Sleep -Milliseconds 70
    }
    throw "$Label expected $($Expected | ConvertTo-Json -Compress), last state $line"
}
function Invoke-DemoCase([string]$Scene, [scriptblock]$Test) {
    $demo=$null
    try {
        $demo=Start-Process -FilePath $exe -ArgumentList @('--demo','--trace-ui','--background-demo',"--$Scene") -WindowStyle Normal -PassThru -RedirectStandardError $log
        for ($i=0;$i -lt 100;$i++) {
            Start-Sleep -Milliseconds 100
            $demo.Refresh()
            if ($demo.HasExited) { throw "Demo exited early" }
            if ($demo.MainWindowTitle -like '*GPUI demo*') { break }
        }
        if ($demo.MainWindowTitle -notlike '*GPUI demo*') { throw 'No demo window' }
        $window=$demo.MainWindowHandle
        Start-Sleep -Milliseconds 650
        & $Test
    } catch {
        Get-Content -LiteralPath $log -Tail 5
        throw
    } finally {
        if ($demo -and !$demo.HasExited) { Stop-Process -InputObject $demo; $demo.WaitForExit() }
    }
}
$oldSize=$env:PROXYBOX_DEMO_SIZE
$exe=Join-Path $env:TEMP "proxybox-demo-actions-$PID.exe"
$log=Join-Path $env:TEMP "proxybox-demo-actions-$PID.log"
$tab=9
$enter=13
$esc=27
$space=32
try {
    Copy-Item -LiteralPath "$PSScriptRoot\..\target\debug\pg-desktop.exe" -Destination $exe
    $env:PROXYBOX_DEMO_SIZE='1000x700'
    Invoke-DemoCase journal-audit {
        Send-DemoClick 849 218
        Assert-DemoState 'Only errors' @{'journal.only_bad'=$true}
        Send-DemoClick 255 253
        Assert-DemoState 'Expand error' @{'journal.expanded'=1}
        Send-DemoKey $space
        Assert-DemoState 'Space collapses once' @{'journal.expanded'=0}
        Send-DemoKey $enter
        Assert-DemoState 'Enter expands once' @{'journal.expanded'=1}
        Send-DemoDrag 362 252 245
        Assert-DemoState 'Select a fragment without collapsing' @{'journal.expanded'=1;'journal.selected'=$true}
        Send-DemoClick 935 218
        Assert-DemoState 'Copy filtered log (simulated)' @{'journal.copied'=$true}
        Send-DemoClick 798 218
        Assert-DemoState 'All events' @{'journal.only_bad'=$false}
    }
    Invoke-DemoCase profiles-audit {
        Assert-DemoState 'Profile fixture' @{profiles=8}
        Send-DemoClick 204 432 -Right
        Assert-DemoState 'Right click opens node menu' @{profile_layer='menu'}
        Send-DemoClick 284 580
        Assert-DemoState 'Node menu shows QR' @{profile_layer='qr'}
        Send-DemoKey $esc
        Assert-DemoState 'Escape after menu becomes QR' @{profile_layer='none';modal=$false}
        Send-DemoClick 945 216
        Assert-DemoState 'Import form' @{profile_layer='import';editing=$true}
        foreach ($c in 'https://audit-import.example.invalid/list'.ToCharArray()) {
            [ProxyBoxActionTest]::Send($window,$demo.Id,0x102,[int]$c,1)
        }
        Start-Sleep -Milliseconds 150
        Send-DemoKey $enter
        Assert-DemoState 'Preview before applying' @{profiles=8;profile_layer='preview'}
        Send-DemoClick 702 410
        Assert-DemoState 'Apply imports one profile' @{profiles=9;profile_layer='import'}
        Send-DemoKey $esc
        Assert-DemoState 'Escape after Apply disappears' @{profiles=9;modal=$false}
    }
    Invoke-DemoCase up {
        Assert-DemoState 'Initial state' @{tab='Profiles';tunnel='up';scope='split'}
        Send-DemoClick 453 58
        Assert-DemoState 'Power off' @{tunnel='off'}
        Send-DemoClick 453 58
        Assert-DemoState 'Power on' @{tunnel='up'}
        Send-DemoClick 90 116
        Assert-DemoState 'Scope menu' @{scope_menu=$true}
        Send-DemoKey $esc
        Assert-DemoState 'Escape cancels menu' @{modal=$false;scope='split'}
        Send-DemoClick 90 116
        Send-DemoKey 40
        Send-DemoKey 40
        Send-DemoKey $enter
        Assert-DemoState 'Arrow keys select whole machine' @{scope='all';modal=$false}
        Send-DemoClick 90 116
        Send-DemoClick 125 365
        Assert-DemoState 'Mouse selects split' @{scope='split';modal=$false}
        foreach($item in @(@(292,'Apps'),@(346,'Journal'),@(397,'Browsers'),@(450,'Conns'),@(232,'Profiles'))) {
            Send-DemoClick 40 $item[0]
            Assert-DemoState "Rail $($item[1])" @{tab=$item[1]}
        }
        Send-DemoClick 823 16
        Assert-DemoState 'Settings' @{settings=$true}
        Send-DemoClick 599 313
        Send-DemoKey 39
        Send-DemoKey $enter
        Assert-DemoState 'Arrow and Enter select English' @{lang='en'}
        Send-DemoKey 37
        Send-DemoKey $space
        Assert-DemoState 'Arrow and Space restore Russian' @{lang='ru'}
        Send-DemoKey $esc
        Assert-DemoState 'Escape closes settings' @{settings=$false}
        Send-DemoClick 945 216
        Assert-DemoState 'Import gets focus' @{modal=$true;editing=$true}
        Send-DemoKey $esc
        Assert-DemoState 'Escape closes import' @{modal=$false;editing=$false}
        Send-DemoClick 978 15
        Assert-DemoState 'Close dialog' @{close=$true;remember=$false}
        Send-DemoClick 335 392
        Assert-DemoState 'Remember checkbox' @{remember=$true}
        Send-DemoKey $esc
        Assert-DemoState 'Cancel close' @{close=$false}
        Send-DemoClick 978 15
        Assert-DemoState 'Cancel did not save' @{close=$true;remember=$false}
        Send-DemoKey $tab
        Send-DemoKey $enter
        if (!$demo.WaitForExit(2000)) {throw 'Enter failed to choose Quit'}
        Write-Output 'PASS Tab and Enter choose Quit'
    }
    Invoke-DemoCase locked {
        Send-DemoClick 92 116
        Send-DemoClick 132 240
        Assert-DemoState 'Switch away from empty whitelist' @{scope='all'}
        Send-DemoClick 92 116
        Send-DemoClick 100 161
        Assert-DemoState 'Empty whitelist asks first' @{confirmation=$true;scope='all'}
        Send-DemoClick 620 502
        Assert-DemoState 'Outside click disarms' @{modal=$false;confirmation=$false;scope='all'}
        Send-DemoClick 92 116
        Send-DemoClick 100 161
        Send-DemoClick 100 161
        Assert-DemoState 'Empty whitelist requires confirmation' @{scope='whitelist';modal=$false}
    }
    Invoke-DemoCase down {
        Send-DemoClick 444 97
        Assert-DemoState 'Open diagnostics' @{diagnostic=$true;modal=$true}
        Send-DemoKey $tab
        Send-DemoKey $tab
        Send-DemoKey $enter
        Assert-DemoState 'Keyboard activates copy in isolated diagnostics' @{copied=$true}
        Send-DemoKey $esc
        Assert-DemoState 'Close diagnostics' @{diagnostic=$false;modal=$false}
    }
    $env:PROXYBOX_DEMO_SIZE='380x520'
    Invoke-DemoCase first-run {
        Send-DemoClick 354 357
        Assert-DemoState 'Compact import' @{modal=$true;editing=$true}
        Send-DemoKey $esc
        Assert-DemoState 'Compact cancel' @{modal=$false}
    }
} finally {
    $env:PROXYBOX_DEMO_SIZE=$oldSize
    foreach ($file in $exe,$log) { if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file } }
}
