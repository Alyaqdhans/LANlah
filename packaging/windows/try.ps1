# Installs, updates, starts and removes the packages for Windows.
#
#   packaging\windows\try.ps1 <version> <folder with the packages> <program>
#
# Only for computers that can be thrown away: it needs the rights of an administrator
# and removes LANlah if it was there before.
param(
    [Parameter(Mandatory)][string] $Version,
    [Parameter(Mandatory)][string] $Packages,
    [Parameter(Mandatory)][string] $Program
)
$ErrorActionPreference = 'Stop'

function Assert-That([bool] $Condition, [string] $Problem) {
    if (-not $Condition) { throw $Problem }
}

# Runs an installer and returns the code it ends with.
function Invoke-Installer([string] $File, [string] $Arguments) {
    (Start-Process -Wait -PassThru $File $Arguments).ExitCode
}

function Invoke-Msi([string] $Action, [string] $File) {
    $log = Join-Path ([IO.Path]::GetTempPath()) 'lanlah-msi.txt'
    $code = Invoke-Installer msiexec "/$Action `"$File`" /qn /norestart /l*v `"$log`""
    # The reason of a failure is above the first line with "value 3".
    if ($code) { Select-String 'value 3\.' $log -Context 12, 0 | Select-Object -First 1 | Out-Host }
    $code
}

# What the list of installed programs says about LANlah.
function Get-Entry {
    'HKLM:', 'HKCU:' | ForEach-Object {
        Get-ItemProperty "$_\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*" -ErrorAction Ignore
    } | Where-Object DisplayName -EQ 'LANlah' | ForEach-Object DisplayVersion
}

function Assert-Installed([string] $Expected, [string] $Folder) {
    $entries = @(Get-Entry)
    Assert-That ("$entries" -eq $Expected) "the list of programs says '$entries' instead of $Expected"
    Assert-That (Test-Path "$Folder\THIRD-PARTY-LICENSES.txt") 'the licenses are missing'
    $said = (& "$Folder\lanlah.exe" --version | Out-String).Trim()
    Assert-That ($said -eq "lanlah $Version") "it says '$said'"
}

$older = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) (New-Guid))
& "$PSScriptRoot\build.ps1" 0.0.1 $older $Program | Out-Null
$setups, $msis = '*-setup.exe', '*.msi' | ForEach-Object { , ($older, $Packages | Get-ChildItem -Filter $_ | ForEach-Object FullName) }

'The MSI package'
$folder = "$env:ProgramFiles\LANlah"
$shortcut = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\LANlah.lnk"
Assert-That ((Invoke-Msi i $msis[0]) -eq 0) 'an older version cannot be installed'
Assert-Installed 0.0.1 $folder
Assert-That ((Invoke-Msi i $msis[1]) -eq 0) 'it cannot be updated'
Assert-Installed ($Version -replace '-.*') $folder
Assert-That (Test-Path $shortcut) 'it is not in the start menu'
$rules = @(Get-NetFirewallRule -DisplayName LANlah -ErrorAction Ignore)
Assert-That ($rules.Count -eq 1 -and $rules[0].Action -eq 'Allow') "there are $($rules.Count) rules in the firewall"
Assert-That ((Invoke-Msi i $msis[0]) -ne 0) 'a newer version was replaced by an older one'
$code = Invoke-Installer $setups[1] '/VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER'
Assert-That ($code -ne 0) 'the setup has installed it a second time'
Assert-Installed ($Version -replace '-.*') $folder
Assert-That ((Invoke-Msi x $msis[1]) -eq 0) 'it cannot be removed'
$left = @(Get-Entry) + @($folder, $shortcut | Where-Object { Test-Path $_ }) + @(Get-NetFirewallRule -DisplayName LANlah -ErrorAction Ignore)
Assert-That (-not $left) "this is still there: $left"

'The setup'
$folder = Join-Path ([IO.Path]::GetTempPath()) 'LANlah'
$quietly = "/VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER /DIR=`"$folder`""
Assert-That ((Invoke-Installer $setups[0] $quietly) -eq 0) 'an older version cannot be installed'
Assert-Installed 0.0.1 $folder
Assert-That ((Invoke-Installer $setups[1] $quietly) -eq 0) 'it cannot be updated'
Assert-Installed $Version $folder
Assert-That ((Invoke-Msi i $msis[1]) -ne 0) 'the MSI package has installed it a second time'
Assert-Installed $Version $folder
Invoke-Installer "$folder\unins000.exe" /VERYSILENT | Out-Null
Assert-That (-not (Test-Path "$folder\lanlah.exe") -and -not (Get-Entry)) 'it is still there'

Remove-Item -Recurse -Force $older
'Everything was installed, updated and removed.'
