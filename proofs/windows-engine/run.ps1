$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Runner = $env:PROOF_RUNNER
$Here = $PSScriptRoot
$Root = 'C:\drover-proof'
$PinnedVersion = '10.4.0.0p1-Preview'
$PinnedUrl = "https://github.com/PowerShell/Win32-OpenSSH/releases/download/$PinnedVersion/OpenSSH-Win64.zip"
$PinnedSha256 = 'b67ff8becd203502190ec42ac7787c24c2cd3325ed7700485fe7a1c83d2a7957'
$SystemSid = '*S-1-5-18'
$AdminsSid = '*S-1-5-32-544'
$UsersSid = '*S-1-5-32-545'
$AdminUser = 'dvadmin'
$StandardUser = 'dvuser'
$Services = @()
$Code = 1

function Say($Text) {
  Write-Host ''
  Write-Host "== $Text"
}

function Invoke-Tool {
  $Tool = $args[0]
  $Rest = @($args | Select-Object -Skip 1)
  & $Tool @Rest | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "$Tool ended with $LASTEXITCODE" }
}

function New-Folder($Path) {
  New-Item -ItemType Directory -Force -Path $Path | Out-Null
}

function New-Secret {
  $Bytes = New-Object byte[] 24
  $Generator = [Security.Cryptography.RandomNumberGenerator]::Create()
  $Generator.GetBytes($Bytes)
  'Aa1!' + [Convert]::ToBase64String($Bytes)
}

function New-TestUser($Name, $GroupSid) {
  $Password = ConvertTo-SecureString (New-Secret) -AsPlainText -Force
  New-LocalUser -Name $Name -Password $Password -AccountNeverExpires -PasswordNeverExpires | Out-Null
  Add-LocalGroupMember -SID $GroupSid -Member $Name
}

function Test-Port($Port) {
  for ($Try = 0; $Try -lt 40; $Try++) {
    $Client = New-Object Net.Sockets.TcpClient
    try {
      $Client.Connect('127.0.0.1', $Port)
      return $true
    } catch {
      Start-Sleep -Milliseconds 500
    } finally {
      $Client.Close()
    }
  }
  $false
}

function Start-TestServer($Label, $Daemon, $Port) {
  $Folder = Join-Path $Root $Label
  New-Folder $Folder
  $Config = Join-Path $Folder 'sshd_config'
  $Lines = @(
    "Port $Port",
    'ListenAddress 127.0.0.1',
    'HostKey C:/drover-proof/host/ssh_host_ed25519_key',
    'AuthorizedKeysFile C:/drover-proof/keys/%u',
    "PidFile C:/drover-proof/$Label/sshd.pid",
    'PubkeyAuthentication yes',
    'PasswordAuthentication no',
    'StrictModes no',
    'SyslogFacility LOCAL0',
    'LogLevel VERBOSE'
  )
  Set-Content -LiteralPath $Config -Value $Lines -Encoding ascii
  $Name = "dvproof-$Label"
  New-Service -Name $Name -BinaryPathName "$Daemon -f $Config" -StartupType Manual | Out-Null
  $script:Services += $Name
  try {
    Start-Service -Name $Name
  } catch {
    Write-Host "sshd $Label did not start: $($_.Exception.Message)"
    return $false
  }
  if (-not (Test-Port $Port)) {
    Write-Host "sshd $Label does not listen on port $Port"
    return $false
  }
  $true
}

function Show-ServerLog {
  $Log = 'C:\ProgramData\ssh\logs\sshd.log'
  if (Test-Path -LiteralPath $Log) {
    Say 'Last lines of the sshd log, without key fingerprints'
    Get-Content -LiteralPath $Log -Tail 120 | Where-Object { $_ -notmatch 'SHA256:' } | ForEach-Object { Write-Host $_ }
  }
}

