# GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

# Produce matching Windows x64 and source ZIPs and their SHA-256 checksums.
param([string]$OutputDirectory)

$ErrorActionPreference = 'Stop'
$originalFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
try {
    if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-msvc') {
        throw 'Use the 64-bit Windows MSVC Rust toolchain to build this package.'
    }
    $project = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not read Cargo metadata.' }
    $version = $project.packages[0].version
    $sysroot = rustc --print sysroot
    if ($LASTEXITCODE) { throw 'Could not locate the Rust toolchain.' }
    $rustNotices = Join-Path $sysroot 'share\doc\rust\COPYRIGHT-library.html'
    if (!(Test-Path -LiteralPath $rustNotices -PathType Leaf)) {
        throw 'Missing Rust standard library notices. Install rust-docs for this toolchain before packaging.'
    }
    # Apply path remapping to dependencies too. Their panic messages can embed
    # absolute paths from the builder's Cargo cache. Preserve spaces in paths.
    $flags = @(
        "--remap-path-prefix=$env:USERPROFILE=/home"
        "--remap-path-prefix=$($project.workspace_root)=/cDuck"
    )
    if ($originalFlags) { $flags = @($originalFlags) + $flags }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo rustc --release --locked --bin cDuck -- -C target-feature=+crt-static -C strip=symbols
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    $exe = Join-Path $project.target_directory 'release\cDuck.exe'
    if ((Get-Item -LiteralPath $exe).VersionInfo.ProductVersion -ne $version) {
        throw 'The executable does not match the package version.'
    }
    $bytes = [IO.File]::ReadAllBytes($exe)
    # UTF-16 resources can start at either byte alignment.
    foreach ($text in @(
        [Text.Encoding]::UTF8.GetString($bytes)
        [Text.Encoding]::Unicode.GetString($bytes)
        [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1)
    )) {
        $binary = $text.Replace('/', '\')
        foreach ($path in @($env:USERPROFILE, $project.workspace_root, ':\Users\')) {
            if ($path -and $binary.IndexOf($path, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                throw 'A local build path remains in the release executable.'
            }
        }
    }
    $notices = Join-Path $project.target_directory 'ThirdPartyNotices.txt'
    & (Join-Path $PSScriptRoot 'notices.ps1') -Destination $notices -Check
    if (!$OutputDirectory) { $OutputDirectory = $project.target_directory }
    $out = [IO.Directory]::CreateDirectory($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory))
    $source = Join-Path $out.FullName "cDuck-v$version-source.zip"
    $docs = & (Join-Path $PSScriptRoot 'source.ps1') -Destination $source
    $zip = Join-Path $out.FullName "cDuck-v$version-windows-x64.zip"
    $files = $exe, $notices, $rustNotices, 'README.md', 'CHANGELOG.md', 'DEVELOPMENT.md', 'LICENSE', 'WEBVIEW2-EXCEPTION.txt'
    Compress-Archive -LiteralPath $files -DestinationPath $zip -Force
    # Keep README links usable offline without collecting unlisted local files.
    $archive = [IO.Compression.ZipFile]::Open($zip, 'Update')
    try {
        foreach ($name in $docs) {
            $path = Join-Path $project.workspace_root $name
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $path, $name, 'Optimal')
        }
    } finally { $archive.Dispose() }
    $checksums = Join-Path $out.FullName "cDuck-v$version-SHA256SUMS.txt"
    $lines = foreach ($file in $zip, $source) {
        $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $([IO.Path]::GetFileName($file))"
    }
    [IO.File]::WriteAllText($checksums, ($lines -join "`n") + "`n", [Text.Encoding]::ASCII)
    Get-Item -LiteralPath $zip, $source, $checksums
}
finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $originalFlags
    Pop-Location
}
