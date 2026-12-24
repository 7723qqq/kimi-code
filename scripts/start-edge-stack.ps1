param(
  [int]$NpuPort = 8091,
  [int]$GpuPort = 8090,
  [string]$GuardMode = "shadow",
  [double]$InterferenceThreshold = 0.02,
  [switch]$Build,
  [switch]$PrintEnvOnly,
  [switch]$Stop,
  [int]$UpstreamPort = 8080,
  [string]$ErrorPath,
  [guid]$WorkerToken = [guid]::Empty,
  [int]$LauncherId,
  [long]$LauncherStartedAt
)

$ErrorActionPreference = "Stop"
$NpuScript = Join-Path $PSScriptRoot "start-npu-memory.ps1"
$GpuScript = Join-Path $PSScriptRoot "start-memory-llm.ps1"
$StateDir = Join-Path $env:LOCALAPPDATA "kimi-code"
$StatePath = Join-Path $StateDir "edge-stack-owner.json"
$PowerShell = Join-Path ([Environment]::SystemDirectory) "WindowsPowerShell\v1.0\powershell.exe"
$ShellArgs = @("-NoProfile", "-ExecutionPolicy", "Bypass")
$Invariant = [Globalization.CultureInfo]::InvariantCulture
$ThresholdArg = $InterferenceThreshold.ToString($Invariant)

