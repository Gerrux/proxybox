# Capture only the explicitly launched --demo process. No installed window is selected.
param(
    [string[]]$Scenes=@("up","wide","settings","flyout","browsers","apps","journal","conns","narrow","first-run","light","fault","down","locked","traffic"),
    [switch]$DebugBuild
)
$ErrorActionPreference="Stop"
Add-Type -AssemblyName System.Drawing
if (-not ("ProxyBoxDemoCapture" -as [type])) {
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public class ProxyBoxDemoCapture {
[StructLayout(LayoutKind.Sequential)] public struct Rect {public int Left,Top,Right,Bottom;}
[DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
[DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd,out Rect rect);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd,IntPtr hdc,uint flags);

}
"@
 }
$target = Join-Path (Split-Path $PSScriptRoot -Parent) 'target'
$profile = if($DebugBuild){"debug"}else{"release"}
$test = (Resolve-Path (Join-Path $target "$profile\pg-desktop.exe")).Path
$prevSize = $env:PROXYBOX_DEMO_SIZE
$prevDpi = [ProxyBoxDemoCapture]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
foreach($scene in $Scenes){
    if($scene -notmatch "^[a-z-]+$"){throw "Invalid demo scene"}
    $env:PROXYBOX_DEMO_SIZE=switch ($scene) { "wide" {"1280x800"} "narrow" {"380x520"} "first-run" {"380x520"} default {"1000x700"}}
    $log=Join-Path $target "$scene-error.log"
    $process=Start-Process -FilePath $test -ArgumentList @('--demo','--background-demo',"--$scene") -PassThru -WindowStyle Normal -RedirectStandardError $log
    try {
        for($i=0;$i -lt 100;$i++){
            Start-Sleep -Milliseconds 150
            $process.Refresh()
            if($process.HasExited){Get-Content $log -Tail 18;throw "Demo exited $($process.ExitCode)"}
            if($process.MainWindowHandle -ne [IntPtr]::Zero){break}
        }
        $window=$process.MainWindowHandle
        if($window -eq [IntPtr]::Zero){throw "No demo window"}
        Start-Sleep -Milliseconds 1350
        $process.Refresh()
        if ($process.HasExited) { Get-Content $log -Tail 10;throw "Demo exited early" }
        $window=$process.MainWindowHandle
        if ($process.MainWindowTitle -notlike "*GPUI demo*") { throw "Unexpected window" }
        $rect=[ProxyBoxDemoCapture+Rect]::new()
        [void][ProxyBoxDemoCapture]::GetClientRect($window,[ref]$rect)
        if ($rect.Right -eq 0){Get-Content $log -Tail 8; throw "No client area"}
        $bitmap = [Drawing.Bitmap]::new($rect.Right,$rect.Bottom)
        $graphics=[Drawing.Graphics]::FromImage($bitmap)
        $dc=$graphics.GetHdc()
        try {
            if (![ProxyBoxDemoCapture]::PrintWindow($window,$dc,3)) {throw "PrintWindow failed"}
        } finally { $graphics.ReleaseHdc($dc);$graphics.Dispose() }
        $file=Join-Path $target "gpui-$scene.png"
        $bitmap.Save($file,[Drawing.Imaging.ImageFormat]::Png)
        $bitmap.Dispose()
        Write-Output "$scene $($rect.Right)x$($rect.Bottom) $((Get-Item $file).Length)"
        Get-Content $log -Tail 5
    } finally { if(!$process.HasExited){Stop-Process -InputObject $process; $process.WaitForExit()} }
}


} finally {
    $env:PROXYBOX_DEMO_SIZE = $prevSize
    [void][ProxyBoxDemoCapture]::SetThreadDpiAwarenessContext($prevDpi)
}
