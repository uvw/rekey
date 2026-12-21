$ErrorActionPreference = 'Stop'

# Quits every rekey.exe that runs from this package before an upgrade or uninstall replaces
# its files, and records whether the daemon ran, so chocolateyinstall.ps1 starts it again.
$toolsDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$prefix = (Join-Path $toolsDir 'rekey') + '\'
$restartFlag = Join-Path ([IO.Path]::GetTempPath()) 'chocolatey-rekey-restart.txt'

# Callers wrap it in @(): a lone CimInstance has no Count.
function Get-RekeyProcess {
  Get-CimInstance Win32_Process -Filter "Name = 'rekey.exe'" | Where-Object {
    $_.ExecutablePath -and $_.ExecutablePath.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)
  }
}

$running = @(Get-RekeyProcess)
# chocolateyinstall.ps1 starts Rekey only in this session, so only a daemon here counts. The
# settings window and the updater run as `rekey.exe settings` and `rekey.exe update`.
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
$daemon = @($running | Where-Object {
    $_.SessionId -eq $session -and $_.CommandLine -notmatch '\s(settings|update)(\s|$)'
  })
Set-Content -LiteralPath $restartFlag -Value ([string]($daemon.Count -gt 0)) -Encoding Ascii
if ($running.Count -eq 0) {
  return
}

# WM_CLOSE lets Rekey release any key it holds and remove its tray icon. Windows reach only
# this session's desktop; anything left after the wait, such as another user's copy, is killed.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class RekeyWindows {
  delegate bool EnumProc(IntPtr hwnd, IntPtr param);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr param);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  static extern int GetClassNameW(IntPtr hwnd, StringBuilder name, int max);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);

  public static void Close(uint[] pids) {
    var wanted = new HashSet<uint>(pids);
    EnumWindows((hwnd, param) => {
      uint pid;
      GetWindowThreadProcessId(hwnd, out pid);
      if (wanted.Contains(pid)) {
        var name = new StringBuilder(256);
        GetClassNameW(hwnd, name, name.Capacity);
        var cls = name.ToString();
        if (cls.StartsWith("rekey.daemon.") || cls.StartsWith("rekey.settings.")) {
          PostMessageW(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero);
        }
      }
      return true;
    }, IntPtr.Zero);
  }
}
'@

Write-Host 'Quitting Rekey'
[RekeyWindows]::Close([uint32[]]@($running | ForEach-Object { [uint32]$_.ProcessId }))
$deadline = (Get-Date).AddSeconds(10)
while (@(Get-RekeyProcess).Count -gt 0 -and (Get-Date) -lt $deadline) {
  Start-Sleep -Milliseconds 200
}
foreach ($process in @(Get-RekeyProcess)) {
  Write-Warning "Rekey (process $($process.ProcessId)) didn't quit, so it's being stopped."
  Stop-Process -Id $process.ProcessId -Force -ErrorAction SilentlyContinue
}
