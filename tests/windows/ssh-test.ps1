param(
  [Parameter(Mandatory = $true)][string]$Test,
  [string]$OlderEngine = '',
  [string]$PreviousEngine = '',
  [string]$RootFileSystem = '',
  [string]$Engine = '',
  [int]$Rounds = 1
)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Root = 'C:\drover-ssh-test'
$PinnedVersion = '10.4.0.0p1-Preview'
$PinnedUrl = "https://github.com/PowerShell/Win32-OpenSSH/releases/download/$PinnedVersion/OpenSSH-Win64.zip"
$PinnedSha256 = 'b67ff8becd203502190ec42ac7787c24c2cd3325ed7700485fe7a1c83d2a7957'
$SystemSid = '*S-1-5-18'
$AdminsSid = '*S-1-5-32-544'
$UsersSid = '*S-1-5-32-545'
$Users = @(
  @{ Name = 'dvadmin'; Group = 'S-1-5-32-544'; Kind = 'administrator' },
  @{ Name = 'dvuser'; Group = 'S-1-5-32-545'; Kind = 'standard user' }
)
$ShellKey = 'HKLM\SOFTWARE\OpenSSH'
$Distribution = 'drover-ssh-test'
$FromLinux = $RootFileSystem -ne ''
$Services = @()
$Results = @()
$Imported = $false
$Watch = $null
$Secrets = @{}
$TaskNames = @()
$SignedIn = @()
$UacKey = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System'
$UacBefore = $null
$UacChanged = $false
$Code = 1

if ($env:GITHUB_ACTIONS -ne 'true') { throw 'this script creates local accounts and changes a system setting: it runs on a GitHub Actions runner only' }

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

function Show-Plain {
  process { Write-Host "$_".Replace("`0", '') }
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
  $script:Secrets[$Name] = New-Secret
  $Password = ConvertTo-SecureString $script:Secrets[$Name] -AsPlainText -Force
  New-LocalUser -Name $Name -Password $Password -AccountNeverExpires -PasswordNeverExpires | Out-Null
  Add-LocalGroupMember -SID $GroupSid -Member $Name
}

function New-HostKey($Keygen, $Path) {
  & $Keygen -q -t ed25519 -N '""' -C drover-ssh-test -f $Path | Out-Host
  $Written = (Test-Path -LiteralPath $Path) -and (Test-Path -LiteralPath "$Path.pub")
  if ($LASTEXITCODE -ne 0 -or -not $Written) { throw "the host key was not generated: exit $LASTEXITCODE, written $Written" }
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
    'HostKey C:/drover-ssh-test/host/ssh_host_ed25519_key',
    'AuthorizedKeysFile C:/drover-ssh-test/keys/%u',
    "PidFile C:/drover-ssh-test/$Label/sshd.pid",
    'PubkeyAuthentication yes',
    'PasswordAuthentication no',
    'StrictModes no',
    'Subsystem sftp sftp-server.exe',
    'SyslogFacility LOCAL0',
    'LogLevel VERBOSE'
  )
  Set-Content -LiteralPath $Config -Value $Lines -Encoding ascii
  $Name = "dvtest-$Label"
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
    Say 'What the SSH servers logged about their channels lately, without key fingerprints'
    Get-Content -LiteralPath $Log -Tail 6000 |
      Where-Object { $_ -notmatch 'SHA256:' -and $_ -match 'channel \d+: |Starting session|Close session|session_|Connection from|Disconnected|read_|write_|window|eof|EOF' } |
      Select-Object -Last 220 | ForEach-Object { Write-Host $_ }
  }
}

function Set-DefaultShell($Path) {
  if ($Path -eq '') {
    & cmd.exe /d /c "reg.exe delete $ShellKey /v DefaultShell /f >nul 2>&1"
    return
  }
  Invoke-Tool reg.exe add $ShellKey /v DefaultShell /t REG_SZ /d $Path /f
}

function Get-TestProcesses {
  $Names = @($Users | ForEach-Object { $_.Name })
  Get-CimInstance Win32_Process | Where-Object {
    $Owner = Invoke-CimMethod -InputObject $_ -MethodName GetOwner -ErrorAction SilentlyContinue
    $Owner -and $Names -contains $Owner.User
  }
}

