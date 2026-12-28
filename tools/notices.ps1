# Run after building the locked Windows dependencies. No registry access is needed.
param(
    [string]$Destination = (Join-Path $PSScriptRoot '..\target\ThirdPartyNotices.txt')
)

$ErrorActionPreference = 'Stop'
$manifest = Join-Path $PSScriptRoot '..\Cargo.toml'
$metadata = cargo metadata --locked --offline --format-version 1 --manifest-path $manifest --filter-platform x86_64-pc-windows-msvc
if ($LASTEXITCODE) { throw 'Cannot enumerate locked dependencies. Build cDuck first.' }
$graph = $metadata | ConvertFrom-Json

# Walk only normal dependency edges, excluding build tools and development crates.
$nodes = @{}
foreach ($node in $graph.resolve.nodes) { $nodes[$node.id] = $node }
$seen = @{}
function Add-NormalDependencies([string]$id) {
    if ($seen[$id]) { return }
    $seen[$id] = $true
    foreach ($dep in $nodes[$id].deps) {
        if ($null -in $dep.dep_kinds.kind) { Add-NormalDependencies $dep.pkg }
    }
}
Add-NormalDependencies $graph.resolve.root
$packages = $graph.packages | Where-Object {
    $seen[$_.id] -and $_.id -ne $graph.resolve.root
} | Sort-Object name, version -Culture 'en-US'
if (!$packages) { throw 'No Windows dependencies found.' }

# Number identical texts once, preserving each package's own copyright notices.
$texts = [Collections.Generic.List[string]]::new()
$index = [Collections.Generic.Dictionary[string,int]]::new([StringComparer]::Ordinal)
$inventory = foreach ($package in $packages) {
    $dir = Split-Path -Parent $package.manifest_path
    $files = Get-ChildItem -LiteralPath $dir -File | Where-Object {
        $_.Name -match '^(LICEN[SC]E|COPYING|COPYRIGHT|NOTICE|PATENTS|UNLICENSE|ATTRIBUTION)([._-]|$)'
    } | Sort-Object Name -Culture 'en-US'
    # webview2-rs declares MIT in each crate but keeps the text at the workspace root.
    if (!$files -and $package.repository -eq 'https://github.com/wravery/webview2-rs') {
        $files = Get-Item -LiteralPath (Join-Path $PSScriptRoot 'webview2-rs-LICENSE')
    }
    if (!$files) { throw "Missing license text for $($package.name) $($package.version)." }
    $refs = foreach ($file in $files) {
        $text = [IO.File]::ReadAllText($file.FullName).Replace("`r`n", "`n").TrimEnd()
        if (!$text) { throw "Empty notice in $($package.name) $($file.Name)." }
        if (!$index.ContainsKey($text)) {
            $texts.Add($text)
            $index.Add($text, $texts.Count)
        }
        "$($file.Name) [$($index[$text])]"
    }
    "$($package.name) $($package.version) | $($package.license) | $($refs -join ', ')"
}

$lines = @(
    'cDuck third-party notices'
    ''
    'Windows x64 Cargo dependencies | declared license | notice references'
    $inventory
    for ($i = 0; $i -lt $texts.Count; $i++) {
        ''
        "[$($i + 1)] ------------------------------------------------------------------------"
        $texts[$i]
    }
    ''
)
$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
[IO.File]::WriteAllText($path, ($lines -join "`n"), [Text.UTF8Encoding]::new($false))
