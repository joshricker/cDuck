# GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

# Run after building the locked Windows dependencies. No registry access is needed.
param(
    [string]$Destination = (Join-Path $PSScriptRoot '..\target\ThirdPartyNotices.txt'),
    [switch]$Check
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

# The MSVC build links Microsoft's native loader in addition to the MIT bindings.
# Check the actual library, since a bindings update can change the SDK version.
$sdkVersion = '1.0.3800.47'
$loaderHash = '89C6B872783B8F6C3CEDBFF618ADB42082D455C615453AE10CFC753F1E8F25D8'
$bindings = @($packages | Where-Object name -eq 'webview2-com-sys')
if ($bindings.Count -ne 1) { throw 'Review WebView2 dependencies before packaging.' }
$loader = Join-Path (Split-Path -Parent $bindings[0].manifest_path) 'x64\WebView2LoaderStatic.lib'
if ((Get-FileHash -LiteralPath $loader -Algorithm SHA256).Hash -ne $loaderHash) {
    throw 'WebView2 Loader changed. Verify the SDK version, license and notices before packaging.'
}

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
    "Microsoft WebView2 SDK $sdkVersion | x64 WebView2LoaderStatic.lib"
    "https://www.nuget.org/packages/Microsoft.Web.WebView2/$sdkVersion"
    foreach ($name in 'WebView2-SDK-LICENSE.txt', 'WebView2-SDK-NOTICE.txt') {
        $notice = [IO.File]::ReadAllText((Join-Path $PSScriptRoot $name))
        if ([string]::IsNullOrWhiteSpace($notice)) { throw "Empty Microsoft notice in $name." }
        ''
        $notice.Replace("`r`n", "`n").TrimEnd()
    }
    ''
)
$text = ($lines -join "`n") -replace '(?m)[ \t]+$', ''
if ($Check) {
    $embedded = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'ThirdPartyNotices.txt')).Replace("`r`n", "`n")
    if ($embedded -cne $text) {
        throw 'Refresh embedded notices with ./tools/notices.ps1 -Destination tools/ThirdPartyNotices.txt and rebuild.'
    }
}
$path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
[IO.File]::WriteAllText($path, $text, [Text.UTF8Encoding]::new($false))
