# Transaction mode requires a clean test account. Prefer a disposable Windows guest.
# The default checks both local fixtures without launching Windows Installer.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Before,
    [Parameter(Mandatory)][string]$After,
    [switch]$ExerciseRecovery,
    [switch]$Execute
)
$ErrorActionPreference = 'Stop'

function Assert-Lifecycle {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) { throw $Message }
}

function Read-Fixture {
    param([string]$Directory, [switch]$BeforeUpgrade)
    $base = (Get-Item -LiteralPath $Directory).FullName
    $sums = Get-Content -LiteralPath (Join-Path $base 'SHA256SUMS.txt')
    $metadataPath = Join-Path $base 'RELEASE-METADATA.txt'
    $meta = Get-Content -LiteralPath $metadataPath -Raw | ConvertFrom-StringData
    Assert-Lifecycle ($meta.'msi-purpose' -eq 'local-test-only' -and $meta.version -match '^[0-9]+\.[0-9]+\.[0-9]+(?:-test|-private-preview\.[0-9]+)?$') 'Expected a local FFinder test package.'
    $msi = Join-Path $base "FFinder-$($meta.version)-windows-x64.msi"
    foreach ($path in $metadataPath,$msi) {
        $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash
        Assert-Lifecycle ($sums -contains "$hash  $(Split-Path -Leaf $path)") "Checksum mismatch for $path"
    }
    Assert-Lifecycle ($meta.'executable-sha256' -match '^[a-f0-9]{64}$') 'Missing executable digest.'
    $version = [version]$meta.'msi-product-version'
    $inspect = Join-Path $PSScriptRoot 'inspect-msi-database.ps1'
    $options = @()
    if ($BeforeUpgrade) { $options += '-AllowLegacyStartup' }
    & powershell.exe -NoProfile -File $inspect -MsiPath $msi -ExpectedVersion $version @options | Out-Host
    Assert-Lifecycle ($LASTEXITCODE -eq 0) "Invalid installer database for $version"
    return @{ Path=$msi; Version=$version; ExeHash=$meta.'executable-sha256'; Hash=$hash }
}

$old = Read-Fixture $Before -BeforeUpgrade
$new = Read-Fixture $After
Assert-Lifecycle ($old.Version -lt $new.Version) 'The second installer must be newer.'
if ($ExerciseRecovery) {
    Assert-Lifecycle ($old.ExeHash -ne $new.ExeHash) 'Recovery testing requires two distinct executable builds.'
}
Write-Host "Verified MSI pair $($old.Version) -> $($new.Version)"
if (-not $Execute) {
    Write-Host 'Preflight only. No installation, registry changes or app launch.'
    return
}

$identity = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
Assert-Lifecycle (-not $identity.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) 'Use a non-elevated test account.'
$local = [Environment]::GetFolderPath('LocalApplicationData')
$install = Join-Path $local 'Programs\FFinder'
$exe = Join-Path $install 'bin\ffinder.exe'
$settings = Join-Path $local 'FFinder'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'FFinder.lnk'
$marker = 'HKCU:\Software\FFinder\Installer'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function Get-LoginValue([string]$Name) {
    if (Test-Path -LiteralPath $run) { (Get-ItemProperty -LiteralPath $run -ErrorAction Stop).$Name }
}
Assert-Lifecycle ([Environment]::Is64BitProcess) 'Use 64-bit PowerShell for the x64 MSI test.'
Assert-Lifecycle ($env:LOCALAPPDATA -eq $local) 'Use an unredirected profile.'
foreach ($path in $install,$settings,$marker,$link) {
    Assert-Lifecycle (-not (Test-Path -LiteralPath $path)) "Use a clean account. Already present: $path"
}
Assert-Lifecycle (-not (Get-Process ffinder -ErrorAction SilentlyContinue)) 'An FFinder process already exists.'
Assert-Lifecycle (-not (Get-Service FFinderService -ErrorAction SilentlyContinue)) 'Unexpected legacy service.'
Assert-Lifecycle ($null -eq (Get-LoginValue FFinderTray) -and $null -eq (Get-LoginValue FFinderInstalledTray)) 'An existing startup registration was found.'
$logs = New-Item -ItemType Directory -Path (Join-Path $env:TEMP "ffinder-lifecycle-$([guid]::NewGuid())")
Write-Host "Local installer evidence: $logs"

