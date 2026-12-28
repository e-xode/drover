$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Packages = @(
  @{ Folder = 'npm-claude'; Name = '@anthropic-ai/claude-code@2.1.358' },
  @{ Folder = 'npm-claude-beside'; Name = '@anthropic-ai/claude-code@2.1.358' },
  @{ Folder = 'npm-opencode2'; Name = '@opencode/cli@2.6.7' },
  @{ Folder = 'npm-opencode1'; Name = 'opencode-ai@1.19.6' }
)

$Work = Join-Path $env:RUNNER_TEMP 'agents-proof'
New-Item -ItemType Directory -Path $Work -Force | Out-Null

Write-Host '== Build the engine'
& cargo build --locked -p drover-engine
if ($LASTEXITCODE -ne 0) { throw "the engine was not built: $LASTEXITCODE" }
$Engine = Join-Path (Get-Location) 'target\debug\drover-engine.exe'

Write-Host '== Fetch the pinned console package'
$Console = Join-Path $Work 'conpty'
./scripts/fetch-conpty.ps1 -Folder $Console

foreach ($Package in $Packages) {
  $Prefix = Join-Path $Work $Package.Folder
  Write-Host "== Install $($Package.Name)"
  & npm.cmd install --global --prefix $Prefix --no-fund --no-audit --loglevel=error $Package.Name
  if ($LASTEXITCODE -ne 0) { throw "$($Package.Name) was not installed: $LASTEXITCODE" }
}
$Node = (Get-Command node.exe).Source
Copy-Item -LiteralPath $Node -Destination (Join-Path $Work 'npm-claude-beside\node.exe')

Write-Host "== Windows $([System.Environment]::OSVersion.Version), node $(& node --version)"
$env:PROOF_ENGINE = $Engine
$env:PROOF_CONPTY = $Console
$env:PROOF_WORK = $Work
$env:PROOF_PREFIX_CLAUDE = Join-Path $Work 'npm-claude'
$env:PROOF_PREFIX_CLAUDE_BESIDE = Join-Path $Work 'npm-claude-beside'
$env:PROOF_PREFIX_OPENCODE2 = Join-Path $Work 'npm-opencode2'
$env:PROOF_PREFIX_OPENCODE1 = Join-Path $Work 'npm-opencode1'
$Newer = Join-Path $env:ProgramFiles 'PowerShell\7'
$Aside = Join-Path $env:ProgramFiles 'PowerShell\7-aside'
$Moved = $false
if ($env:PROOF_SHELL -eq '5' -and (Test-Path -LiteralPath $Newer)) {
  Rename-Item -LiteralPath $Newer -NewName '7-aside'
  $Moved = $true
  Write-Host '== PowerShell 7 is set aside: the tabs run Windows PowerShell 5.1'
}
try {
  & node ./tests/windows/agents/proof.mjs
  if ($LASTEXITCODE -ne 0) { throw "the proof did not run: $LASTEXITCODE" }
} finally {
  if ($Moved) { Rename-Item -LiteralPath $Aside -NewName '7' }
}
