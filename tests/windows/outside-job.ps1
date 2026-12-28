param([Parameter(Mandatory = $true)][string]$Command)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

if ($env:GITHUB_ACTIONS -ne 'true') { throw 'this script runs on a GitHub Actions runner only' }

$Work = Join-Path $env:RUNNER_TEMP "outside-job-$PID"
$Log = Join-Path $Work 'output.log'
$Status = Join-Path $Work 'status.txt'
$Environment = Join-Path $Work 'environment.xml'
$Request = Join-Path $Work 'command.txt'
$Inner = Join-Path $Work 'run.ps1'
$Shown = 0

function Show-NewLines {
  if (-not (Test-Path -LiteralPath $Log)) { return }
  $Lines = @(Get-Content -LiteralPath $Log -ErrorAction SilentlyContinue)
  if ($Lines.Count -gt $script:Shown) {
    $Lines[$script:Shown..($Lines.Count - 1)] | ForEach-Object { Write-Host $_ }
    $script:Shown = $Lines.Count
  }
}

New-Item -ItemType Directory -Force -Path $Work | Out-Null
$Saved = @{}
Get-ChildItem Env: | ForEach-Object { $Saved[$_.Name] = $_.Value }
$Saved | Export-Clixml -LiteralPath $Environment
Set-Content -LiteralPath $Request -Value $Command -Encoding UTF8
Set-Content -LiteralPath $Inner -Encoding UTF8 -Value @'
param($Work, $Folder)
$Code = 1
try {
  $Saved = Import-Clixml -LiteralPath (Join-Path $Work 'environment.xml')
  foreach ($Name in $Saved.Keys) { Set-Item -LiteralPath "Env:$Name" -Value $Saved[$Name] }
  Set-Location -LiteralPath $Folder
  $Command = (Get-Content -Raw -LiteralPath (Join-Path $Work 'command.txt')).Trim()
  $Log = Join-Path $Work 'output.log'
  & cmd.exe /d /c "$Command > `"$Log`" 2>&1"
  $Code = $LASTEXITCODE
} finally {
  Set-Content -LiteralPath (Join-Path $Work 'status.txt') -Value $Code
}
'@

try {
  $Line = "powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$Inner`" `"$Work`" `"$((Get-Location).Path)`""
  $Started = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $Line; CurrentDirectory = (Get-Location).Path }
  if ($Started.ReturnValue -ne 0) { throw "the process was not started outside the job: $($Started.ReturnValue)" }
  Write-Host "Running outside the job of this step, as process $($Started.ProcessId): $Command"
  while (Get-Process -Id $Started.ProcessId -ErrorAction SilentlyContinue) {
    Start-Sleep -Seconds 2
    Show-NewLines
  }
  Show-NewLines
  if (-not (Test-Path -LiteralPath $Status)) { throw 'the command left no status' }
  $Code = [int](Get-Content -Raw -LiteralPath $Status).Trim()
} finally {
  Remove-Item -Recurse -Force -LiteralPath $Work -ErrorAction SilentlyContinue
}

exit $Code
