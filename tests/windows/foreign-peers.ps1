$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$Engine = Join-Path $Root 'target\debug\drover-engine.exe'
$Work = Join-Path $env:SystemDrive "\drover-peers-$PID"
$Namespace = "peers-$PID"
$Tab = 'drv_peers_bash_1'
$OtherUser = 'dvpeer'
$Failures = @()

function Say($Text) {
  Write-Host ''
  Write-Host "== $Text"
}

function New-Secret {
  $Bytes = New-Object byte[] 24
  $Generator = [Security.Cryptography.RandomNumberGenerator]::Create()
  $Generator.GetBytes($Bytes)
  'Aa1!' + [Convert]::ToBase64String($Bytes)
}

function Get-Probe($Leaf) {
  $Script = @"
`$Pipe = New-Object System.IO.Pipes.NamedPipeClientStream('.', '$Leaf', [System.IO.Pipes.PipeDirection]::InOut)
try { `$Pipe.Connect(5000); 'connected' } catch { 'refused: ' + `$_.Exception.GetType().Name } finally { `$Pipe.Dispose() }
"@
  [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($Script))
}

function Expect($Label, $Wanted, $Got) {
  $Got = "$Got".Trim()
  if ($Got -eq $Wanted) {
    Write-Host "ok: $Label ($Got)"
  } else {
    Write-Host "FAILED: $Label wanted '$Wanted', got '$Got'"
    $script:Failures += $Label
  }
}

if (-not (Test-Path -LiteralPath $Engine)) { throw "the engine is not built: $Engine" }
New-Item -ItemType Directory -Force -Path $Work | Out-Null
$env:DROVER_ENGINE_NAMESPACE = $Namespace

try {
  Say 'Start a daemon with one tab'
  & $Engine new $Tab
  if ($LASTEXITCODE -ne 0) { throw "the tab was not created: $LASTEXITCODE" }
  $Pipes = @([IO.Directory]::GetFiles('\\.\pipe\') | Where-Object { $_ -like "*drover-engine-*-$Namespace" })
  if ($Pipes.Count -ne 1) { throw "expected one pipe, found $($Pipes.Count)" }
  $Leaf = $Pipes[0].Substring($Pipes[0].LastIndexOf('\') + 1)
  $Probe = Get-Probe $Leaf

  Say 'The same user at the same level reaches the pipe'
  $Same = & powershell -NoProfile -NonInteractive -EncodedCommand $Probe
  Expect 'same user' 'connected' $Same

  Say 'The same user at a lower integrity level is refused'
  $Low = Join-Path $Work 'low-powershell.exe'
  Copy-Item -LiteralPath (Join-Path $PSHOME 'powershell.exe') -Destination $Low
  & icacls $Low /setintegritylevel Low | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "the low integrity label was not set: $LASTEXITCODE" }
  $Lower = & $Low -NoProfile -NonInteractive -EncodedCommand $Probe
  Expect 'lower integrity' 'refused: UnauthorizedAccessException' $Lower

  Say 'Another user is refused'
  $Password = ConvertTo-SecureString (New-Secret) -AsPlainText -Force
  New-LocalUser -Name $OtherUser -Password $Password -AccountNeverExpires -PasswordNeverExpires | Out-Null
  $Credential = New-Object Management.Automation.PSCredential($OtherUser, $Password)
  $Answer = Join-Path $Work 'other.txt'
  Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') -Credential $Credential -WorkingDirectory $Work `
    -ArgumentList @('-NoProfile', '-NonInteractive', '-EncodedCommand', $Probe) `
    -RedirectStandardOutput $Answer -Wait -WindowStyle Hidden
  Expect 'another user' 'refused: UnauthorizedAccessException' (Get-Content -Raw -LiteralPath $Answer)

  Say 'The tab is still listed'
  $Listed = & $Engine list
  if (-not ("$Listed" -like "*//|$Tab|*")) {
    Write-Host "FAILED: the tab is gone: $Listed"
    $Failures += 'tab kept'
  }
} finally {
  & $Engine stop
  Remove-LocalUser -Name $OtherUser -ErrorAction SilentlyContinue
  Remove-Item -Recurse -Force -LiteralPath $Work -ErrorAction SilentlyContinue
}

if ($Failures.Count -gt 0) { throw "refusals not as expected: $($Failures -join ', ')" }
Write-Host ''
Write-Host 'Other users and lower integrity levels are refused.'