function Initialize-JobSupport {
  Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

public static class EdgeStackJob {
    [StructLayout(LayoutKind.Sequential)]
    private struct BasicLimits {
        public long PerProcessTime, PerJobTime;
        public uint Flags;
        public UIntPtr MinimumWorkingSet, MaximumWorkingSet;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint PriorityClass, SchedulingClass;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ExtendedLimits {
        public BasicLimits Basic;
        public ulong ReadOperations, WriteOperations, OtherOperations;
        public ulong ReadBytes, WriteBytes, OtherBytes;
        public UIntPtr ProcessMemory, JobMemory, PeakProcessMemory, PeakJobMemory;
    }

    [DllImport("kernel32.dll")]
    private static extern void SetLastError(uint error);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern SafeFileHandle CreateJobObject(IntPtr attributes, string name);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern SafeFileHandle OpenJobObject(uint access, bool inherit, string name);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetInformationJobObject(SafeFileHandle job, int infoClass,
        ref ExtendedLimits limits, uint size);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool AssignProcessToJobObject(SafeFileHandle job, IntPtr process);
    [DllImport("kernel32.dll")]
    private static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern SafeFileHandle OpenProcess(uint access, bool inherit, uint id);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool IsProcessInJob(SafeFileHandle process, SafeFileHandle job, out bool result);

    public static SafeFileHandle OwnCurrentProcess(string name) {
        SetLastError(0);
        var job = CreateJobObject(IntPtr.Zero, name);
        int creationError = Marshal.GetLastWin32Error();
        try {
            if (job.IsInvalid || creationError == 183) throw new Win32Exception(creationError);
            var limits = new ExtendedLimits();
            limits.Basic.Flags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            if (!SetInformationJobObject(job, 9, ref limits, (uint)Marshal.SizeOf(typeof(ExtendedLimits))) ||
                !AssignProcessToJobObject(job, GetCurrentProcess())) throw new Win32Exception();
            return job;
        } catch {
            job.Dispose();
            throw;
        }
    }

    public static bool OwnsProcess(string name, uint id) {
        using (var job = OpenJobObject(4, false, name)) // JOB_OBJECT_QUERY
        using (var process = OpenProcess(0x0400, false, id)) { // PROCESS_QUERY_INFORMATION
            bool result;
            return !job.IsInvalid && !process.IsInvalid && IsProcessInJob(process, job, out result) && result;
        }
    }
}
'@
}

function Start-Worker {
  $launcher = Get-Process -Id $LauncherId
  $null = $launcher.Handle
  if ($launcher.HasExited -or $launcher.StartTime.ToUniversalTime().Ticks -ne $LauncherStartedAt) { return }
  $readySignal = [Threading.EventWaitHandle]::OpenExisting("Local\KimiEdgeReady-$WorkerToken")
  Initialize-JobSupport
  $job = [EdgeStackJob]::OwnCurrentProcess("Local\KimiEdge-$WorkerToken")
  try {
    if ($launcher.HasExited) { return }
    $npuArgs = $ShellArgs + @("-File", ('"{0}"' -f $NpuScript), "-Port", "$NpuPort", "-InterferenceThreshold", $ThresholdArg)
    $gpuArgs = $ShellArgs + @("-File", ('"{0}"' -f $GpuScript), "-Port", "$GpuPort", "-UpstreamPort", "$UpstreamPort")
    if (-not $Build) { $gpuArgs += "-NoBuild" }
    $npu = Start-Process -FilePath $PowerShell -ArgumentList $npuArgs -WindowStyle Hidden -PassThru `
      -RedirectStandardOutput (Join-Path $StateDir "npu-memory-server.log") `
      -RedirectStandardError (Join-Path $StateDir "npu-memory-server.err.log")
    $gpu = Start-Process -FilePath $PowerShell -ArgumentList $gpuArgs -WindowStyle Hidden -PassThru `
      -RedirectStandardOutput (Join-Path $StateDir "memory-llm-sidecar.log") `
      -RedirectStandardError (Join-Path $StateDir "memory-llm-sidecar.err.log")
    $committed = $false
    while (-not $npu.HasExited -and -not $gpu.HasExited) {
      if (-not $committed) {
        $committed = $readySignal.WaitOne(0)
        if (-not $committed -and $launcher.HasExited) { break }
      }
      Start-Sleep -Milliseconds 250
    }
  } finally {
    $readySignal.Dispose()
    $launcher.Dispose()
    $job.Dispose()
  }
}

function Get-StackOwner($state) {
  if ($null -eq $state) { return }
  $token = [guid]::Empty
  if (-not [guid]::TryParse([string]$state.token, [ref]$token) -or $token -eq [guid]::Empty) {
    throw "Invalid Edge stack owner token in $StatePath"
  }
  $owner = Get-Process -Id ([int]$state.id) -ErrorAction SilentlyContinue
  if (-not $owner) { return }
  try {
    $null = $owner.Handle
    if ($owner.HasExited -or [string]$owner.StartTime.ToUniversalTime().Ticks -ne [string]$state.startedAt) { return }
    $record = Get-CimInstance Win32_Process -Filter "ProcessId = $($owner.Id)"
    if (-not $record.CommandLine -or $record.CommandLine -notmatch " -WorkerToken $token(?: |$)" -or
        -not [EdgeStackJob]::OwnsProcess("Local\KimiEdge-$token", $owner.Id)) {
      throw "Could not verify the identity of Edge stack supervisor PID $($owner.Id)."
    }
    return $owner
  } catch {
    if (-not $owner.HasExited) { throw }
  }
}

function Stop-StackOwner($owner) {
  if (-not $owner.HasExited) {
    try { $owner.Kill() } catch { if (-not $owner.HasExited) { throw } }
  }
  if (-not $owner.WaitForExit(5000)) { throw "Edge stack supervisor PID $($owner.Id) did not exit." }
}

function Get-Listeners([int[]]$ports) {
  Get-NetTCPConnection -State Listen | Where-Object {
    $_.LocalPort -in $ports -and $_.LocalAddress -in @("127.0.0.1", "0.0.0.0", "::", "::ffff:127.0.0.1")
  }
}

function Test-StackHealth($owner, [guid]$token) {
  if ($owner.HasExited) { return $false }
  $listeners = @(Get-Listeners @($NpuPort, $GpuPort))
  foreach ($port in @($NpuPort, $GpuPort)) {
    $matches = @($listeners | Where-Object LocalPort -eq $port)
    if (-not $matches.Count) { return $false }
    foreach ($listener in $matches) {
      if (-not [EdgeStackJob]::OwnsProcess("Local\KimiEdge-$token", $listener.OwningProcess)) {
        throw "Port $port is already in use by PID $($listener.OwningProcess) outside the Edge stack."
      }
    }
  }
  try {
    $npuHealth = Invoke-RestMethod -Uri "http://127.0.0.1:$NpuPort/health" -TimeoutSec 2
    $gpuHealth = Invoke-RestMethod -Uri "http://127.0.0.1:$GpuPort/health" -TimeoutSec 2
    return $npuHealth.status -eq "ok" -and $gpuHealth.status -eq "ok" -and -not $owner.HasExited
  } catch {
    return $false
  }
}

if ($PrintEnvOnly) {
  & $NpuScript -Port $NpuPort -InterferenceThreshold $InterferenceThreshold -PrintEnvOnly
  & $GpuScript -Port $GpuPort -PrintEnvOnly
  Write-Output "`$env:KIMI_CODE_COMPLETION_GUARD_EDGE_MODE = '$GuardMode'"
  exit 0
}

try {
  if ($WorkerToken -ne [guid]::Empty) {
    Start-Worker
    exit 0
  }

  $ports = @($NpuPort, $GpuPort)
  if (-not $Stop) { $ports += $UpstreamPort }
  if (@($ports | Where-Object { $_ -lt 1 -or $_ -gt 65535 }).Count -or
      @($ports | Select-Object -Unique).Count -ne $ports.Count) {
    throw "Edge stack requires distinct TCP ports in the range 1-65535."
  }
  if ($GuardMode -notin @("off", "shadow", "warn", "block")) {
    throw "Invalid GuardMode '$GuardMode' (expected off|shadow|warn|block)."
  }

  New-Item -ItemType Directory -Force -Path $StateDir | Out-Null
  $lock = [IO.File]::Open((Join-Path $StateDir "edge-stack.lock"), "OpenOrCreate", "ReadWrite", "None")
  try {
    $hasState = Test-Path -LiteralPath $StatePath
    $state = if ($hasState) { Get-Content -LiteralPath $StatePath -Raw | ConvertFrom-Json }
    if ($state -or -not $Stop) { Initialize-JobSupport }
    $owner = Get-StackOwner $state
    if ($owner -and ($state.npuPort -ne $NpuPort -or $state.gpuPort -ne $GpuPort)) {
      throw "Edge stack is managed on NPU port $($state.npuPort) and GPU port $($state.gpuPort). Use those ports to stop it."
    }
    if ($Stop) {
      if ($owner) { Stop-StackOwner $owner }
      if ($hasState) { [IO.File]::Delete($StatePath) }
      Write-Host "Stopped edge stack (NPU=$NpuPort, GPU=$GpuPort)." -ForegroundColor Green
      exit 0
    }

    if ($owner) {
      if ($state.upstreamPort -ne $UpstreamPort) { throw "Edge stack already manages upstream port $($state.upstreamPort)." }
      if ($Build) { throw "Stop the running Edge stack before rebuilding it." }
      if (-not (Test-StackHealth $owner ([guid]$state.token))) {
        throw "Managed Edge stack is unhealthy. Run stop before restarting it."
      }
      Write-Host "Reusing the running Edge stack (NPU=$NpuPort, GPU=$GpuPort)." -ForegroundColor Green
    } else {
      $conflict = Get-Listeners $ports | Select-Object -First 1
      if ($conflict) {
        throw "Port $($conflict.LocalPort) is already in use by PID $($conflict.OwningProcess) outside the Edge stack."
      }

      $token = [guid]::NewGuid()
      $startedAt = (Get-Process -Id $PID).StartTime.ToUniversalTime().Ticks
      $workerArgs = $ShellArgs + @("-File", ('"{0}"' -f $PSCommandPath), "-NpuPort", "$NpuPort", "-GpuPort", "$GpuPort",
        "-UpstreamPort", "$UpstreamPort", "-InterferenceThreshold", $ThresholdArg, "-WorkerToken", "$token",
        "-LauncherId", "$PID", "-LauncherStartedAt", "$startedAt")
      if ($Build) { $workerArgs += "-Build" }
      $readySignal = [Threading.EventWaitHandle]::new($false, "ManualReset", "Local\KimiEdgeReady-$token")
      try {
        $owner = Start-Process -FilePath $PowerShell -ArgumentList $workerArgs -WindowStyle Hidden -PassThru `
          -RedirectStandardOutput (Join-Path $StateDir "edge-stack-supervisor.log") `
          -RedirectStandardError (Join-Path $StateDir "edge-stack-supervisor.err.log")
        $null = $owner.Handle
        $state = @{
          id = $owner.Id; startedAt = [string]$owner.StartTime.ToUniversalTime().Ticks; token = [string]$token
          npuPort = $NpuPort; gpuPort = $GpuPort; upstreamPort = $UpstreamPort
          guardMode = $GuardMode; interferenceThreshold = $InterferenceThreshold
        }
        $pendingPath = "$StatePath.tmp"
        [IO.File]::WriteAllText($pendingPath, (ConvertTo-Json -InputObject $state))
        if ($hasState) {
          $backupPath = "$StatePath.bak"
          [IO.File]::Replace($pendingPath, $StatePath, $backupPath)
          [IO.File]::Delete($backupPath)
        } else {
          [IO.File]::Move($pendingPath, $StatePath)
        }
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $ready = $false
        $timeout = if ($Build) { 540 } else { 45 }
        while (-not $owner.HasExited -and $timer.Elapsed.TotalSeconds -lt $timeout) {
          if (Test-StackHealth $owner $token) { $ready = $true; break }
          Start-Sleep -Milliseconds 500
        }
        if (-not $ready) { throw "Edge stack did not become healthy. Check the supervisor, NPU, and GPU error logs in $StateDir." }
        $null = $readySignal.Set()
      } catch {
        if ($owner) { Stop-StackOwner $owner }
        [IO.File]::Delete($StatePath)
        if ($pendingPath) { [IO.File]::Delete($pendingPath) }
        throw
      } finally {
        $readySignal.Dispose()
      }
      Write-Host "Edge stack READY (NPU=$NpuPort, GPU=$GpuPort)." -ForegroundColor Green
    }
  } finally {
    $lock.Dispose()
  }
} catch {
  if ($ErrorPath) { [IO.File]::WriteAllText($ErrorPath, $_.Exception.Message) }
  throw
}

Write-Host "Apply client env vars:" -ForegroundColor DarkGray
& $PSCommandPath -NpuPort $NpuPort -GpuPort $GpuPort -GuardMode $GuardMode -InterferenceThreshold $InterferenceThreshold -PrintEnvOnly