function Assert-BinaryAvailable {
    # Never ask MSI to overwrite a locked image on the host. A silent
    # installation can otherwise leave a replacement pending until reboot.
    if (Test-Path -LiteralPath $exe) {
        $file = [IO.File]::Open($exe, 'Open', 'Read', 'None')
        $file.Dispose()
    }
}

function Invoke-Transaction($Package, [string]$Stage, [switch]$Remove, [switch]$ExpectDowngrade, [switch]$Repair, [switch]$LockPackage) {
    Assert-BinaryAvailable
    $log = Join-Path $logs "$Stage.log"
    $operation = if ($Remove) { '/x' } elseif ($Repair) { '/fpu' } else { '/i' }
    Assert-Lifecycle ((Get-FileHash -LiteralPath $Package.Path).Hash -eq $Package.Hash) 'Fixture changed after preflight.'
    $arguments = '{0} "{1}" /qn /norestart /L*v "{2}"' -f $operation,$Package.Path,$log
    $lock = $null
    try {
        if ($LockPackage) { $lock = [IO.File]::Open($Package.Path, 'Open', 'Read', 'None') }
        $process = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList $arguments -WindowStyle Hidden -PassThru -Wait
    } finally {
        if ($lock) { $lock.Dispose() }
    }
    if ($LockPackage) {
        Assert-Lifecycle ($process.ExitCode -eq 1619) "Expected a package-open failure, got MSI code $($process.ExitCode)."
    } elseif ($ExpectDowngrade) {
        Assert-Lifecycle ($process.ExitCode -eq 1603 -and (Select-String -LiteralPath $log -SimpleMatch 'A newer version of FFinder is already installed.' -Quiet)) 'Downgrade was not explicitly blocked.'
    } else {
        Assert-Lifecycle ($process.ExitCode -eq 0) "$Stage failed with MSI code $($process.ExitCode). Inspect $log"
    }
    Write-Host "$Stage verified"
}

function Assert-Installed($Package,[bool]$Startup) {
    Assert-Lifecycle ((Get-FileHash -LiteralPath $exe).Hash -eq $Package.ExeHash) 'Installed executable mismatch.'
    Assert-Lifecycle ((Get-ItemProperty -LiteralPath $marker).Application -eq $exe -and (Get-ItemProperty -LiteralPath $marker).Documents -eq $Package.Version.ToString()) 'Incorrect installed version or path.'
    Assert-Lifecycle (Test-Path -LiteralPath $link) 'Start menu shortcut missing.'
    $value = Get-LoginValue FFinderInstalledTray
    $expected = if ($Startup) { '"{0}" tray --login' -f $exe }
    if ($Startup -and $Package.Path -eq $old.Path -and $value -eq ('"{0}" tray' -f $exe)) {
        $expected = '"{0}" tray' -f $exe
    }
    Assert-Lifecycle ($value -eq $expected -and $null -eq (Get-LoginValue FFinderTray)) 'Unexpected sign-in entry.'
    $state = if ($Startup) { 'enabled' } else { 'disabled' }
    $status = & $exe admin startup status
    Assert-Lifecycle ($LASTEXITCODE -eq 0 -and $status -match "is $state") 'Startup status mismatch.'
    Assert-Lifecycle (-not (Get-Service FFinderService -ErrorAction SilentlyContinue)) 'Unexpected machine service.'
}

function Assert-Removed {
    foreach ($path in $install,$link,$marker) {
        Assert-Lifecycle (-not (Test-Path -LiteralPath $path)) "Uninstall left $path"
    }
    Assert-Lifecycle ($null -eq (Get-LoginValue FFinderTray) -and $null -eq (Get-LoginValue FFinderInstalledTray)) 'Uninstall left a startup registration.'
}