$Watcher = {
  param($Names, $Log)
  function Show-Script($CommandLine) {
    if ("$CommandLine" -notmatch '-EncodedCommand\s+(\S+)') { return "$CommandLine".Substring(0, [Math]::Min(120, "$CommandLine".Length)) }
    $Script = [Text.Encoding]::Unicode.GetString([Convert]::FromBase64String($Matches[1]))
    "powershell script of $($Script.Length) characters: $($Script.Substring(0, [Math]::Min(150, $Script.Length))) [...] $($Script.Substring([Math]::Max(0, $Script.Length - 100)))"
  }
  function Show-Work($Id) {
    $Process = Get-Process -Id $Id -ErrorAction SilentlyContinue
    if (-not $Process) { return 'gone' }
    $Waits = @($Process.Threads | Group-Object { if ($_.ThreadState -eq 'Wait') { "$($_.WaitReason)" } else { "$($_.ThreadState)" } } |
      ForEach-Object { "$($_.Count) $($_.Name)" }) -join ', '
    "processor $([Math]::Round($Process.TotalProcessorTime.TotalSeconds, 2)) s, threads: $Waits"
  }
  function Get-TrueLength($Path) {
    try {
      $Stream = [IO.File]::Open($Path, 'Open', 'Read', 'ReadWrite, Delete')
      try { $Stream.Length } finally { $Stream.Close() }
    } catch { 'unreadable' }
  }
  while ($true) {
    $Now = Get-Date
    $Lines = @()
    Get-CimInstance Win32_Process | Where-Object {
      $_.Name -match '^(powershell|cmd|bash|sh|drover-engine|OpenConsole)\.exe$|^\.' -and ($Now - $_.CreationDate).TotalSeconds -gt 15
    } | ForEach-Object {
      $Owner = Invoke-CimMethod -InputObject $_ -MethodName GetOwner -ErrorAction SilentlyContinue
      if ($Owner -and $Names -contains $Owner.User) {
        $Lines += "$($Now.ToString('HH:mm:ss')) $($Owner.User) $($_.ProcessId) (parent $($_.ParentProcessId), $([int]($Now - $_.CreationDate).TotalSeconds) s old) $($_.Name), $(Show-Work $_.ProcessId): $(Show-Script $_.CommandLine)"
      }
    }
    foreach ($Name in $Names) {
      Get-ChildItem -LiteralPath "C:\Users\$Name\AppData\Local\drover-engine" -Force -ErrorAction SilentlyContinue |
        ForEach-Object { $Lines += "$($Now.ToString('HH:mm:ss')) $Name file $($_.Name): $($_.Length) bytes listed, $(Get-TrueLength $_.FullName) read" }
    }
    if ($Lines.Count -gt 0) { $Lines + '' | Add-Content -LiteralPath $Log -Encoding utf8 }
    Start-Sleep -Seconds 4
  }
}

function Show-WhatWasSeen {
  Say 'What the test users ran for more than 15 seconds, and their engine folders, every few seconds'
  if (Test-Path -LiteralPath $WatchLog) {
    Get-Content -LiteralPath $WatchLog -Tail 60 | ForEach-Object { Write-Host $_ }
  } else {
    Write-Host 'nothing'
  }
}

function Stop-Engines {
  Get-TestProcesses | ForEach-Object { & cmd.exe /d /c "taskkill.exe /F /PID $($_.ProcessId) >nul 2>&1" }
}

function Remove-Engine($User) {
  $Folder = "C:\Users\$User\AppData\Local\drover-engine"
  for ($Try = 0; $Try -lt 20; $Try++) {
    Stop-Engines
    if (-not (Test-Path -LiteralPath $Folder)) { return }
    Remove-Item -LiteralPath $Folder -Recurse -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
  }
  throw "the engine folder of $User could not be removed"
}

function Convert-ToLinuxPath($Path) {
  '/mnt/' + $Path.Substring(0, 1).ToLower() + ($Path.Substring(2) -replace '\\', '/')
}

