<#
.SYNOPSIS
  Shared pieces of the installer tests that start Rekey: finding the build tools, building
  the test copies, a fake GitHub on 127.0.0.1, and the user's own Rekey's state.

.DESCRIPTION
  Dot-source it: . (Join-Path $PSScriptRoot "test-helpers.ps1"). Every process it starts
  opens no console window.
#>

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$installTestName = "Rekey Install Test"
$installTestInstance = $null
$installTestDaemon = $null
$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"

Add-Type -Namespace RekeyTest -Name Win -MemberDefinition @'
[DllImport("user32", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
[DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
[DllImport("user32")] public static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
'@

# Answers GET and HEAD for the files under a folder, from a thread of this process, and
# remembers each path asked for.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;

public sealed class RekeyTestServer {
  readonly TcpListener listener = new TcpListener(IPAddress.Loopback, 0);
  readonly string root;
  public readonly List<string> Requests = new List<string>();
  public int Port { get { return ((IPEndPoint)listener.LocalEndpoint).Port; } }

  public RekeyTestServer(string root) {
    this.root = Path.GetFullPath(root);
    listener.Start();
    var thread = new Thread(Serve);
    thread.IsBackground = true;
    thread.Start();
  }

  public void Stop() { listener.Stop(); }

  public string[] Asked() { lock (Requests) { return Requests.ToArray(); } }

  void Serve() {
    while (true) {
      TcpClient client;
      try { client = listener.AcceptTcpClient(); } catch { return; }
      ThreadPool.QueueUserWorkItem(_ => Answer(client));
    }
  }

  // An exception that leaves a thread-pool thread ends the whole process, so every request,
  // however malformed, gets an answer or a closed connection and nothing more.
  void Answer(TcpClient client) {
    using (client)
    using (var stream = client.GetStream()) {
      try {
        var reader = new StreamReader(stream, Encoding.ASCII);
        var parts = (reader.ReadLine() ?? "").Split(' ');
        string line;
        while (!string.IsNullOrEmpty(line = reader.ReadLine())) { }
        var method = parts[0];
        string file;
        try {
          var path = parts.Length > 1 ? Uri.UnescapeDataString(parts[1].Split('?')[0]) : "/";
          lock (Requests) { Requests.Add(method + " " + path); }
          file = Path.GetFullPath(Path.Combine(root, path.TrimStart('/').Replace('/', '\\')));
        } catch (Exception e) when (e is ArgumentException || e is NotSupportedException || e is PathTooLongException) {
          // A path Windows can't name, such as one holding a NUL character.
          Send(stream, method, "400 Bad Request", Encoding.ASCII.GetBytes("{\"message\":\"Bad Request\"}"));
          return;
        }
        var found = file.StartsWith(root + "\\", StringComparison.OrdinalIgnoreCase) && File.Exists(file);
        var body = found ? File.ReadAllBytes(file) : Encoding.ASCII.GetBytes("{\"message\":\"Not Found\"}");
        Send(stream, method, found ? "200 OK" : "404 Not Found", body);
      } catch (Exception) { }
    }
  }

  static void Send(Stream stream, string method, string status, byte[] body) {
    var head = string.Format("HTTP/1.1 {0}\r\nContent-Type: application/octet-stream\r\nContent-Length: {1}\r\nConnection: close\r\n\r\n",
      status, body.Length);
    var bytes = Encoding.ASCII.GetBytes(head);
    stream.Write(bytes, 0, bytes.Length);
    if (method != "HEAD") stream.Write(body, 0, body.Length);
  }
}
'@

# Names this run's instance, such as installtest-update-<pid>. Each run's copies get their own
# window class, mutexes, Run value, and WebView2 profile, so two test runs at once never find
# each other's copies.
function Use-TestInstance([string]$name) {
  $script:installTestInstance = $name
  $script:installTestDaemon = "rekey.daemon.$name"
}

function Wait-Until([scriptblock]$condition, [int]$seconds = 30) {
  $deadline = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $deadline) {
    if (& $condition) { return $true }
    Start-Sleep -Milliseconds 250
  }
  return [bool](& $condition)
}

# The process that owns a window of $class, or $null.
function Get-WindowProcess([string]$class) {
  $hwnd = [RekeyTest.Win]::FindWindowW($class, [NullString]::Value)
  if ($hwnd -eq [IntPtr]::Zero) { return $null }
  $id = [uint32]0
  [RekeyTest.Win]::GetWindowThreadProcessId($hwnd, [ref]$id) | Out-Null
  Get-Process -Id $id -ErrorAction SilentlyContinue
}

# Quits the Rekey that owns a window of $class the way its tray menu does, then stops it if
# it's still there after $seconds. Returns whether it quit by itself.
function Stop-RekeyWindow([string]$class, [int]$seconds = 10) {
  $process = Get-WindowProcess $class
  if (-not $process) { return $true }
  $hwnd = [RekeyTest.Win]::FindWindowW($class, [NullString]::Value)
  [RekeyTest.Win]::PostMessageW($hwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
  if ($process.WaitForExit($seconds * 1000)) { return $true }
  Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
  return $false
}

# Starts $exe with $arguments and no window, waits, and returns the exit code. $environment
# adds variables for the child only. -Capture collects a console tool's output and prints it
# when the tool fails. Never capture a program that starts others, such as an installer or
# rekey.exe: they inherit the pipe, and the read would wait for them too.
function Invoke-Hidden([string]$exe, [string[]]$arguments = @(), [hashtable]$environment = @{},
  [int]$seconds = 600, [switch]$Capture) {
  $info = [Diagnostics.ProcessStartInfo]::new($exe)
  foreach ($argument in $arguments) { $info.ArgumentList.Add($argument) }
  $info.UseShellExecute = $false
  $info.CreateNoWindow = $true
  $info.RedirectStandardOutput = $info.RedirectStandardError = [bool]$Capture
  foreach ($name in $environment.Keys) { $info.Environment[$name] = $environment[$name] }
  $process = [Diagnostics.Process]::Start($info)
  if ($Capture) {
    $stdout = $process.StandardOutput.ReadToEndAsync()
    $stderr = $process.StandardError.ReadToEndAsync()
  }
  if (-not $process.WaitForExit($seconds * 1000)) {
    $process.Kill($true)
    throw "$exe $arguments didn't finish within $seconds seconds"
  }
  if ($Capture -and $process.ExitCode -ne 0) {
    Write-Host $stdout.Result
    Write-Host $stderr.Result
  }
  return $process.ExitCode
}

# The user's own Rekey: its Run value, install, config, and running daemon, to compare at
# the end. Reads only.
function Get-OwnRekey() {
  $exe = Join-Path $env:LOCALAPPDATA "Programs\Rekey\rekey.exe"
  $config = Join-Path $env:APPDATA "rekey\config.toml"
  [pscustomobject]@{
    Run = (Get-ItemProperty $runKey -Name rekey -ErrorAction SilentlyContinue).rekey
    Uninstall = (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rekey" -ErrorAction SilentlyContinue).DisplayVersion
    Exe = if (Test-Path $exe) { (Get-Item $exe).LastWriteTimeUtc.ToString("o") } else { $null }
    Config = if (Test-Path $config) { (Get-FileHash $config).Hash } else { $null }
    Daemon = (Get-WindowProcess "rekey.daemon.default").Id
  } | ConvertTo-Json -Compress
}

# Empties $root for a run, refusing a folder that has files but no marker from an earlier one.
function Reset-TestRoot([string]$root) {
  $marker = Join-Path $root ".rekey-installtest"
  if ((Test-Path $root) -and -not (Test-Path $marker) -and (Get-ChildItem -Force $root | Select-Object -First 1)) {
    throw "$root has files a test didn't make, so it won't empty it. Pick another -Root."
  }
  Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force -Path $root | Out-Null
  New-Item -ItemType File -Path $marker | Out-Null
}

function Find-Makensis([string]$given) {
  if ($given) { return $given }
  $found = Get-Command makensis -ErrorAction SilentlyContinue
  if ($found) { return $found.Source }
  $candidates = @(
    "${env:ProgramFiles(x86)}\NSIS\makensis.exe",
    "$env:ProgramFiles\NSIS\makensis.exe",
    "$env:LOCALAPPDATA\tauri\NSIS\makensis.exe"
  ) + @(Get-ChildItem "$env:USERPROFILE\tools", "$env:LOCALAPPDATA\Programs" -Recurse -Depth 3 -Filter makensis.exe -ErrorAction SilentlyContinue |
      ForEach-Object FullName)
  $hit = $candidates | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
  if (-not $hit) { throw "No makensis; install NSIS 3 or pass -Makensis." }
  return $hit
}

# Puts wix on the PATH for this process: from the PATH, the dotnet global tools, or a
# --tool-path install under target\tools.
function Find-Wix() {
  if (Get-Command wix -ErrorAction SilentlyContinue) { return }
  foreach ($dir in "$env:USERPROFILE\.dotnet\tools", (Join-Path $repo "target\tools")) {
    if (Test-Path (Join-Path $dir "wix.exe")) {
      $env:PATH = "$dir;$env:PATH"
      return
    }
  }
  throw "No wix; run: dotnet tool install --global wix --version 7.0.1"
}

# minisign from the PATH, or minisign 2.0.1 from its release, checked against its SHA-256.
function Find-Minisign([string]$given, [string]$toolsDir) {
  if ($given) { return $given }
  $found = Get-Command minisign -ErrorAction SilentlyContinue
  if ($found) { return $found.Source }
  $zip = Join-Path $toolsDir "minisign-2.0.1-win64.zip"
  New-Item -ItemType Directory -Force $toolsDir | Out-Null
  Invoke-WebRequest -UseBasicParsing -OutFile $zip "https://github.com/jedisct1/minisign/releases/download/2.0.1/minisign-2.0.1-win64.zip"
  if ((Get-FileHash $zip).Hash -ne "C96DBA875B7B8AD9C0E5F1341182EE1854F03F8B0315DFD7FAA39A9770297BF9") {
    throw "minisign-2.0.1-win64.zip doesn't match its SHA-256"
  }
  Expand-Archive $zip (Join-Path $toolsDir "minisign") -Force
  return Join-Path $toolsDir "minisign\minisign-win64\x86_64\minisign.exe"
}

# The arguments that make $minisign generate an Ed25519 key pair with no password. Rekey
# verifies only Ed25519 keys. minisign 2.0 and later make an SLH-DSA key unless given -E,
# which earlier versions reject.
function Get-MinisignKeyArgs([string]$minisign) {
  $info = [Diagnostics.ProcessStartInfo]::new($minisign, "-v")
  $info.UseShellExecute = $false
  $info.CreateNoWindow = $true
  $info.RedirectStandardOutput = $true
  $process = [Diagnostics.Process]::Start($info)
  $output = $process.StandardOutput.ReadToEnd()
  $process.WaitForExit()
  if ($output -notmatch '^minisign (\d+\.\d+(\.\d+)?)') { throw "Can't read the version of $minisign" }
  if ([version]$Matches[1] -ge [version]"2.0") { return @("-G", "-W", "-E") }
  return @("-G", "-W")
}

# Builds rekey.exe with the install-test feature as each of $versions, from a copy of the
# workspace whose version is changed, and returns a folder per version holding rekey.exe and
# WebView2Loader.dll. The copies are the instance Use-TestInstance named, trust $publicKey,
# and keep their files in $dataDir. They're debug builds, which the feature requires, and
# they share one target folder.
function Build-InstallTestRekey([string]$root, [string[]]$versions, [string]$publicKey, [string]$dataDir) {
  if (-not $installTestInstance) { throw "Call Use-TestInstance before Build-InstallTestRekey" }
  $target = Join-Path $root "cargo-target"
  $bins = @{}
  foreach ($version in $versions) {
    $source = Join-Path $root "src-$version"
    New-Item -ItemType Directory -Force $source | Out-Null
    foreach ($item in "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo", "crates", "third_party", "assets") {
      Copy-Item -Recurse -Force (Join-Path $repo $item) $source
    }
    $manifest = Join-Path $source "Cargo.toml"
    $text = Get-Content -Raw $manifest
    $changed = $text -replace '(?m)^version = "[^"]+"', "version = `"$version`""
    if ($changed -eq $text) { throw "Cargo.toml has no workspace version line" }
    [IO.File]::WriteAllText($manifest, $changed)
    Write-Host "Building the $installTestInstance rekey.exe $version"
    $code = Invoke-Hidden -Capture "cargo" @("build", "--quiet", "-p", "rekey", "--features", "install-test",
      "--manifest-path", $manifest) @{
      # Not --target-dir: build.rs finds the target folder from this when build.build-dir
      # moves the build folder elsewhere.
      CARGO_TARGET_DIR = $target
      REKEY_INSTALL_TEST_KEY = $publicKey
      REKEY_INSTALL_TEST_DATA_DIR = $dataDir
      REKEY_INSTALL_TEST_INSTANCE = $installTestInstance
    }
    if ($code -ne 0) { throw "cargo build of $version failed" }
    $bin = Join-Path $root "bin-$version"
    New-Item -ItemType Directory -Force $bin | Out-Null
    Copy-Item (Join-Path $target "debug\rekey.exe"), (Join-Path $target "debug\WebView2Loader.dll") $bin
    $bins[$version] = $bin
  }
  return $bins
}

# A config that remaps nothing and never checks for updates, so a test daemon leaves the
# keyboard alone while it runs.
function Write-InertConfig([string]$dataDir) {
  New-Item -ItemType Directory -Force $dataDir | Out-Null
  $groups = "cmd_as_ctrl", "text_navigation", "apps_windows", "system", "win_key_chord", "typography",
    "language_switch", "finder_keys", "terminal_copy"
  $lines = @("[groups]") + ($groups | ForEach-Object { "$_ = false" }) + @("", "[updates]", "enabled = false")
  Set-Content (Join-Path $dataDir "config.toml") $lines -Encoding utf8NoBOM
}