Invoke-Transaction $old 'install'
Assert-Installed $old $false
& $exe admin startup enable
Assert-Lifecycle ($LASTEXITCODE -eq 0) 'Startup opt-in failed.'
Assert-Installed $old $true
& $exe admin cache disable
Assert-Lifecycle ($LASTEXITCODE -eq 0) 'Cache opt-out failed.'
$profile = Join-Path $settings 'profile.ffprofile'
& $exe profile add-filter $profile reports ext:txt --output json
Assert-Lifecycle ($LASTEXITCODE -eq 0) 'Saved filter creation failed.'
$policy = Join-Path $settings 'folder-roots.ffroots.cache-policy'
$hashes = @{}
foreach ($file in $profile,$policy) { $hashes[$file] = (Get-FileHash -LiteralPath $file).Hash }
function Assert-Preserved {
    foreach ($file in $hashes.Keys) {
        Assert-Lifecycle ((Get-FileHash -LiteralPath $file).Hash -eq $hashes[$file]) "Settings changed: $file"
    }
}
if ($ExerciseRecovery) {
    $blocked = $false
    $held = [IO.File]::Open($exe, 'Open', 'Read', 'None')
    try {
        try { Assert-BinaryAvailable }
        catch [IO.IOException] { $blocked = ($_.Exception.HResult -band 0xffff) -eq 32 }
    } finally { $held.Dispose() }
    Assert-Lifecycle $blocked 'Exclusive binary lock was not detected.'
    Write-Host 'Installed executable sharing violation detected before MSI invocation.'
    Invoke-Transaction $new 'locked-package' -LockPackage
    Assert-Installed $old $true
    Assert-Preserved
}
Invoke-Transaction $new 'upgrade'
Assert-Installed $new $true
Assert-Preserved
if ($ExerciseRecovery) {
    # Change only the isolated MSI-owned test value. The portable value is never touched.
    $original = Get-LoginValue FFinderInstalledTray
    $savedExe = Join-Path $logs 'before-repair.bin'
    try {
        Set-ItemProperty -LiteralPath $run -Name FFinderInstalledTray -Value ''
        $diagnostic = Join-Path $logs 'startup-check.txt'
        $check = Start-Process -FilePath $exe -ArgumentList 'admin startup status' -WindowStyle Hidden -Wait -PassThru -RedirectStandardError $diagnostic
        Assert-Lifecycle ($check.ExitCode -eq 1 -and (Select-String -LiteralPath $diagnostic -SimpleMatch 'Repair the installation' -Quiet)) 'The app missed a damaged startup command.'
        Assert-BinaryAvailable
        Assert-Lifecycle ((Get-FileHash -LiteralPath $exe).Hash -eq $new.ExeHash) 'Unexpected application file before repair.'
        Move-Item -LiteralPath $exe -Destination $savedExe
        Invoke-Transaction $new 'repair' -Repair
        Assert-Installed $new $true
        Assert-Preserved
    } finally {
        # Leave a usable test installation if repair failed.
        if ((Test-Path -LiteralPath $savedExe) -and -not (Test-Path -LiteralPath $exe)) {
            Move-Item -LiteralPath $savedExe -Destination $exe
        }
        if ((Get-LoginValue FFinderInstalledTray) -eq '') {
            Set-ItemProperty -LiteralPath $run -Name FFinderInstalledTray -Value $original
        }
    }
}
Invoke-Transaction $old 'blocked-downgrade' -ExpectDowngrade
Assert-Installed $new $true
Assert-Preserved
Invoke-Transaction $new 'uninstall' -Remove
Assert-Removed
Assert-Preserved
Invoke-Transaction $new 'reinstall'
Assert-Installed $new $false
Assert-Preserved
& $exe admin startup enable
Assert-Lifecycle ($LASTEXITCODE -eq 0) 'Startup enable after reinstall failed.'
Assert-Installed $new $true
& $exe admin startup disable
Assert-Lifecycle ($LASTEXITCODE -eq 0) 'Startup disable failed.'
Assert-Installed $new $false
Invoke-Transaction $new 'final-uninstall' -Remove
Assert-Removed
Assert-Preserved
Write-Host 'MSI lifecycle passed. Review the retained test profile and local logs.'
