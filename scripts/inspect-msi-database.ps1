<#
.SYNOPSIS
    Validates the FFinder MSI database rows via the WindowsInstaller COM API.

    Run as a child process by scripts/test-release-packaging.ps1: exiting the
    process releases every COM handle, so the .msi file is left unlocked for
    cleanup. Exits 0 when all assertions pass, non-zero otherwise.
#>
param(
    [Parameter(Mandatory = $true)][string]$MsiPath,
    [Parameter(Mandatory = $true)][string]$ExpectedVersion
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
Assert-True ($properties -contains "INSTALL_SERVICE|1") "INSTALL_SERVICE must default to 1."
Assert-True ($properties -contains "SERVICE_AUTOSTART|1") "SERVICE_AUTOSTART must default to 1."
Assert-True ($properties -contains "TRAY_STARTUP|1") "TRAY_STARTUP must default to 1."
Assert-True ($properties -contains "ADD_TO_PATH|0") "ADD_TO_PATH must default to 0."
Assert-True ($properties -contains "STARTMENU_SHORTCUT|1") "STARTMENU_SHORTCUT must default to 1."

$services = @(Get-MsiRows -Database $database -Sql "SELECT Name, StartType, Arguments FROM ServiceInstall")
Assert-True ($services -contains "FFinderService|2|service --windows-service") "Must install an auto-start FFinderService (StartType 2)."
Assert-True ($services -contains "FFinderService|3|service --windows-service") "Must offer a demand-start FFinderService (StartType 3)."

$runKey = @(Get-MsiRows -Database $database -Sql "SELECT Root, Name FROM Registry WHERE Name = 'FFinderTray'")
Assert-True ($runKey.Count -ge 1) "Must register the tray in a Run key."
Assert-True ($runKey[0].StartsWith("1|")) "The tray Run value must be under HKCU (root 1)."

$environment = @(Get-MsiRows -Database $database -Sql "SELECT Name, Value FROM Environment")
Assert-True (($environment | Where-Object { $_ -match "PATH" }).Count -ge 1) "Must expose a PATH environment entry."

$shortcuts = @(Get-MsiRows -Database $database -Sql "SELECT Name, Arguments FROM Shortcut")
Assert-True ($shortcuts -contains "FFinder|tray") "Must create a Start-menu shortcut launching the tray."

$upgrade = @(Get-MsiRows -Database $database -Sql "SELECT UpgradeCode FROM Upgrade")
Assert-True ($upgrade.Count -ge 1) "Must define a major-upgrade UpgradeCode."

Write-Host "msi database validation passed"
exit 0
