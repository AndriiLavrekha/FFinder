<#
.SYNOPSIS
    Validates the FFinder MSI database rows via the WindowsInstaller COM API.

    Run as a child process by scripts/test-release-packaging.ps1: exiting the
    process releases every COM handle, so the .msi file is left unlocked for
    cleanup. Exits 0 when all assertions pass, non-zero otherwise.
#>
param(
    [Parameter(Mandatory = $true)][string]$MsiPath,
    [Parameter(Mandatory = $true)][string]$ExpectedVersion,
    [switch]$AllowLegacyStartup
)

$ErrorActionPreference = "Stop"

function Assert-True {
    param([bool]$Condition, [string]$Message)
    if (-not $Condition) {
        Write-Host "MSI ASSERTION FAILED: $Message"
        exit 1
    }
}

function Get-MsiRows {
    param(
        [Parameter(Mandatory = $true)]$Database,
        [Parameter(Mandatory = $true)][string]$Sql
    )
    $view = $Database.OpenView($Sql)
    $null = $view.Execute()
    $rows = @()
    while ($true) {
        $record = $view.Fetch()
        if ($null -eq $record) { break }
        $fieldCount = $record.GetType().InvokeMember('FieldCount', 'GetProperty', $null, $record, $null)
        $fields = @()
        for ($i = 1; $i -le $fieldCount; $i++) {
            $fields += [string]$record.GetType().InvokeMember('StringData', 'GetProperty', $null, $record, @([int]$i))
        }
        $rows += , ($fields -join '|')
    }
    $null = $view.Close()
    $rows
}

$installer = New-Object -ComObject WindowsInstaller.Installer
# msiOpenDatabaseModeReadOnly = 0
$database = $installer.OpenDatabase($MsiPath, 0)

$properties = @(Get-MsiRows -Database $database -Sql "SELECT Property, Value FROM Property")
Assert-True ($properties -contains "ProductName|FFinder") "ProductName must be FFinder."
Assert-True ($properties -contains "ProductVersion|$ExpectedVersion") "ProductVersion must be $ExpectedVersion."
$family = '{5E09DE82-B46D-4F40-ACA2-2B00E2C33AC8}'
Assert-True ($properties -contains "UpgradeCode|$family") "Unexpected installer family."
$version = [version]$ExpectedVersion
$identity = '{0:X2}{1:X2}{2:X4}' -f $version.Major,$version.Minor,$version.Build
Assert-True ($properties -contains "ProductCode|{0FB39F8D-2AA7-4A33-A54F-87BA$identity}") "Product identity must be stable for each version."
Assert-True (-not ($properties -match '^(ALLUSERS|INSTALL_SERVICE|SERVICE_AUTOSTART|ADD_TO_PATH|TRAY_STARTUP)\|')) "Unexpected machine scope or legacy options."

