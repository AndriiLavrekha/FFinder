[CmdletBinding()]
param(
    [string] $TargetDir = "target/stable-msvc"
)

$ErrorActionPreference = "Stop"

$rustc = (& rustup which rustc).Trim()
$rustdoc = (& rustup which rustdoc).Trim()

if (-not $rustc) {
    throw "rustup did not return a rustc path."
}

if (-not $rustdoc) {
    throw "rustup did not return a rustdoc path."
}

$env:RUSTC = $rustc
$env:RUSTDOC = $rustdoc
$env:CARGO_TARGET_DIR = $TargetDir

function Invoke-Checked {
    param(
        [Parameter(Mandatory = $true)]
        [scriptblock] $Command
    )

    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "Command failed with exit code $LASTEXITCODE."
    }
}

Write-Host "Using RUSTC=$env:RUSTC"
Write-Host "Using RUSTDOC=$env:RUSTDOC"
Write-Host "Using CARGO_TARGET_DIR=$env:CARGO_TARGET_DIR"

Invoke-Checked { rustup run stable cargo fmt --all -- --check }
Invoke-Checked { rustup run stable cargo clippy --workspace --all-targets -- -D warnings }
Invoke-Checked { rustup run stable cargo clippy -p ffinder-ipc --all-targets --features test-dispatch-barrier -- -D warnings }
Invoke-Checked { rustup run stable cargo test --workspace }
Invoke-Checked { rustup run stable cargo test -p ffinder-ipc --features test-dispatch-barrier --test named_pipe_transport }
