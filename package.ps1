[CmdletBinding()]
param([switch]$Offline)

$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-msvc'
$projectRoot = (Resolve-Path -LiteralPath $PSScriptRoot).ProviderPath
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS

Push-Location -LiteralPath $projectRoot
try {
    $offlineArgs = @()
    if ($Offline) { $offlineArgs += '--offline' }
    $metadataJson = cargo metadata --no-deps --format-version 1 --locked @offlineArgs
    if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed.' }
    $metadata = $metadataJson | ConvertFrom-Json
    $package = $metadata.packages[0]
    $rustRoot = rustc --print sysroot
    if ($LASTEXITCODE -ne 0) { throw 'Rust toolchain lookup failed.' }

    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else {
        Join-Path ([Environment]::GetFolderPath('UserProfile')) '.cargo'
    }
    if (-not [System.IO.Path]::IsPathRooted($cargoHome)) {
        $cargoHome = Join-Path $projectRoot $cargoHome
    }
    $cargoHome = [System.IO.Path]::GetFullPath($cargoHome)
    $flags = @(
        '-C', 'target-feature=+crt-static'
        '--remap-path-prefix', "$projectRoot=/image-compressor"
        '--remap-path-prefix', "$cargoHome=/cargo"
    )
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31

    cargo build --release --locked --target $target @offlineArgs
    if ($LASTEXITCODE -ne 0) { throw 'Windows release build failed.' }

    $binary = Join-Path $metadata.target_directory "$target/release/$($package.name).exe"
    $dist = Join-Path $projectRoot 'dist'
    $assetName = "$($package.name)-v$($package.version)-windows-x64.zip"
    $asset = Join-Path $dist $assetName
    $files = @(
        $binary
        (Join-Path $projectRoot 'LICENSE')
        (Join-Path $projectRoot 'THIRD_PARTY_NOTICES.md')
        (Join-Path $rustRoot 'share/doc/rust/COPYRIGHT-library.html')
    )

    New-Item -ItemType Directory -Path $dist -Force | Out-Null
    Compress-Archive -LiteralPath $files -DestinationPath $asset -CompressionLevel Optimal -Force
    $hash = (Get-FileHash -LiteralPath $asset -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content -LiteralPath "$asset.sha256" -Value "$hash  $assetName" -Encoding ascii
    Get-Item -LiteralPath $asset, "$asset.sha256"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    Pop-Location
}
