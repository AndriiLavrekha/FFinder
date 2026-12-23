# Signs an installer for the in-app updater. Only the publisher runs this.
# minisign asks for the key password itself. See docs/15_release_distribution.md.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('\A[0-9]+\.[0-9]+\.[0-9]+\z')][string]$Version,
    [string]$Directory = "artifacts/release",
    [string]$KeyPath = (Join-Path $HOME ".minisign/ffinder.key"),
    [string]$Minisign = "minisign"
)
$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not [IO.Path]::IsPathRooted($Directory)) { $Directory = Join-Path $repoRoot $Directory }
$name = "FFinder-$Version-windows-x64.msi"
$msi = Join-Path $Directory $name
$comment = "FFinder $Version windows-x64"

$hash = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash.ToLowerInvariant()
if ((Get-Content -LiteralPath (Join-Path $Directory "SHA256SUMS.txt")) -notcontains "$hash  $name") {
    throw "The installer does not match SHA256SUMS.txt."
}
$metadata = Get-Content -LiteralPath (Join-Path $Directory "RELEASE-METADATA.txt")
if ($metadata -notcontains "version=$Version" -or $metadata -notcontains "msi-purpose=release") {
    throw "Build the installer with package-release.ps1 -ReleaseMsi first."
}
& $Minisign -S -s $KeyPath -m $msi -x "$msi.minisig" -t $comment
if ($LASTEXITCODE -ne 0) { throw "Signing failed." }
$verified = & $Minisign -V -Q -p (Join-Path $repoRoot "assets/update-key.pub") -m $msi -x "$msi.minisig"
if ($LASTEXITCODE -ne 0 -or $verified -ne $comment) {
    Remove-Item -LiteralPath "$msi.minisig" -Force
    throw "The signature does not match the public key built into FFinder."
}
Write-Host "Signed $name"
