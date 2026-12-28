# Produce an x64 zip with the Visual C++ runtime linked into the executable.
$ErrorActionPreference = 'Stop'
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-msvc') {
        throw 'Use the 64-bit Windows MSVC Rust toolchain to build this package.'
    }
    $project = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not read Cargo metadata.' }
    $version = $project.packages[0].version
    cargo rustc --release --locked --bin cDuck -- -C target-feature=+crt-static
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    $exe = Join-Path $project.target_directory 'release\cDuck.exe'
    if ((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -ne $version) {
        throw 'The executable does not match the package version.'
    }
    $zip = Join-Path $project.target_directory "cDuck-v$version-windows-x64.zip"
    Compress-Archive -LiteralPath $exe, 'README.md' -DestinationPath $zip -Force
    Get-Item -LiteralPath $zip
}
finally {
    Pop-Location
}
