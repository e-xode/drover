$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Packages = @('-p', 'drover-winsys', '-p', 'drover-engine')
$Failed = @()

Write-Host '== Build the tests'
$Messages = & cargo test --locked --no-run --message-format=json @Packages
if ($LASTEXITCODE -ne 0) { throw "the tests were not built: $LASTEXITCODE" }
$Built = @($Messages | Where-Object { "$_".StartsWith('{') } | ForEach-Object { $_ | ConvertFrom-Json } |
  Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.executable })
if ($Built.Count -eq 0) { throw 'no test was built' }

foreach ($Test in $Built) {
  Write-Host ''
  Write-Host "== $($Test.target.name) ($($Test.executable))"
  Push-Location -LiteralPath (Split-Path -Parent $Test.manifest_path)
  try {
    & $Test.executable --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { $Failed += $Test.target.name }
  } finally {
    Pop-Location
  }
}

if ($Failed.Count -gt 0) { throw "failed: $($Failed -join ', ')" }
Write-Host ''
Write-Host "Every test passed, in $($Built.Count) programs started outside cargo."