function Invoke-Test($Port, $User, $PcTab = '') {
  $Variables = [ordered]@{
    DROVER_TEST_REQUIRED = '1'
    DROVER_TEST_WINDOWS_SSH_HOST = '127.0.0.1'
    DROVER_TEST_WINDOWS_SSH_PORT = "$Port"
    DROVER_TEST_WINDOWS_SSH_USER = $User
    DROVER_TEST_WINDOWS_AUTHORIZED_KEYS = "C:\drover-ssh-test\keys\$User"
    DROVER_TEST_WINDOWS_ENGINE_FOLDER = "C:\Users\$User\AppData\Local\drover-engine"
  }
  if ($OlderEngine -ne '') { $Variables['DROVER_TEST_WINDOWS_OLDER_ENGINE'] = $script:OlderPlaced }
  if ($PreviousEngine -ne '') { $Variables['DROVER_TEST_WINDOWS_PREVIOUS_ENGINE'] = $script:PreviousPlaced }
  if ($PcTab -ne '') { $Variables['DROVER_TEST_WINDOWS_PC_TAB'] = $PcTab }
  if ($script:SignedIn -notcontains $User) {
    $Variables['DROVER_TEST_WINDOWS_FIRST_LOGON'] = '1'
    $script:SignedIn += $User
  }
  $Only = @(if ($PcTab -ne '') { 'a_tab_opened_at_the_pc_is_used_over_ssh'; '--exact' })
  if ($FromLinux) {
    $Pairs = @()
    foreach ($Name in $Variables.Keys) {
      $Value = $Variables[$Name]
      if ($Value -match '^[A-Za-z]:\\') { $Value = Convert-ToLinuxPath $Value }
      $Pairs += "$Name=$Value"
    }
    & wsl.exe -d $Distribution -- env @Pairs /root/windows-ssh-test @Only --nocapture --test-threads=1 | Tee-Object -Variable Said | Out-Host
    $Exit = $LASTEXITCODE
  } else {
    foreach ($Name in $Variables.Keys) { Set-Item -Path "Env:$Name" -Value $Variables[$Name] }
    & $script:TestPlaced @Only --nocapture --test-threads=1 | Tee-Object -Variable Said | Out-Host
    $Exit = $LASTEXITCODE
    Remove-Item -Path Env:DROVER_TEST_WINDOWS_PC_TAB, Env:DROVER_TEST_WINDOWS_FIRST_LOGON -ErrorAction SilentlyContinue
  }
  if ($PcTab -ne '' -and $Exit -eq 0 -and "$Said" -notlike '*a tab opened at the PC was used over SSH*') {
    Write-Host 'the test of the tab of the PC ended well without having used it'
    return 1
  }
  $Exit
}

function Invoke-Case($Round, $Server, $Shell, $User, $Kind) {
  Set-DefaultShell $Shell.Path
  Say "Round $Round, $Client client, sshd $($Server.Label), default shell $($Shell.Label), $Kind"
  Remove-Engine $User.Name
  $Started = Get-Date
  $Exit = Invoke-Test $Server.Port $User.Name
  $Seconds = [int]((Get-Date) - $Started).TotalSeconds
  Start-Sleep -Milliseconds 500
  $Copies = @(Get-Event -SourceIdentifier DroverScp -ErrorAction SilentlyContinue)
  $Copies | Remove-Event
  $Outcome = if ($Exit -eq 0) { 'passed' } else { $script:Failures++; "FAILED ($Exit)" }
  if ($Exit -ne 0) { Show-WhatWasSeen; Show-ServerLog }
  Remove-Item -LiteralPath $WatchLog -Force -ErrorAction SilentlyContinue
  Write-Host "$Outcome in $Seconds s"
  $script:Results += "| $Round | $Client | $($Server.Label) | $($Shell.Label) | $Kind | $Outcome | $Seconds s | $($Copies.Count) |"
}

function Expect($Label, $Holds, $Seen) {
  if ($Holds) {
    Write-Host "ok: $Label"
    return
  }
  Write-Host "FAILED: $Label. Seen: $Seen"
  $script:Failures++
  $script:Results += "| - | $Client | one list | cmd | administrator, two levels | FAILED: $Label | - | - |"
}

function Invoke-Phone($Command) {
  $ErrorActionPreference = 'Continue'
  $Lines = & $script:Ssh -n -p $script:PhonePort -i $script:PhoneKey -o BatchMode=yes -o StrictHostKeyChecking=no `
    -o UserKnownHostsFile=NUL -o LogLevel=ERROR "$Admin@127.0.0.1" $Command 2>&1
  "$LASTEXITCODE`n$($Lines -join "`n")"
}

