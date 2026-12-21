$ErrorActionPreference = 'Stop'

$toolsDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$exe = Join-Path $toolsDir 'rekey\rekey.exe'
$restartFlag = Join-Path ([IO.Path]::GetTempPath()) 'chocolatey-rekey-restart.txt'
Remove-Item -LiteralPath $restartFlag -Force -ErrorAction SilentlyContinue

$programs = [Environment]::GetFolderPath('CommonPrograms')
Remove-Item -LiteralPath (Join-Path $programs 'Rekey.lnk') -Force -ErrorAction SilentlyContinue

# Start with Windows is a value each user sets in their own HKCU. This script reaches the
# right one only when the account that runs it is the one signed in at the desktop, not when
# another account approved the elevation, so it removes the value only then, and only when
# it starts this package's rekey.exe.
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approvedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$me = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$session = [Diagnostics.Process]::GetCurrentProcess().SessionId
$desktopUsers = @(Get-CimInstance Win32_Process -Filter "Name = 'explorer.exe'" |
    Where-Object SessionId -Eq $session |
    ForEach-Object { (Invoke-CimMethod -InputObject $_ -MethodName GetOwnerSid).Sid })
$value = (Get-ItemProperty -LiteralPath $runKey -Name rekey -ErrorAction SilentlyContinue).rekey
$ours = $value -and ($value -eq "`"$exe`"" -or $value -eq $exe)

if ($ours -and $desktopUsers -contains $me) {
  Remove-ItemProperty -LiteralPath $runKey -Name rekey
  Remove-ItemProperty -LiteralPath $approvedKey -Name rekey -ErrorAction SilentlyContinue
  Write-Host 'Removed Rekey from Start with Windows.'
} else {
  Write-Host @'
Each user who turned on Start with Windows still has a "rekey" startup entry, which now
points at a missing file. To remove it, that user runs:
  reg delete HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v rekey /f
'@
}
Write-Host 'Your Rekey settings stay in %APPDATA%\rekey and %LOCALAPPDATA%\rekey. Delete those folders to remove them.'
