# Packs the application for Windows: a setup, an MSI package, and an archive with
# nothing but the program.
#
#   packaging\windows\build.ps1 <version> <output folder> <program>
#
# Needs Inno Setup 6, WiX 3.14, Python and Cargo. Windows computers on GitHub have them.
param(
    [Parameter(Mandatory)][string] $Version,
    [Parameter(Mandatory)][string] $Output,
    [Parameter(Mandatory)][string] $Program
)
$ErrorActionPreference = 'Stop'

function Invoke-Tool([string] $Tool, [string[]] $Arguments) {
    & $Tool @Arguments
    if ($LASTEXITCODE) { throw "$Tool has failed" }
}

$root = Resolve-Path "$PSScriptRoot\..\.."
# For everybody, or only for the current user.
$inno = "${env:ProgramFiles(x86)}", "$env:LOCALAPPDATA\Programs" |
    ForEach-Object { "$_\Inno Setup 6\ISCC.exe" } | Where-Object { Test-Path $_ } | Select-Object -First 1
# Ends with a backslash where its installer has set it.
$wix = if ($env:WIX) { "$($env:WIX.TrimEnd('\'))\bin" } else { "${env:ProgramFiles(x86)}\WiX Toolset v3.14\bin" }
New-Item -ItemType Directory -Force $Output | Out-Null
$Output = Resolve-Path $Output
$Program = Resolve-Path $Program
$stage = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) (New-Guid))

try {
    Copy-Item $Program "$stage\lanlah.exe"
    # Terminals start this one, because Windows only waits for programs without a window.
    $small = 'opt-level=z', 'lto=fat', 'codegen-units=1', 'panic=abort', 'strip=symbols', 'target-feature=+crt-static'
    Invoke-Tool rustc (@('--edition', '2024') + ($small | ForEach-Object { '-C', $_ }) + @('-o', "$stage\lanlah.com", "$PSScriptRoot\console.rs"))
    Remove-Item "$stage\lanlah.pdb" -ErrorAction Ignore
    Copy-Item "$root\LICENSE" $stage
    Invoke-Tool python "$root\packaging\licenses.py", "$stage\THIRD-PARTY-LICENSES.txt", 'x86_64-pc-windows-msvc'
    Compress-Archive "$stage\*" "$Output\LANlah-$Version-windows-x64-portable.zip" -Force

    Invoke-Tool $inno '/Qp', "/DVersion=$Version", "/DSource=$stage", "/DOutput=$Output", "$PSScriptRoot\lanlah.iss"

    # Packages only know numbers: 1.2.3-rc.1 becomes 1.2.3.
    $number = $Version -replace '-.*'
    $bytes = (Get-ChildItem $stage | Measure-Object Length -Sum).Sum
    $sizes = "-dKilobytes=$([Math]::Ceiling($bytes / 1KB))", "-dMegabytes=$([Math]::Ceiling($bytes / 1MB))"
    Invoke-Tool python "$PSScriptRoot\wizard.py", "$stage\wizard.wxs"
    Push-Location $PSScriptRoot
    try {
        Invoke-Tool "$wix\candle.exe" (@('-nologo', '-arch', 'x64', '-ext', 'WixFirewallExtension', "-dVersion=$number", "-dProgram=$Program", "-dSource=$stage") + $sizes + @('-out', "$stage\", 'lanlah.wxs', "$stage\wizard.wxs"))
        Invoke-Tool "$wix\light.exe" '-nologo', '-wx', '-spdb', '-ext', 'WixFirewallExtension', '-out', "$Output\LANlah-$Version-windows-x64.msi", "$stage\lanlah.wixobj", "$stage\wizard.wixobj"
    } finally {
        Pop-Location
    }
} finally {
    Remove-Item -Recurse -Force $stage
}
Get-ChildItem $Output | ForEach-Object { '{0,12:N0}  {1}' -f $_.Length, $_.Name }
