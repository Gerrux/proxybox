# Windows regression check. All messages are sent to our own --demo window.
param([string]$Executable = "$PSScriptRoot\..\target\release\pg-desktop.exe")
$ErrorActionPreference = 'Stop'
if (-not ('ProxyBoxTitlebar' -as [type])) {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class ProxyBoxTitlebar {
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int x, y; }
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point pt);
    [DllImport("user32.dll")] public static extern int GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr hwnd, uint message, int wParam, int lParam);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hwnd, uint message, int wParam, int lParam);
    static int Pack(Point p) { return (p.y << 16) | (p.x & 65535); }
    public static int Hit(IntPtr hwnd, int x, int y, bool doubleClick) {
        double scale = GetDpiForWindow(hwnd) / 96.0;
        var pt = new Point { x = (int)(x*scale), y = (int)(y*scale) };
        SendMessageW(hwnd, 0x200, 0, Pack(pt)); // WM_MOUSEMOVE updates GPUI's current hitbox.
        if (!ClientToScreen(hwnd, ref pt)) throw new Exception("ClientToScreen");
        int hit = (int)SendMessageW(hwnd, 0x84, 0, Pack(pt)); // WM_NCHITTEST
        if (doubleClick && hit == 2) { PostMessageW(hwnd, 0xA3, hit, Pack(pt)); PostMessageW(hwnd, 0xA2, hit, Pack(pt)); }
        return hit;
    }
}
"@
}
$oldDpi = [ProxyBoxTitlebar]::SetThreadDpiAwarenessContext([IntPtr](-4))
$oldSize = $env:PROXYBOX_DEMO_SIZE
$demo = $null
try {
    $env:PROXYBOX_DEMO_SIZE = '1000x700'
    $log = Join-Path $env:TEMP "proxybox-titlebar-$PID.log"
    $demo = Start-Process -RedirectStandardError $log -FilePath (Resolve-Path -LiteralPath $Executable).Path -ArgumentList @('--demo','--background-demo') -WindowStyle Normal -PassThru
    for ($i=0; $i -lt 100; ++$i) {
        Start-Sleep -Milliseconds 100
        $demo.Refresh()
        if ($demo.HasExited) { throw 'Demo exited early' }
        if ($demo.MainWindowTitle -like '*GPUI demo*') { break }
    }
    if ($demo.MainWindowTitle -notlike '*GPUI demo*') { throw 'Demo window not found' }
    $window = $demo.MainWindowHandle
    Start-Sleep -Milliseconds 900
    foreach ($x in 18,65,300,770,822,874,926,978) {
        $hit = [ProxyBoxTitlebar]::Hit($window,$x,16,$false)
        $expected = if ($x -lt 800) { 2 } else { 1 } # HTCAPTION vs HTCLIENT
        Write-Output "x=$x hit=$hit expected=$expected"
        if ($hit -ne $expected) { throw "Wrong caption hit at $x" }
    }
    if ([ProxyBoxTitlebar]::Hit($window,300,70,$false) -ne 1) { throw 'Caption overlaps content' }
    foreach ($maximized in $true,$false) {
        $demo.Refresh()
        if ($demo.HasExited) { throw "Demo exited $($demo.ExitCode)" }
        $window = $demo.MainWindowHandle
        # После разворота прежняя точка клиента переехала на экране.
        # Проведём мышью к ней, чтобы GPUI пересчитал область под курсором
        # даже при повторном клике с теми же координатами внутри окна.
        [void][ProxyBoxTitlebar]::Hit($window,280,16,$false)
        $hit = [ProxyBoxTitlebar]::Hit($window,300,16,$true)
        Write-Output "Double-click hit=$hit expected maximized=$maximized"
        Start-Sleep -Milliseconds 650
        $demo.Refresh()
        if ($demo.HasExited) { throw "Demo exited $($demo.ExitCode)" }
        $window = $demo.MainWindowHandle
        Write-Output "HWND=$window maximized=$([ProxyBoxTitlebar]::IsZoomed($window))"
        if ([ProxyBoxTitlebar]::IsZoomed($window) -ne $maximized) { throw 'Double-click failed' }
    }
    Write-Output 'Maximize and restore passed'
} finally {
    if ($demo -and !$demo.HasExited) { Stop-Process -InputObject $demo; $demo.WaitForExit() }
    if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 10; Remove-Item -LiteralPath $log }
    $env:PROXYBOX_DEMO_SIZE = $oldSize
    [void][ProxyBoxTitlebar]::SetThreadDpiAwarenessContext($oldDpi)
}
