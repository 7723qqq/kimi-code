param(
  [string]$PythonExe = "D:\kimi\spark-bench\npu-venv\Scripts\python.exe",
  [string]$Device = "NPU",
  [int]$Port = 8091,
  [int]$SeqLen = 128,
  [string]$EmbedDir = "D:\kimi\spark-bench\npu-models\bge-small-zh",
  [string]$RerankDir = "D:\kimi\spark-bench\npu-models\bge-reranker-base",
  [string]$RiskGateDir = "D:\kimi\spark-bench\npu-models\mode-a-4head-v5",
  [int]$RiskGateSeqLen = 256,
  [string]$CacheDir = "D:\kimi\spark-bench\npu-cache",
  [double]$InterferenceThreshold = 0.02,
  [switch]$PrintEnvOnly
)

$ErrorActionPreference = "Stop"
$ServerScript = Join-Path $PSScriptRoot "npu_memory_server.py"

if ($PrintEnvOnly) {
  Write-Output "`$env:KIMI_CODE_EXPERIMENTAL_ASSOCIATIVE_MEMORY = '1'"
  Write-Output "`$env:KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_URL = 'http://127.0.0.1:$Port/v1'"
  Write-Output "`$env:KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_MODEL = 'bge-small-zh-v1.5-fp16'"
  Write-Output "`$env:KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD = '$InterferenceThreshold'"
  Write-Output "`$env:KIMI_CODE_NPU_RISK_GATE_URL = 'http://127.0.0.1:$Port/v1'"
  exit 0
}

if (-not (Test-Path $PythonExe)) {
  throw "NPU venv Python not found: $PythonExe"
}
foreach ($f in @($ServerScript, (Join-Path $EmbedDir "model_fp16.onnx"), (Join-Path $RerankDir "model_fp16.onnx"))) {
  if (-not (Test-Path $f)) {
    throw "Required file not found: $f"
  }
}

Write-Host "Starting NPU memory & interference server at http://127.0.0.1:$Port (device=$Device, precision=fp16, seqLen=$SeqLen, riskGateSeqLen=$RiskGateSeqLen)" -ForegroundColor Green
Write-Host "Client env vars:" -ForegroundColor DarkGray
Write-Host "  `$env:KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_URL='http://127.0.0.1:$Port/v1'; `$env:KIMI_CODE_ASSOCIATIVE_MEMORY_EMBEDDINGS_MODEL='bge-small-zh-v1.5-fp16'; `$env:KIMI_CODE_ASSOCIATIVE_MEMORY_INTERFERENCE_THRESHOLD='$InterferenceThreshold'; `$env:KIMI_CODE_NPU_RISK_GATE_URL='http://127.0.0.1:$Port/v1'" -ForegroundColor DarkGray
& $PythonExe $ServerScript --host 127.0.0.1 --port $Port --device $Device --seq-len $SeqLen --embed-dir $EmbedDir --rerank-dir $RerankDir --risk-gate-dir $RiskGateDir --risk-gate-seq-len $RiskGateSeqLen --cache-dir $CacheDir
