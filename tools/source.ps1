# GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

# Called from package.ps1 in the project root after compiling the Windows build.
param([Parameter(Mandatory)][string]$Destination)

$ErrorActionPreference = 'Stop'
$files = cargo package --list --locked --offline --allow-dirty
if ($LASTEXITCODE) { throw 'Cannot list the project source files.' }
$metadata = cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc
if ($LASTEXITCODE) { throw 'Cannot list Windows dependencies.' }
$graph = $metadata | ConvertFrom-Json

# Cargo lists two synthetic files. Use the original on-disk manifest and
# working files, including any local changes compiled into the executable.
$entries = [ordered]@{}
foreach ($name in $files) {
    if ($name -in '.cargo_vcs_info.json', 'Cargo.toml.orig') { continue }
    $entries[$name.Replace('\', '/')] = Join-Path $graph.workspace_root $name
}

# Keep original .crate source archives intact, including their own notices.
# Only include the locked Windows build graph, not other cached projects.
$lock = Get-Content -LiteralPath 'Cargo.lock' -Raw
foreach ($pkg in $graph.packages) {
    if ($pkg.id -eq $graph.resolve.root) { continue }
    if ($pkg.source -ne 'registry+https://github.com/rust-lang/crates.io-index') {
        throw "Review source packaging for $($pkg.name) from $($pkg.source)."
    }
    $registry = (Get-Item -LiteralPath $pkg.manifest_path).Directory.Parent
    $file = "$($pkg.name)-$($pkg.version).crate"
    $path = Join-Path $registry.Parent.Parent.FullName 'cache' $registry.Name $file
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    $name = [regex]::Escape($pkg.name)
    $version = [regex]::Escape($pkg.version)
    if ($lock -cnotmatch ('name = "' + $name + '"\s+version = "' + $version + '"\s+source = "[^"]+"\s+checksum = "' + $hash + '"')) {
        throw "Source archive does not match Cargo.lock for $file."
    }
    $entries["crates/$file"] = $path
}

$stream = [IO.File]::Create($Destination)
try {
    $archive = [IO.Compression.ZipArchive]::new($stream, 'Create')
    try {
        foreach ($name in $entries.Keys) {
            $level = if ($name.StartsWith('crates/')) { 'NoCompression' } else { 'Optimal' }
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $entries[$name], $name, $level)
        }
    } finally { $archive.Dispose() }
} finally { $stream.Dispose() }

# Return only the documentation paths on Cargo's allowlist to the Windows packager.
$entries.Keys -like 'docs/*'
