[CmdletBinding(SupportsShouldProcess)]
param()

$projectRoot = (Resolve-Path -LiteralPath $PSScriptRoot -ErrorAction Stop).ProviderPath
if (-not (Test-Path -LiteralPath (Join-Path $projectRoot 'Cargo.toml') -PathType Leaf)) {
    throw 'Cargo.toml must be next to this script.'
}

$targetPath = Join-Path $projectRoot 'target'
if (-not (Test-Path -LiteralPath $targetPath)) {
    Write-Output 'No Cargo build artifacts found.'
    return
}

$target = Get-Item -LiteralPath $targetPath -Force -ErrorAction Stop
$resolved = (Resolve-Path -LiteralPath $target.FullName -ErrorAction Stop).ProviderPath
if ($resolved -ne $targetPath -or -not $target.PSIsContainer -or
    ($target.Attributes -band [System.IO.FileAttributes]::ReparsePoint)) {
    throw "Expected an ordinary build folder at $targetPath."
}

if ($PSCmdlet.ShouldProcess($resolved, 'Remove Cargo build artifacts')) {
    $link = Get-ChildItem -LiteralPath $resolved -Recurse -Force -Attributes ReparsePoint -ErrorAction Stop |
        Select-Object -First 1
    if ($link) {
        throw "The build folder contains a link at $($link.FullName)."
    }
    Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction Stop
    Write-Output "Removed $resolved"
}
