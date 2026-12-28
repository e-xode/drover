param([Parameter(Mandatory = $true)][string]$Folder)

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Version = '1.25.261218001'
$Address = "https://api.nuget.org/v3-flatcontainer/microsoft.windows.console.conpty/$Version/microsoft.windows.console.conpty.$Version.nupkg"
$PackageDigest = '86e2d70f26646b6d717471d31d3c66651de9c2d96fd3e893a798e1682c9054ed'
$Files = @(
  @{ Name = 'conpty.dll'; From = 'runtimes\win-x64\native\conpty.dll'; Digest = '0942fb3251d93a0da10fdb14a67addd841ed884fa2e3198edebcf11a226d6a12' },
  @{ Name = 'OpenConsole.exe'; From = 'build\native\runtimes\x64\OpenConsole.exe'; Digest = 'df8593637a0609b291633c5652bdf887b3d7375c2e68194f56a6593525744980' }
)
$Publisher = 'O=Microsoft Corporation,'

function Assert-Digest([string]$File, [string]$Expected) {
  $Found = (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($Found -ne $Expected) { throw "$File has the digest $Found, not $Expected" }
}

$Work = Join-Path ([System.IO.Path]::GetTempPath()) "conpty-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $Work | Out-Null
try {
  $Package = Join-Path $Work 'package.zip'
  Invoke-WebRequest -Uri $Address -OutFile $Package -UseBasicParsing
  Assert-Digest $Package $PackageDigest
  Expand-Archive -LiteralPath $Package -DestinationPath (Join-Path $Work 'package')

  New-Item -ItemType Directory -Path $Folder -Force | Out-Null
  foreach ($File in $Files) {
    $Source = Join-Path (Join-Path $Work 'package') $File.From
    Assert-Digest $Source $File.Digest
    $Signature = Get-AuthenticodeSignature -LiteralPath $Source
    if ($Signature.Status -ne 'Valid') { throw "$($File.Name): signature $($Signature.Status)" }
    $Subject = $Signature.SignerCertificate.Subject
    if (-not $Subject.Contains($Publisher)) { throw "$($File.Name): signed by $Subject" }
    $Placed = Join-Path $Folder $File.Name
    Copy-Item -LiteralPath $Source -Destination $Placed
    Assert-Digest $Placed $File.Digest
    $Size = (Get-Item -LiteralPath $Placed).Length
    $Product = (Get-Item -LiteralPath $Placed).VersionInfo.ProductVersion
    Write-Host "$($File.Name): $Size bytes, version $Product, sha256 $($File.Digest), signature $($Signature.Status), $Subject"
  }
} finally {
  Remove-Item -LiteralPath $Work -Recurse -Force
}
Write-Host "Microsoft.Windows.Console.ConPTY $Version is in $Folder"
