param(
  [string]$LlamaExe = "D:\kimi\spark-bench\llama-b13689\llama-server.exe",
  [string]$ModelPath = "D:\kimi\spark-bench\models\Spark-X2.6-4B-epistemic-c-v2-Q4_K_M.gguf",
  [string]$DraftPath = "D:\kimi\spark-bench\models\Spark-X2.6-4B-DSpark.gguf",
  [string]$LoraPath = "",
  [double]$LoraScale = 0.5,
  [int]$Port = 8090,
  [int]$UpstreamPort = 8080,
  [int]$IdleUnloadMs = 600000,
  [int]$CtxSize = 4096,
  [switch]$NoDraft,
  [switch]$NoLora,
  [switch]$NoBuild,
  [switch]$PrintEnvOnly
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$Manifest = Join-Path $RepoRoot "rust\memory-llm\Cargo.toml"
$ExePath = Join-Path $RepoRoot "rust\memory-llm\target\release\memory-llm.exe"

if ($PrintEnvOnly) {
  Write-Output "`$env:KIMI_CODE_EDGE_LLM_ENABLED = 'true'"
  Write-Output "`$env:KIMI_CODE_EDGE_LLM_URL = 'http://127.0.0.1:$Port'"
  Write-Output "`$env:KIMI_CODE_EDGE_LLM_MODE = 'sidecar'"
  Write-Output "`$env:KIMI_CODE_EDGE_LLM_MODEL = 'spark-x2.6-4b'"
  Write-Output "`$env:KIMI_CODE_EDGE_LLM_TIMEOUT_MS = '5000'"
  exit 0
}

foreach ($required in @($LlamaExe, $ModelPath)) {
  if (-not (Test-Path $required)) {
    throw "Required file not found: $required"
  }
}

if (-not $NoBuild -or -not (Test-Path $ExePath)) {
  Write-Host "Building memory-llm release binary..." -ForegroundColor Cyan
  cargo build --release --manifest-path $Manifest
  if ($LASTEXITCODE -ne 0) {
    throw "cargo build --release failed with exit code $LASTEXITCODE"
  }
}

$env:MEMORY_LLM_HOST = "127.0.0.1"
$env:MEMORY_LLM_PORT = "$Port"
$env:MEMORY_LLM_UPSTREAM_HOST = "127.0.0.1"
$env:MEMORY_LLM_UPSTREAM_PORT = "$UpstreamPort"
$env:MEMORY_LLM_LLAMA_EXE = $LlamaExe
$env:MEMORY_LLM_MODEL_PATH = $ModelPath
$env:MEMORY_LLM_CTX_SIZE = "$CtxSize"
$env:MEMORY_LLM_IDLE_UNLOAD_MS = "$IdleUnloadMs"
$env:MEMORY_LLM_MODEL = "spark-x2.6-4b"
$env:MEMORY_LLM_VISION_CACHE_DIR = Join-Path $env:LOCALAPPDATA "kimi-code\vision-digest-cache"
$env:MEMORY_LLM_DEAD_LETTER = Join-Path $env:LOCALAPPDATA "kimi-code\memory-llm-dead-letter.jsonl"

if (-not $NoDraft -and (Test-Path $DraftPath)) {
  $env:MEMORY_LLM_DSPARK = "true"
  $env:MEMORY_LLM_DRAFT_PATH = $DraftPath
} else {
  $env:MEMORY_LLM_DSPARK = "false"
  Remove-Item Env:MEMORY_LLM_DRAFT_PATH -ErrorAction SilentlyContinue
}

if (-not $NoLora -and -not [string]::IsNullOrWhiteSpace($LoraPath) -and (Test-Path $LoraPath)) {
  $env:MEMORY_LLM_LORA_PATH = $LoraPath
  $env:MEMORY_LLM_LORA_SCALE = "$LoraScale"
} else {
  Remove-Item Env:MEMORY_LLM_LORA_PATH -ErrorAction SilentlyContinue
  Remove-Item Env:MEMORY_LLM_LORA_SCALE -ErrorAction SilentlyContinue
}

Write-Host "Starting memory-llm sidecar at http://127.0.0.1:$Port (idleUnloadMs=$IdleUnloadMs, dspark=$($env:MEMORY_LLM_DSPARK), lora=$($env:MEMORY_LLM_LORA_PATH))" -ForegroundColor Green
Write-Host "Client env vars:" -ForegroundColor DarkGray
Write-Host "  `$env:KIMI_CODE_EDGE_LLM_ENABLED='true'; `$env:KIMI_CODE_EDGE_LLM_URL='http://127.0.0.1:$Port'; `$env:KIMI_CODE_EDGE_LLM_MODE='sidecar'" -ForegroundColor DarkGray
& $ExePath
