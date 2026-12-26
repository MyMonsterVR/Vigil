$ErrorActionPreference = 'Stop'
$env:CARGO_BUILD_JOBS = if ($env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS } else { '6' }
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $HOME '.rustup' }
$before = $env:CARGO_ENCODED_RUSTFLAGS
# Keeps the builder's user name and folders out of the finished programs.
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$cargoHome=cargo"
    "--remap-path-prefix=$rustupHome=rustup"
    "--remap-path-prefix=$PSScriptRoot=vigil"
) -join [char]0x1f
Push-Location $PSScriptRoot
try {
    cargo build --release -p vigil-helper -p vigil-launcher
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    Set-Location apps/vigil-app
    npx tauri build
    exit $LASTEXITCODE
}
finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $before
    Pop-Location
}
