#requires -Version 7
# Run from the repository. Build with no absolute developer paths in the release binary.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..").ProviderPath
$oldFlags=$env:CARGO_ENCODED_RUSTFLAGS
Push-Location $root
try {
    $target='x86_64-pc-windows-msvc'
    $cargoHome=if($env:CARGO_HOME){$env:CARGO_HOME}else{Join-Path $HOME '.cargo'}
    $env:CARGO_ENCODED_RUSTFLAGS=@(
        '-C','target-feature=+crt-static',
        '-C','link-arg=/PDBALTPATH:%_PDB%',
        "--remap-path-prefix=$cargoHome=/cargo",
        "--remap-path-prefix=$root=/source",
        "--remap-path-prefix=$HOME=/home"
    ) -join [char]31
    cargo build --locked --release --target $target
    if ($LASTEXITCODE) { throw 'Release build failed' }
    $targetDir=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{'target'}
    $binary=Join-Path $targetDir "$target\release\traceleaf.exe"
    $bytes=[IO.File]::ReadAllBytes((Resolve-Path $binary).Path)
    foreach ($enc in @([Text.Encoding]::UTF8,[Text.Encoding]::Unicode)){
        $text=$enc.GetString($bytes)
        foreach ($path in @($HOME,$root,$cargoHome)){
            if ($path -and $text.Contains($path,[StringComparison]::OrdinalIgnoreCase)){
                throw 'Build path embedded in executable. Do not publish.'
            }
        }
    }
    $null=New-Item -ItemType Directory -Force -Path dist
    Copy-Item -LiteralPath $binary -Destination 'dist\traceleaf.exe'
    Copy-Item -LiteralPath 'THIRD-PARTY-NOTICES.md' -Destination 'dist\THIRD-PARTY-NOTICES.md'
    $hash=(Get-FileHash -LiteralPath 'dist\traceleaf.exe' -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  traceleaf.exe" | Set-Content -LiteralPath 'dist\SHA256SUMS.txt' -Encoding ascii
    Write-Output "dist\traceleaf.exe  $($bytes.Length) bytes  $hash"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS=$oldFlags
    Pop-Location
}
