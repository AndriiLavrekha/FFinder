# Installs the latest FFinder release for the current Windows user:
#   irm https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/scripts/install.ps1 | iex
# Keep this file ASCII and free of `exit`, which would close the caller's window.

function Install-FFinder {
    $ErrorActionPreference = "Stop"
    $ProgressPreference = "SilentlyContinue"  # The progress bar slows Windows PowerShell downloads.
    $releases = "https://github.com/AndriiLavrekha/FFinder/releases"
    $program = Join-Path $env:LOCALAPPDATA "Programs\FFinder\bin\ffinder.exe"

    if ($env:OS -ne "Windows_NT" -or -not [Environment]::Is64BitOperatingSystem) {
        throw "FFinder needs 64-bit Windows."
    }
    # Older Windows 10 versions do not offer TLS 1.2 by default.
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    # Processes of other Windows users have no readable path and are left alone.
    $running = @(Get-Process -Name ffinder -ErrorAction SilentlyContinue | Where-Object { $_.Path })
    $portable = @($running | Where-Object { $_.Path -ne $program })
    if ($portable) {
        throw "Another copy of FFinder is running from $($portable[0].Path). Right-click its icon near the clock, choose Exit FFinder, then try again."
    }

    $folder = Join-Path ([IO.Path]::GetTempPath()) ("ffinder-install-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $folder | Out-Null

    $sums = Join-Path $folder "SHA256SUMS.txt"
    Invoke-WebRequest -UseBasicParsing -Uri "$releases/latest/download/SHA256SUMS.txt" -OutFile $sums
    $pattern = '^([0-9a-f]{64})  (FFinder-(\d+\.\d+\.\d+)-windows-x64\.msi)$'
    $entry = @(Get-Content -LiteralPath $sums | Where-Object { $_ -match $pattern })
    if ($entry.Count -ne 1) { throw "The latest release has no installer." }
    $null = $entry[0] -match $pattern
    $hash, $name, $version = $Matches[1], $Matches[2], $Matches[3]

    $code = 0
    $installed = Get-Item -LiteralPath $program -ErrorAction SilentlyContinue
    if ($installed -and $installed.VersionInfo.ProductVersion.Trim() -eq $version) {
        # Windows Installer can refuse to install the same version from a renamed package.
        & $program admin startup enable
        if ($LASTEXITCODE -ne 0) { throw "FFinder $version is installed, but its start at sign-in could not be turned on." }
    } else {
        Write-Host "Downloading FFinder $version..."
        $package = Join-Path $folder $name
        Invoke-WebRequest -UseBasicParsing -Uri "$releases/download/v$version/$name" -OutFile $package
        if ((Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash -ne $hash) {
            Remove-Item -LiteralPath $folder -Recurse -Force
            throw "The download does not match its checksum. Nothing was installed."
        }

        Write-Host "Installing for $env:USERNAME..."
        if ($running) {
            $running | Stop-Process -Force -ErrorAction SilentlyContinue
            $running | Wait-Process -Timeout 30 -ErrorAction SilentlyContinue
        }
        # ADDLOCAL=ALL includes the optional start at sign-in.
        $log = Join-Path $folder "install.log"
        $installer = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -Wait -PassThru `
            -ArgumentList "/i `"$package`" /qn /norestart ADDLOCAL=ALL /L*v `"$log`""
        $code = $installer.ExitCode
        # 3010 and 1641: installed, Windows wants a restart.
        if ($code -notin 0, 3010, 1641) {
            if ($running) { Start-Process -FilePath "$env:SystemRoot\explorer.exe" -ArgumentList "`"$program`"" }
            throw "Windows Installer stopped with code $code. Details: $log"
        }
    }
    Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue

    # Explorer starts it without administrator rights, even from an elevated window.
    Start-Process -FilePath "$env:SystemRoot\explorer.exe" -ArgumentList "`"$program`""
    Write-Host "FFinder $version is installed. It runs in the background and starts when you sign in."
    Write-Host "On first use, choose your drives in the FFinder window and select Start indexing."
    if ($code -ne 0) { Write-Host "Restart Windows to finish the installation." }
}

# Last line, so that a partly downloaded script does nothing.
Install-FFinder
