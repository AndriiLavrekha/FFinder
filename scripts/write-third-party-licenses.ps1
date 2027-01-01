# Collects the license texts of every Rust library and font in ffinder.exe,
# and of the Rust standard library. The packages must carry them.
param(
    [Parameter(Mandatory = $true)]
    [string]$OutputDir
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$target = "x86_64-pc-windows-msvc"
$manifest = Join-Path $repoRoot "Cargo.toml"

# The toolchain ships this file for programs that contain its library.
$sysroot = (& rustup run stable rustc --print sysroot).Trim()
Copy-Item -LiteralPath (Join-Path $sysroot "share/doc/rust/COPYRIGHT-library.html") `
    -Destination (Join-Path $OutputDir "RUST-LIBRARY-LICENSES.html") -Force

$tree = & rustup run stable cargo tree --locked --manifest-path $manifest -p ffinder-app -e normal --target $target --prefix none -f "{p}"
if ($LASTEXITCODE -ne 0) { throw "cargo tree failed with exit code $LASTEXITCODE" }
$linked = @{}
foreach ($line in $tree) {
    if ($line -match '^(\S+) v(\S+)') { $linked["$($Matches[1]) $($Matches[2])"] = $true }
}
$json = & rustup run stable cargo metadata --locked --format-version 1 --manifest-path $manifest --filter-platform $target
if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed with exit code $LASTEXITCODE" }
# "source" is empty for the crates of this project.
$packages = @(($json | Out-String | ConvertFrom-Json).packages |
    Where-Object { $_.source -and $linked["$($_.name) $($_.version)"] } | Sort-Object name, version)
if (-not $packages) { throw "No libraries found." }

$texts = [ordered]@{}
function Add-LicenseText([string]$Path, [string]$User) {
    $text = [IO.File]::ReadAllText($Path).Replace("`r`n", "`n").Trim()
    if (-not $texts.Contains($text)) { $texts[$text] = New-Object Collections.Generic.List[string] }
    if (-not $texts[$text].Contains($User)) { $texts[$text].Add($User) }
}

$list = foreach ($package in $packages) {
    $id = "$($package.name) $($package.version)"
    $directory = Split-Path -Parent $package.manifest_path
    # Fonts keep their licenses in a subfolder under the names of the fonts.
    $files = @([IO.Directory]::GetFiles($directory, '*', 'AllDirectories') -match
        '[\\/]([^\\/]*licen[sc]e[^\\/]*|copying[^\\/]*|copyright[^\\/]*|notice[^\\/]*|OFL\.txt|UFL\.txt|Hack-Regular\.txt)$' -notmatch
        '\.(rs|html)$' | Where-Object {
        # A few libraries publish only a pointer such as "../LICENSE.MIT".
        [IO.File]::ReadAllText($_).Trim() -notmatch '\A\.\./\S+\z' -and
        $_.Substring($directory.Length) -notmatch '[\\/](tests|examples|benches)[\\/]'
    } | Sort-Object)
    foreach ($file in $files) { Add-LicenseText $file $id }
    if ($package.name -like 'accesskit*') {
        Add-LicenseText (Join-Path $repoRoot "installer/licenses/accesskit-LICENSE.chromium") $id
    }
    # Some libraries publish no license file. Apache-2.0 needs only its text,
    # which is in this list; BSL-1.0 and CC0-1.0 ask for nothing in a program.
    if (-not $files -and $package.license -notmatch 'Apache-2\.0|^BSL-1\.0$|^CC0-1\.0$') {
        throw "$id ($($package.license)) has no license file. Add its text to installer/licenses."
    }
    "$id | $($package.license) | https://crates.io/crates/$($package.name)/$($package.version)"
}
$apache = [IO.File]::ReadAllText((Join-Path $repoRoot "LICENSE-APACHE")).Replace("`r`n", "`n").Trim()
if (-not $texts.Contains($apache)) { $texts[$apache] = New-Object Collections.Generic.List[string] }
$texts[$apache].Add("libraries above under Apache-2.0 that publish no license file")

$rule = "=" * 78
$out = @(
    "Third-party licenses of FFinder", "",
    "ffinder.exe is built with the libraries below. Their source code is at the address",
    "beside each name. The license texts follow the list. Where a library offers a",
    "choice, FFinder uses it under Apache-2.0 or MIT if it is one of them.",
    "The licenses of the Rust standard library are in RUST-LIBRARY-LICENSES.html.", ""
) + $list
foreach ($text in $texts.Keys) {
    $out += "", $rule, "Used by: $($texts[$text] -join ', ')", $rule, "", $text
}
[IO.File]::WriteAllText((Join-Path $OutputDir "THIRD-PARTY-LICENSES.txt"), (($out -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
Write-Host "third-party licenses: $($packages.Count) libraries, $($texts.Count) texts"