try {
  Say 'System'
  $Version = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  Write-Host "$($Version.ProductName), build $($Version.CurrentBuild).$($Version.UBR)"
  Write-Host "conhost.exe $((Get-Item 'C:\Windows\System32\conhost.exe').VersionInfo.FileVersion)"
  Write-Host "Windows PowerShell $($PSVersionTable.PSVersion)"

  Say 'Folders'
  New-Folder $Root
  Invoke-Tool icacls.exe $Root /inheritance:r /grant:r "${SystemSid}:(OI)(CI)F" "${AdminsSid}:(OI)(CI)F" "${UsersSid}:(OI)(CI)RX"
  $HostFolder = Join-Path $Root 'host'
  New-Folder $HostFolder
  Invoke-Tool icacls.exe $HostFolder /inheritance:r /grant:r "${SystemSid}:(OI)(CI)F" "${AdminsSid}:(OI)(CI)F"
  $KeysFolder = Join-Path $Root 'keys'
  New-Folder $KeysFolder
  $ClientFolder = Join-Path $env:USERPROFILE 'drover-proof-client'
  New-Folder $ClientFolder

  Say "Win32-OpenSSH $PinnedVersion, pinned by checksum"
  $Zip = Join-Path $Root 'openssh.zip'
  Invoke-Tool curl.exe -fsSL --retry 3 -o $Zip $PinnedUrl
  $Digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $Zip).Hash.ToLower()
  if ($Digest -ne $PinnedSha256) { throw "checksum of the OpenSSH package is $Digest" }
  Expand-Archive -LiteralPath $Zip -DestinationPath (Join-Path $Root 'pinned')
  $PinnedDaemon = (Get-ChildItem -LiteralPath (Join-Path $Root 'pinned') -Recurse -Filter sshd.exe | Select-Object -First 1).FullName
  $PinnedFolder = Split-Path $PinnedDaemon
  $Ssh = Join-Path $PinnedFolder 'ssh.exe'
  $Keygen = Join-Path $PinnedFolder 'ssh-keygen.exe'
  Write-Host "checksum verified, sshd.exe $((Get-Item $PinnedDaemon).VersionInfo.FileVersion)"

  Say 'In-box OpenSSH server'
  $InboxDaemon = 'C:\Windows\System32\OpenSSH\sshd.exe'
  if (-not (Test-Path -LiteralPath $InboxDaemon)) {
    Write-Host 'absent: asking Windows for the OpenSSH.Server capability'
    try {
      $Job = Start-Job { Add-WindowsCapability -Online -Name 'OpenSSH.Server~~~~0.0.1.0' | Out-Null }
      if (Wait-Job $Job -Timeout 480) {
        Receive-Job $Job
      } else {
        Stop-Job $Job
        Write-Host 'the capability was not installed within 8 minutes'
      }
    } catch {
      Write-Host "the capability was not installed: $($_.Exception.Message)"
    }
  }
  if (Test-Path -LiteralPath $InboxDaemon) {
    Write-Host "sshd.exe $((Get-Item $InboxDaemon).VersionInfo.FileVersion)"
  } else {
    Write-Host 'no in-box server on this runner'
  }

  Say 'Build of the proof program'
  Invoke-Tool cargo build --release --locked --manifest-path (Join-Path $Here 'Cargo.toml')
  $Proof = Join-Path $Here 'target\release\proof.exe'

  Say 'Test users and keys, never printed'
  New-TestUser $AdminUser 'S-1-5-32-544'
  New-TestUser $StandardUser 'S-1-5-32-545'
  $Key = Join-Path $ClientFolder 'id_ed25519'
  Invoke-Tool $Proof keygen $Keygen $Key
  Copy-Item -LiteralPath "$Key.pub" -Destination (Join-Path $KeysFolder $AdminUser)
  Copy-Item -LiteralPath "$Key.pub" -Destination (Join-Path $KeysFolder $StandardUser)
  $HostKey = Join-Path $HostFolder 'ssh_host_ed25519_key'
  Invoke-Tool $Proof keygen $Keygen $HostKey
  Invoke-Tool icacls.exe $HostKey /setowner $AdminsSid
  Invoke-Tool icacls.exe $HostKey /reset
  $HostPublic = ((Get-Content -LiteralPath "$HostKey.pub") -split ' ')[0..1] -join ' '

  Say 'SSH servers on 127.0.0.1'
  $Servers = @()
  $Known = @()
  if ((Test-Path -LiteralPath $InboxDaemon) -and (Start-TestServer 'inbox' $InboxDaemon 2201)) {
    $Servers += "inbox=2201=$((Get-Item $InboxDaemon).VersionInfo.FileVersion)"
    $Known += "[127.0.0.1]:2201 $HostPublic"
  }
  if (Start-TestServer 'pinned' $PinnedDaemon 2202) {
    $Servers += "pinned=2202=$((Get-Item $PinnedDaemon).VersionInfo.FileVersion)"
    $Known += "[127.0.0.1]:2202 $HostPublic"
  }
  if ($Servers.Count -eq 0) { throw 'no SSH server could be started' }
  $KnownHosts = Join-Path $ClientFolder 'known_hosts'
  Set-Content -LiteralPath $KnownHosts -Value $Known -Encoding ascii
  Write-Host ($Servers -join ', ')

  Say 'Shells'
  $Shells = @('cmd=', 'powershell51=C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe')
  $Seven = Get-Command pwsh.exe -ErrorAction SilentlyContinue
  if ($Seven) {
    $Shells += "pwsh7=$($Seven.Source)"
    Write-Host "PowerShell $($Seven.Version) at $($Seven.Source)"
  }
  $Bash = 'C:\Program Files\Git\bin\bash.exe'
  if (Test-Path -LiteralPath $Bash) {
    $Shells += "gitbash=$Bash"
    Write-Host "Git Bash $((Get-Item $Bash).VersionInfo.ProductVersion) at $Bash"
  }

  Say 'Proofs'
  $Summary = Join-Path $ClientFolder 'summary.md'
  $Arguments = @('drive', '--runner', $Runner, '--ssh', $Ssh, '--key', $Key, '--known-hosts', ($KnownHosts -replace '\\', '/'),
    '--admin', $AdminUser, '--standard', $StandardUser, '--binary', $Proof, '--summary', $Summary)
  foreach ($Server in $Servers) { $Arguments += @('--server', $Server) }
  foreach ($Shell in $Shells) { $Arguments += @('--shell', $Shell) }
  if ($env:PROOF_ONLY) { $Arguments += @('--only', $env:PROOF_ONLY) }
  & $Proof @Arguments
  $Code = $LASTEXITCODE
  if ((Test-Path -LiteralPath $Summary) -and $env:GITHUB_STEP_SUMMARY) {
    Get-Content -LiteralPath $Summary | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Encoding utf8
  }
} finally {
  if ($Code -ne 0) { Show-ServerLog }
  Say 'Cleaning'
  foreach ($Name in $Services) {
    Stop-Service -Name $Name -Force -ErrorAction SilentlyContinue
    & sc.exe delete $Name | Out-Null
  }
  foreach ($Name in @($AdminUser, $StandardUser)) {
    Remove-LocalUser -Name $Name -ErrorAction SilentlyContinue
  }
}
exit $Code
