$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$Engine = Join-Path $Root 'target\debug\drover-engine.exe'
$Work = Join-Path $env:SystemDrive "\drover-peers-$PID"
$Namespace = "peers-$PID"
$Tab = 'drv_peers_bash_1'
$OtherUser = 'dvpeer'
$Failures = @()
$CreatedUser = $false
$AdministratorsSid = 'S-1-5-32-544'
$Levels = @{ '4096' = 'low'; '8192' = 'medium'; '12288' = 'high'; '16384' = 'system' }

if ($env:GITHUB_ACTIONS -ne 'true') { throw 'this script creates a local account: it runs on a GitHub Actions runner only' }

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
`$Answer = try { `$Pipe.Connect(5000); 'connected' } catch { 'refused: ' + `$_.Exception.GetType().Name } finally { `$Pipe.Dispose() }
`$Rank = if ("`$(whoami /groups)" -match 'S-1-16-(\d+)') { `$Matches[1] } else { 'unknown' }
"`$Rank;`$Answer"
"@
  [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($Script))
}

function Get-Level($Got) {
  $Rank = ("$Got".Trim() -split ';')[0]
  if ($Levels.ContainsKey($Rank)) { $Levels[$Rank] } else { "unknown($Rank)" }
}

function Expect($Label, $Wanted, $Got) {
  $Answer = ("$Got".Trim() -split ';', 2)[-1]
  if ($Answer -eq $Wanted) {
    Write-Host "ok: $Label, probe at level $(Get-Level $Got) ($Answer)"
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
  $OwnLevel = Get-Level $Same

  Say 'The same user at a lower integrity level is refused'
  $Low = Join-Path $Work 'low-powershell.exe'
  Copy-Item -LiteralPath (Join-Path $PSHOME 'powershell.exe') -Destination $Low
  & icacls $Low /setintegritylevel Low | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "the low integrity label was not set: $LASTEXITCODE" }
  $Lower = & $Low -NoProfile -NonInteractive -EncodedCommand $Probe
  Expect 'lower integrity' 'refused: UnauthorizedAccessException' $Lower

  Say 'Another user is refused'
  if (Get-LocalUser -Name $OtherUser -ErrorAction SilentlyContinue) { throw "the account $OtherUser already exists: not touched" }
  $Password = ConvertTo-SecureString (New-Secret) -AsPlainText -Force
  New-LocalUser -Name $OtherUser -Password $Password -AccountNeverExpires -PasswordNeverExpires | Out-Null
  $CreatedUser = $true
  Add-LocalGroupMember -SID $AdministratorsSid -Member $OtherUser
  $Credential = New-Object Management.Automation.PSCredential($OtherUser, $Password)
  $Answer = Join-Path $Work 'other.txt'
  Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') -Credential $Credential -WorkingDirectory $Work `
    -ArgumentList @('-NoProfile', '-NonInteractive', '-EncodedCommand', $Probe) `
    -RedirectStandardOutput $Answer -Wait -WindowStyle Hidden
  $Other = Get-Content -Raw -LiteralPath $Answer
  if ((Get-Level $Other) -eq $OwnLevel) {
    Expect 'another user at the level of the daemon (proves the access list)' 'refused: UnauthorizedAccessException' $Other
  } else {
    Expect 'another user at another level (does not tell the access list from the label)' 'refused: UnauthorizedAccessException' $Other
    Write-Host 'FAILED: the access list was not proved: the other user did not run at the level of the daemon'
    $Failures += 'access list not proved'
  }

  Say 'The tab is still listed'
  $Listed = & $Engine list
  if (-not ("$Listed" -like "*//|$Tab|*")) {
    Write-Host "FAILED: the tab is gone: $Listed"
    $Failures += 'tab kept'
  }
} finally {
  & $Engine stop
  if ($CreatedUser) { Remove-LocalUser -Name $OtherUser -ErrorAction SilentlyContinue }
  Remove-Item -Recurse -Force -LiteralPath $Work -ErrorAction SilentlyContinue
}

if ($Failures.Count -gt 0) { throw "refusals not as expected: $($Failures -join ', ')" }
Write-Host ''
Write-Host 'Other users and lower integrity levels are refused.'