function Start-AtThePc($Name, $Body) {
  $Prelude = @"
`$ErrorActionPreference = 'Continue'
`$ProgressPreference = 'SilentlyContinue'
`$Engine = Join-Path `$env:LOCALAPPDATA 'drover-engine\drover-engine.exe'
function Note(`$File, `$Value) {
  Set-Content -LiteralPath "$Notes\`$File.tmp" -Value `$Value -Encoding utf8
  Move-Item -LiteralPath "$Notes\`$File.tmp" -Destination "$Notes\`$File" -Force
}
function Run(`$File, `$Words) {
  `$Said = & `$Engine @Words 2>&1
  Note `$File "`$LASTEXITCODE``n`$(`$Said -join "``n")"
}
"@
  $Encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes("$Prelude`n$Body"))
  $Action = New-ScheduledTaskAction -Execute (Join-Path $PSHOME 'powershell.exe') -Argument "-NoProfile -NonInteractive -EncodedCommand $Encoded"
  $Task = "drover-one-list-$Name-$PID"
  Register-ScheduledTask -TaskName $Task -Action $Action -User $Admin -Password $Secrets[$Admin] -RunLevel Highest | Out-Null
  $script:TaskNames += $Task
  Start-ScheduledTask -TaskName $Task
}

function Wait-Note($File) {
  $Path = Join-Path $Notes $File
  for ($Try = 0; $Try -lt 120 -and -not (Test-Path -LiteralPath $Path); $Try++) { Start-Sleep -Seconds 1 }
  if (Test-Path -LiteralPath $Path) { Get-Content -Raw -LiteralPath $Path } else { 'nothing was written' }
}

