# Builds dist\Echo.exe for sharing. Rust puts the folder names of the build PC in an exe; this leaves them out.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }

# The last matching rule wins, so the most specific comes last. This replaces the flags in .cargo\config.toml.
$flags = '-C', 'target-feature=+crt-static',
    "--remap-path-prefix=$env:USERPROFILE=home",
    "--remap-path-prefix=$PSScriptRoot=echo",
    "--remap-path-prefix=$cargoHome=cargo"
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
try { cargo build --release --target-dir target\share } finally { Remove-Item Env:CARGO_ENCODED_RUSTFLAGS }
if ($LASTEXITCODE) { exit $LASTEXITCODE }

$text = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes("$PSScriptRoot\target\share\release\echo.exe"))
foreach ($private in $env:USERPROFILE, $env:USERPROFILE.Replace('\', '/'), $env:COMPUTERNAME) {
    if ($text.IndexOf($private, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "The exe still contains '$private'. Don't share it." }
}
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\share\release\echo.exe dist\Echo.exe -Force
"Ready to share: $PSScriptRoot\dist\Echo.exe"