$tables = @(Get-MsiRows $database 'SELECT Name FROM _Tables')
foreach ($forbidden in 'ServiceInstall','ServiceControl','Environment','CustomAction','RemoveRegistry','MoveFiles') {
    Assert-True ($tables -notcontains $forbidden) "Unexpected table $forbidden."
}
$directories = @(Get-MsiRows $database 'SELECT Directory, Directory_Parent, DefaultDir FROM Directory')
foreach ($row in 'LocalAppDataFolder|TARGETDIR|LocalApp','UserPrograms|LocalAppDataFolder|Programs','INSTALLFOLDER|UserPrograms|FFinder','BinFolder|INSTALLFOLDER|bin','DocsFolder|INSTALLFOLDER|docs') {
    Assert-True ($directories -contains $row) "Missing per-user directory $row."
}
$registry = @(Get-MsiRows $database 'SELECT Root, `Key`, Name, Component_ FROM Registry')
$components = @(Get-MsiRows $database 'SELECT Component, Directory_ FROM Component')
$legacy = $AllowLegacyStartup -and $components.Count -eq 4
if ($legacy) {
    Assert-True ($registry.Count -eq 4) "Unexpected legacy registry writes."
} else {
    Assert-True ($registry.Count -eq 6 -and $components.Count -eq 5) "Unexpected components or registry writes."
    Assert-True ($components -contains 'ExplorerCommand|BinFolder') "Unexpected Explorer component location."
}
foreach ($name in 'Application','Documents','Notices') {
    Assert-True ($registry -contains "1|Software\FFinder\Installer|$name|$name") "Missing HKCU installer marker."
}
foreach ($component in 'Application|BinFolder','Documents|DocsFolder','Notices|INSTALLFOLDER','InstalledLogin|BinFolder') {
    Assert-True ($components -contains $component) "Unexpected installation target for $component."
}
# Startup must be separately selectable and absent at the default install level.
Assert-True ($properties -contains 'INSTALLLEVEL|1') "Default startup must be off."
$features = @(Get-MsiRows $database 'SELECT Feature, Level, Attributes FROM Feature')
$featureCount = if ($legacy) { 2 } else { 3 }
Assert-True ($features.Count -eq $featureCount -and $features -contains 'Main|1|0' -and $features -contains 'LoginStartup|2|8') "Startup must be optional and non-advertised."
$links = @(Get-MsiRows $database 'SELECT Feature_, Component_ FROM FeatureComponents')
Assert-True ($links.Count -eq $components.Count -and $links -contains 'LoginStartup|InstalledLogin' -and $links -notcontains 'Main|InstalledLogin') "Only the startup feature may own login."
foreach ($name in 'Application','Documents','Notices') {
    Assert-True ($links -contains "Main|$name") "Main must own $name."
}
$values = @(Get-MsiRows $database 'SELECT Root, `Key`, Name, Value, Component_ FROM Registry')
Assert-True ($values -contains '1|Software\FFinder\Installer|Application|[#ffinder.exe]|Application') "Startup ownership needs the installed path."
$login = '1|Software\Microsoft\Windows\CurrentVersion\Run|FFinderInstalledTray|"[#ffinder.exe]" tray'
$validLogin = $values -contains "$login --login|InstalledLogin"
if ($AllowLegacyStartup -and $values -contains "$login|InstalledLogin") { $validLogin = $true }
Assert-True $validLogin "Missing isolated installed sign-in value."
if (-not $legacy) {
    Assert-True ($features -contains 'ExplorerSearch|2|8' -and $links -contains 'ExplorerSearch|ExplorerCommand') "Explorer must be optional."
    $verb = '1|Software\Classes\Directory\shell\FFinderInstalled'
    Assert-True ($values -contains ($verb + '||Search with FFinder|ExplorerCommand')) "Unexpected Explorer label."
    Assert-True ($values -contains ($verb + '\command||"[#ffinder.exe]" search-here "%1"|ExplorerCommand')) "Explorer must quote the folder."
}
$ids = @(Get-MsiRows $database 'SELECT Component, ComponentId FROM Component')
Assert-True ($ids -contains 'Application|{EB7BC762-6C12-4B50-8FB0-C305C0C2D081}') "Installed startup requires the stable application component GUID."
$files = @(Get-MsiRows $database 'SELECT `File`, Component_, FileName FROM `File`')
Assert-True ($files -contains 'ffinder.exe|Application|ffinder.exe') "Missing unified executable."
Assert-True (@($files -match '\|Application\|.*\.dll$').Count -eq 6) "Expected six runtime DLLs."
$shortcuts = @(Get-MsiRows $database 'SELECT Directory_, Target, Arguments, WkDir FROM Shortcut')
Assert-True ($shortcuts.Count -eq 1 -and $shortcuts[0] -eq 'ProgramMenuFolder|[#ffinder.exe]||BinFolder') "The Start menu must open the interactive app."

$cleanup = @(Get-MsiRows $database 'SELECT FileName, DirProperty, InstallMode FROM RemoveFile')
Assert-True ($cleanup.Count -eq 3) "Unexpected uninstall cleanup."
foreach ($dir in 'INSTALLFOLDER','BinFolder','DocsFolder') {
    Assert-True ($cleanup -contains "|$dir|2") "Only empty installation directories may be removed."
}
$upgrade = @(Get-MsiRows $database 'SELECT UpgradeCode, VersionMin, VersionMax, Attributes, ActionProperty FROM Upgrade')
Assert-True ($upgrade -contains "$family||$ExpectedVersion|1|WIX_UPGRADE_DETECTED") "Upgrade must select strictly older builds."
Assert-True ($upgrade -contains "$family|$ExpectedVersion||2|WIX_DOWNGRADE_DETECTED") "Newer products must only be detected."
$conditions = @(Get-MsiRows $database 'SELECT `Condition` FROM LaunchCondition')
Assert-True ($conditions -contains 'NOT WIX_DOWNGRADE_DETECTED') "Missing downgrade block."
$sequence = @{}
foreach ($row in Get-MsiRows $database 'SELECT Action, Sequence FROM InstallExecuteSequence') {
    $action,$number = $row -split '\|'
    $sequence[$action] = [int]$number
}
Assert-True ($sequence.FindRelatedProducts -gt 0 -and $sequence.FindRelatedProducts -lt $sequence.LaunchConditions) "Detect versions before checking downgrade."
Assert-True ($sequence.InstallInitialize -gt 0 -and $sequence.InstallInitialize -lt $sequence.RemoveExistingProducts -and $sequence.RemoveExistingProducts -lt $sequence.InstallFiles) "Upgrade removal must happen inside the transaction."

Assert-True ($sequence.MigrateFeatureStates -gt $sequence.CostFinalize -and $sequence.MigrateFeatureStates -lt $sequence.InstallValidate) "Upgrade must migrate the startup choice."
Assert-True ($sequence.RemoveRegistryValues -gt $sequence.InstallInitialize -and $sequence.WriteRegistryValues -gt $sequence.RemoveRegistryValues) "Startup cleanup and registration must be transactional."
Write-Host "msi database validation passed"
exit 0
