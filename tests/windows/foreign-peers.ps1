$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$Engine = Join-Path $Root 'target\debug\drover-engine.exe'
$Work = Join-Path $env:SystemDrive "\drover-peers-$PID"
$Namespace = "peers-$PID"
$Tab = 'drv_peers_bash_1'
$OtherUser = 'dvpeer'
$Failures = @()
$Denied = 'error: System.UnauthorizedAccessException'
$OtherTask = "drover-peers-$PID"
$CreatedTask = $false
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

function Get-Probe($Leaf, $Answer) {
  $Script = @"
`$ProgressPreference = 'SilentlyContinue'
`$Pipe = New-Object System.IO.Pipes.NamedPipeClientStream('.', '$Leaf', [System.IO.Pipes.PipeDirection]::InOut)
`$Outcome = try {
  `$Pipe.Connect(5000)
  'connected'
} catch {
  `$Cause = `$_.Exception
  while (`$Cause.InnerException) { `$Cause = `$Cause.InnerException }
  'error: ' + `$Cause.GetType().FullName
} finally {
  `$Pipe.Dispose()
}
`$Rank = if ("`$(whoami /groups)" -match 'S-1-16-(\d+)') { `$Matches[1] } else { 'unknown' }
`$Line = "`$Rank;`$Outcome"
if ('$Answer') { Set-Content -LiteralPath '$Answer' -Value `$Line } else { `$Line }
"@
  [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($Script))
}

function Invoke-Probe($Program, $Probe) {
  $Lines = @(& $Program -NoProfile -NonInteractive -EncodedCommand $Probe)
  @($Lines | Where-Object { "$_" -match '^\w+;' })[-1]
}

function Get-Level($Got) {
  $Rank = ("$Got".Trim() -split ';')[0]
  if ($Levels.ContainsKey($Rank)) { $Levels[$Rank] } else { "unknown($Rank)" }
}

function Expect($Label, $Wanted, $Got) {
  $Parts = "$Got".Trim() -split ';', 2
  $Answer = if ($Parts.Count -eq 2) { $Parts[1] } else { 'no answer' }
  if ($Answer -ceq $Wanted) {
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
  $Same = Invoke-Probe (Join-Path $PSHOME 'powershell.exe') $Probe
  Expect 'same user' 'connected' $Same
  $OwnLevel = Get-Level $Same

  Say 'The same user at a lower integrity level is refused'
  $Low = Join-Path $Work 'low-powershell.exe'
  Copy-Item -LiteralPath (Join-Path $PSHOME 'powershell.exe') -Destination $Low
  & icacls $Low /setintegritylevel Low | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "the low integrity label was not set: $LASTEXITCODE" }
  $Lower = Invoke-Probe $Low $Probe
  if ((Get-Level $Lower) -ne 'low') {
    Write-Host "FAILED: the probe did not run at a low integrity level: '$Lower'"
    $Failures += 'low level not reached'
  }
  Expect 'lower integrity' $Denied $Lower

  Say 'Another user is refused'
  if (Get-LocalUser -Name $OtherUser -ErrorAction SilentlyContinue) { throw "the account $OtherUser already exists: not touched" }
  $Secret = New-Secret
  New-LocalUser -Name $OtherUser -Password (ConvertTo-SecureString $Secret -AsPlainText -Force) -AccountNeverExpires -PasswordNeverExpires | Out-Null
  $CreatedUser = $true
  Add-LocalGroupMember -SID $AdministratorsSid -Member $OtherUser
  $Answer = Join-Path $Work 'other.txt'
  $Action = New-ScheduledTaskAction -Execute (Join-Path $PSHOME 'powershell.exe') `
    -Argument "-NoProfile -NonInteractive -EncodedCommand $(Get-Probe $Leaf $Answer)"
  Register-ScheduledTask -TaskName $OtherTask -Action $Action -User $OtherUser -Password $Secret -RunLevel Highest | Out-Null
  $CreatedTask = $true
  Start-ScheduledTask -TaskName $OtherTask
  for ($Second = 0; $Second -lt 90 -and -not (Test-Path -LiteralPath $Answer); $Second++) { Start-Sleep -Seconds 1 }
  $Other = if (Test-Path -LiteralPath $Answer) { Get-Content -Raw -LiteralPath $Answer } else { '' }
  if ((Get-Level $Other) -eq $OwnLevel) {
    Expect 'another user at the level of the daemon (proves the access list)' $Denied $Other
  } else {
    Expect 'another user at another level (does not tell the access list from the label)' $Denied $Other
    Write-Host "FAILED: the access list was not proved: the other user did not run at the level of the daemon: '$Other'"
    $Failures += 'access list not proved'
  }

  Say 'The pipe is still there for its user'
  Expect 'same user, after the refusals' 'connected' (Invoke-Probe (Join-Path $PSHOME 'powershell.exe') $Probe)

  Say 'The tab is still listed'
  $Listed = & $Engine list
  if (-not ("$Listed" -like "*//|$Tab|*")) {
    Write-Host "FAILED: the tab is gone: $Listed"
    $Failures += 'tab kept'
  }
} finally {
  & $Engine stop
  if ($CreatedTask) { Unregister-ScheduledTask -TaskName $OtherTask -Confirm:$false -ErrorAction SilentlyContinue }
  if ($CreatedUser) { Remove-LocalUser -Name $OtherUser -ErrorAction SilentlyContinue }
  Remove-Item -Recurse -Force -LiteralPath $Work -ErrorAction SilentlyContinue
}

if ($Failures.Count -gt 0) { throw "refusals not as expected: $($Failures -join ', ')" }
Write-Host ''
Write-Host 'Other users and lower integrity levels are refused.'