function Get-EnginePipes($Level) {
  $Sid = (Get-LocalUser -Name $Admin).SID.Value
  @([IO.Directory]::GetFiles('\\.\pipe\') | Where-Object { $_.EndsWith("drover-engine-$Sid-$Level-2") })
}

function Wait-NoEngine($Level) {
  for ($Try = 0; $Try -lt 60 -and (Get-EnginePipes $Level).Count -gt 0; $Try++) { Start-Sleep -Milliseconds 500 }
}

function Open-Conversation {
  $Start = New-Object Diagnostics.ProcessStartInfo
  $Start.FileName = $script:Ssh
  $Start.Arguments = "-p $script:PhonePort -i `"$script:PhoneKey`" -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=NUL -o LogLevel=ERROR $Admin@127.0.0.1 `"$script:Run ask`""
  $Start.UseShellExecute = $false
  $Start.RedirectStandardInput = $true
  $Start.RedirectStandardOutput = $true
  [Diagnostics.Process]::Start($Start)
}

function Send-ToEngine($Conversation, $Line) {
  $Bytes = [Text.Encoding]::UTF8.GetBytes("$Line`n")
  $Conversation.StandardInput.BaseStream.Write($Bytes, 0, $Bytes.Length)
  $Conversation.StandardInput.BaseStream.Flush()
  $Reply = @()
  do {
    $Reading = $Conversation.StandardOutput.ReadLineAsync()
    if (-not $Reading.Wait(30000) -or $null -eq $Reading.Result) { break }
    $Reply += $Reading.Result
  } while ($Reading.Result -ne '//end')
  $Reply -join "`n"
}

function Test-OneList {
  Say 'One list: an SSH session and an elevated task of the same administrator, two logons'
  Set-DefaultShell ''
  Remove-Engine $Admin
  $Folder = "C:\Users\$Admin\AppData\Local\drover-engine"
  New-Folder $Folder
  Copy-Item -LiteralPath $Engine -Destination (Join-Path $Folder 'drover-engine.exe')
  $Above = Join-Path $Folder 'sessions-high.tabs'
  [IO.File]::WriteAllText($Above, "drover-tabs 1 0`ndrv_above_bash_1`t`t`tC:\Windows`t`t`n")

  $script:Notes = Join-Path $Root 'one-list'
  New-Folder $Notes
  Invoke-Tool icacls.exe $Notes /grant "${Admin}:(OI)(CI)M"

  $ClientFolder = Join-Path $Root 'phone'
  New-Folder $ClientFolder
  $script:PhoneKey = Join-Path $ClientFolder 'id_ed25519'
  New-HostKey $Keygen $PhoneKey
  Invoke-Tool icacls.exe $PhoneKey /inheritance:r /grant:r "${env:USERNAME}:F"
  Copy-Item -LiteralPath "$PhoneKey.pub" -Destination (Join-Path $Root "keys\$Admin") -Force

  $script:Run = 'AppData\Local\drover-engine\drover-engine.exe'
  $Level = Invoke-Phone 'whoami /groups'
  Expect 'the SSH session is elevated' ($Level -like '*S-1-16-12288*') $Level

  Start-AtThePc 'first' @"
Note 'level' "`$(whoami /groups)"
Run 'created' @('new', 'drv_desk_bash_1')
for (`$Try = 0; `$Try -lt 600 -and -not (Test-Path -LiteralPath '$Notes\go'); `$Try++) { Start-Sleep -Milliseconds 500 }
Run 'listed' @('list')
"@
  $Level = Wait-Note 'level'
  Expect 'the task is elevated' ($Level -like '*S-1-16-12288*') $Level
  $Created = Wait-Note 'created'
  Expect 'a tab is created at the PC' ($Created -match '^0') $Created
  Expect 'its engine runs at the medium level' ((Get-EnginePipes 'medium').Count -eq 1) "$(Get-EnginePipes 'medium')"
  Expect 'no engine runs at the high level' ((Get-EnginePipes 'high').Count -eq 0) "$(Get-EnginePipes 'high')"

  $Listed = Invoke-Phone "$script:Run list"
  Expect 'the tab of the PC is listed over SSH' ($Listed -like '*//|drv_desk_bash_1|*') $Listed
  Expect 'the tab of the elevated list was taken in' ($Listed -like '*//|drv_above_bash_1|*') $Listed
  Expect 'the elevated list is gone' (-not (Test-Path -LiteralPath $Above)) 'still there'

  $Used = Invoke-Test $script:PhonePort $Admin 'drv_desk_bash_1'
  Expect 'the tab of the PC is used over SSH and has no administrator level' ($Used -eq 0) "the client of Drover ended with $Used, what it saw is above"

  $Made = Invoke-Phone "$script:Run new drv_phone_bash_1"
  Expect 'a tab is created over SSH' ($Made -match '^0') $Made
  Set-Content -LiteralPath (Join-Path $Notes 'go') -Value 'go'
  $Seen = Wait-Note 'listed'
  Expect 'the tab of the phone is listed at the PC' ($Seen -like '*//|drv_phone_bash_1|*') $Seen

  $Stopped = Invoke-Phone "$script:Run stop"
  Expect 'the engine started at the PC is stopped over SSH' ($Stopped -match '^0') $Stopped
  Wait-NoEngine 'medium'
  $Made = Invoke-Phone "$script:Run new drv_phone_bash_2"
  Expect 'an engine is started over SSH' ($Made -match '^0') $Made
  Expect 'it runs at the medium level' ((Get-EnginePipes 'medium').Count -eq 1) "$(Get-EnginePipes 'medium')"

  Start-AtThePc 'second' @"
Run 'found' @('list')
Run 'added' @('new', 'drv_desk_bash_2')
"@
  $Seen = Wait-Note 'found'
  Expect 'the tab of an engine started over SSH is listed at the PC' ($Seen -like '*//|drv_phone_bash_2|*') $Seen
  $Added = Wait-Note 'added'
  Expect 'the PC creates a tab in that engine' ($Added -match '^0') $Added
  $Listed = Invoke-Phone "$script:Run list"
  Expect 'both tabs are listed over SSH' ($Listed -like '*//|drv_phone_bash_2|*' -and $Listed -like '*//|drv_desk_bash_2|*') $Listed
  $Stopped = Invoke-Phone "$script:Run stop"
  Expect 'the engine is stopped' ($Stopped -match '^0') $Stopped
}

function Test-ElevatedEngine {
  Say 'What an elevated engine still does, and refuses, on an account with two levels'
  Wait-NoEngine 'medium'
  $Served = Invoke-Phone "$script:Run serve 2"
  Expect 'an elevated engine is refused as a daemon' ($Served -match '^1' -and $Served -like '*not_lowered*') $Served
  Expect 'it opened no pipe' ((Get-EnginePipes 'high').Count -eq 0) "$(Get-EnginePipes 'high')"

  $Filed = Invoke-Phone "$script:Run new drv_file_bash_1 > drover-refused.txt"
  Expect 'an answer meant for a file is refused' ($Filed -match '^1' -and $Filed -like '*not_lowered*') $Filed
  $Listed = Invoke-Phone "$script:Run list"
  Expect 'and nothing was done for it' ($Listed -match '^0' -and $Listed -notlike '*drv_file_bash_1*') $Listed
  $Stopped = Invoke-Phone "$script:Run stop"
  Expect 'the engine is stopped before the elevated one' ($Stopped -match '^0') $Stopped
  Wait-NoEngine 'medium'

  Set-ItemProperty -Path $UacKey -Name EnableLUA -Value 0 -Type DWord
  $Made = Invoke-Phone "$script:Run new drv_old_bash_1"
  Set-ItemProperty -Path $UacKey -Name EnableLUA -Value 1 -Type DWord
  Expect 'an engine runs elevated, as an earlier version left it' ($Made -match '^0' -and (Get-EnginePipes 'high').Count -eq 1) "$Made $(Get-EnginePipes 'high')"

  $Conversation = Open-Conversation
  $Said = Send-ToEngine $Conversation 'list'
  Expect 'the elevated engine that runs is still listed' ($Said -like '*//|drv_old_bash_1|*') $Said
  Expect 'no second engine is started beside it' ((Get-EnginePipes 'medium').Count -eq 0) "$(Get-EnginePipes 'medium')"
  $Said = Send-ToEngine $Conversation "hooks`tstatus`t"
  Expect 'no hook is read or written by an elevated conversation' ($Said -like 'no not_lowered*') $Said
  $Said = Send-ToEngine $Conversation "machine`tname`tElevated"
  Expect 'no name is written by an elevated conversation' ($Said -like 'no not_lowered*') $Said
  $NameFile = "C:\Users\$Admin\AppData\Local\drover-engine\machine.name"
  Expect 'and no file holds it' (-not (Test-Path -LiteralPath $NameFile)) 'the file is there'
  $Said = Send-ToEngine $Conversation 'list'
  Expect 'an elevated conversation still reads the name and place' ($Said -like '*__drover_machine_name|*') $Said
  $Stopped = Invoke-Phone "$script:Run stop"
  Expect 'the elevated engine is stopped' ($Stopped -match '^0') $Stopped
  Wait-NoEngine 'high'
  $Said = Send-ToEngine $Conversation 'list'
  Expect 'a conversation left elevated does not list nothing' ($Said -like 'no not_lowered*') $Said
  $Ended = $Conversation.WaitForExit(30000)
  if (-not $Ended) { $Conversation.Kill() }
  Expect 'and it ends' $Ended 'still running'
  $Listed = Invoke-Phone "$script:Run list"
  Expect 'the next one is lowered and answers' ($Listed -match '^0') $Listed
}

try {
  Say 'System'
  $Version = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  Write-Host "$($Version.ProductName), build $($Version.CurrentBuild).$($Version.UBR)"
  Write-Host "Windows PowerShell $($PSVersionTable.PSVersion)"
  $Protection = Get-MpComputerStatus -ErrorAction SilentlyContinue
  if ($Protection) { Write-Host "Defender real-time protection: $($Protection.RealTimeProtectionEnabled), behaviour monitoring: $($Protection.BehaviorMonitorEnabled), script scanning: $($Protection.AMServiceEnabled)" } else { Write-Host 'Defender status: not readable' }

  $Typing = [Console]::InputEncoding
  Write-Host "Console input code page $($Typing.CodePage), $($Typing.GetPreamble().Length) bytes written before what this script types into a program"
  if ($Typing.GetPreamble().Length -gt 0) { [Console]::InputEncoding = New-Object Text.UTF8Encoding $false }

  Say 'Folders'
  New-Folder $Root
  Invoke-Tool icacls.exe $Root /inheritance:r /grant:r "${SystemSid}:(OI)(CI)F" "${AdminsSid}:(OI)(CI)F" "${UsersSid}:(OI)(CI)RX"
  $HostFolder = Join-Path $Root 'host'
  New-Folder $HostFolder
  Invoke-Tool icacls.exe $HostFolder /inheritance:r /grant:r "${SystemSid}:(OI)(CI)F" "${AdminsSid}:(OI)(CI)F"
  New-Folder (Join-Path $Root 'keys')
  $TestPlaced = Join-Path $Root (Split-Path -Leaf $Test)
  Copy-Item -LiteralPath $Test -Destination $TestPlaced
  if ($OlderEngine -ne '') {
    $OlderPlaced = Join-Path $Root 'older-engine.exe'
    Copy-Item -LiteralPath $OlderEngine -Destination $OlderPlaced
  }
  if ($PreviousEngine -ne '') {
    $PreviousPlaced = Join-Path $Root 'previous-engine.exe'
    Copy-Item -LiteralPath $PreviousEngine -Destination $PreviousPlaced
  }

  if ($FromLinux) {
    Say 'A Linux system beside Windows (WSL 1), from the root file system given'
    & wsl.exe --status | Show-Plain
    & wsl.exe --import $Distribution (Join-Path $Root 'wsl') $RootFileSystem --version 1 | Show-Plain
    if ($LASTEXITCODE -ne 0) {
      Write-Host "this wsl.exe does not take --version ($LASTEXITCODE): importing with its default"
      & wsl.exe --import $Distribution (Join-Path $Root 'wsl') $RootFileSystem | Show-Plain
      if ($LASTEXITCODE -ne 0) { throw "the Linux system was not imported: $LASTEXITCODE" }
    }
    $Imported = $true
    & wsl.exe -l -v | Show-Plain
    & wsl.exe -d $Distribution -- uname -a | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "the Linux system does not start: $LASTEXITCODE" }
    & wsl.exe -d $Distribution -- sh -c "grep -i microsoft /proc/version >/dev/null && ! grep -qi wsl2 /proc/version" | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'the Linux system is not a WSL 1 one: it would not share the network of Windows' }
    & wsl.exe -d $Distribution -- cat /etc/os-release | Out-Host
    & wsl.exe -d $Distribution -- sh -c "cp '$(Convert-ToLinuxPath $TestPlaced)' /root/windows-ssh-test && chmod 755 /root/windows-ssh-test && ls -l /root/windows-ssh-test" | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'the test program could not be copied into the Linux system' }
  }

  Say "Win32-OpenSSH $PinnedVersion, pinned by checksum"
  $Zip = Join-Path $Root 'openssh.zip'
  Invoke-Tool curl.exe -fsSL --retry 3 -o $Zip $PinnedUrl
  $Digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $Zip).Hash.ToLower()
  if ($Digest -ne $PinnedSha256) { throw "checksum of the OpenSSH package is $Digest" }
  Expand-Archive -LiteralPath $Zip -DestinationPath (Join-Path $Root 'pinned')
  $PinnedDaemon = (Get-ChildItem -LiteralPath (Join-Path $Root 'pinned') -Recurse -Filter sshd.exe | Select-Object -First 1).FullName
  $Keygen = Join-Path (Split-Path $PinnedDaemon) 'ssh-keygen.exe'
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

  Say 'Test users and the host key, never printed'
  foreach ($User in $Users) { New-TestUser $User.Name $User.Group }
  $HostKey = Join-Path $HostFolder 'ssh_host_ed25519_key'
  New-HostKey $Keygen $HostKey
  Invoke-Tool icacls.exe $HostKey /setowner $AdminsSid
  Invoke-Tool icacls.exe $HostKey /reset

  Say 'SSH servers on 127.0.0.1'
  $Servers = @()
  if ((Test-Path -LiteralPath $InboxDaemon) -and (Start-TestServer 'inbox' $InboxDaemon 2201)) {
    $Servers += @{ Label = "in-box $((Get-Item $InboxDaemon).VersionInfo.FileVersion)"; Port = 2201 }
  }
  if (Start-TestServer 'pinned' $PinnedDaemon 2202) {
    $Servers += @{ Label = "pinned $((Get-Item $PinnedDaemon).VersionInfo.FileVersion)"; Port = 2202 }
  }
  if ($Servers.Count -eq 0) { throw 'no SSH server could be started' }
  Write-Host (($Servers | ForEach-Object { "$($_.Label) on port $($_.Port)" }) -join ', ')

  Say 'Shells'
  $Shells = @(
    @{ Label = 'cmd'; Path = '' },
    @{ Label = 'Windows PowerShell'; Path = 'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe' }
  )
  $Bash = 'C:\Program Files\Git\bin\bash.exe'
  if (Test-Path -LiteralPath $Bash) {
    $Shells += @{ Label = 'Git Bash'; Path = $Bash }
    Write-Host "Git Bash $((Get-Item $Bash).VersionInfo.ProductVersion) at $Bash"
  }

  $Client = if ($FromLinux) { 'Linux (WSL 1)' } else { 'Windows' }
  $WatchLog = Join-Path $Root 'watch.log'
  $Watch = Start-Job -ScriptBlock $Watcher -ArgumentList @(@($Users | ForEach-Object { $_.Name }), $WatchLog)
  $Failures = 0
  Register-CimIndicationEvent -Query "SELECT * FROM Win32_ProcessStartTrace WHERE ProcessName = 'scp.exe'" -SourceIdentifier DroverScp
  Write-Host "scp.exe on the path of the system: $(@(where.exe scp.exe 2>$null) -join ', ')"
  foreach ($Round in 1..$Rounds) {
    foreach ($Server in $Servers) {
      foreach ($Shell in $Shells) {
        foreach ($User in $Users) {
          Invoke-Case $Round $Server $Shell $User $User.Kind
        }
      }
    }
  }

  Say 'Windows told to separate two levels, as on a PC: from here an elevated engine steps down'
  $UacBefore = (Get-ItemProperty -Path $UacKey -Name EnableLUA).EnableLUA
  Write-Host "EnableLUA of this runner: $UacBefore"
  Set-ItemProperty -Path $UacKey -Name EnableLUA -Value 1 -Type DWord
  $UacChanged = $true
  $Administrator = $Users[0]
  $Admin = $Administrator.Name
  foreach ($Server in $Servers) {
    foreach ($Shell in $Shells) {
      Invoke-Case 'two levels' $Server $Shell $Administrator 'administrator, two levels'
    }
  }
  if ($Engine -ne '') {
    $script:Ssh = Join-Path (Split-Path $PinnedDaemon) 'ssh.exe'
    $script:PhonePort = $Servers[-1].Port
    Test-OneList
    Test-ElevatedEngine
  }
  if ($Failures -eq 0) { $Code = 0 }
} finally {
  if ($Results.Count -gt 0) {
    $Table = @("### Drover core over SSH to $($Version.ProductName) build $($Version.CurrentBuild)", '',
      '| Round | Client | SSH server | Default shell | Account | Result | Time | scp.exe started |', '| --- | --- | --- | --- | --- | --- | --- | --- |') + $Results
    $Table | ForEach-Object { Write-Host $_ }
    Write-Host "$Failures of $($Results.Count) cases failed"
    if ($env:GITHUB_STEP_SUMMARY) { $Table + '' | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY -Encoding utf8 }
  }
  Say 'Cleaning'
  if ($UacChanged) { Set-ItemProperty -Path $UacKey -Name EnableLUA -Value $UacBefore -Type DWord }
  foreach ($Task in $TaskNames) { Unregister-ScheduledTask -TaskName $Task -Confirm:$false -ErrorAction SilentlyContinue }
  Unregister-Event -SourceIdentifier DroverScp -ErrorAction SilentlyContinue
  if ($Watch) { Stop-Job $Watch -ErrorAction SilentlyContinue; Remove-Job $Watch -Force -ErrorAction SilentlyContinue }
  Set-DefaultShell ''
  Stop-Engines
  foreach ($Name in $Services) {
    Stop-Service -Name $Name -Force -ErrorAction SilentlyContinue
    & sc.exe delete $Name | Out-Null
  }
  if ($Imported) { & wsl.exe --unregister $Distribution | Out-Null }
  foreach ($User in $Users) {
    Remove-LocalUser -Name $User.Name -ErrorAction SilentlyContinue
  }
}
exit $Code
