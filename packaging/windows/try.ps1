# Installs, updates, starts and removes the packages for Windows, also while LANlah runs.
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
# If something is wrong, whatever still runs would keep the whole step from ending.
trap {
    Get-Process lanlah, lanlah-updater, msiexec -ErrorAction Ignore | Stop-Process -Force -ErrorAction Ignore
    break
}

function Assert-That([bool] $Condition, [string] $Problem) {
    if (-not $Condition) { throw $Problem }
}

# Everybody who has a file open, as far as an installer is concerned: it closes all of them.
Add-Type -Namespace Lanlah -Name Users -UsingNamespace System.Collections.Generic, System.Text -MemberDefinition @'
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
struct Program {
    public int Id; public uint Since; public uint Before;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string Name;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string Service;
    public int Kind; public uint Status; public uint Session; public int CanReturn;
}
[DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)] static extern int RmStartSession(out uint session, int flags, StringBuilder key);
[DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)] static extern int RmRegisterResources(uint session, int count, string[] files, int programs, IntPtr program, int services, IntPtr service);
[DllImport("rstrtmgr.dll")] static extern int RmGetList(uint session, out uint needed, ref uint count, [In, Out] Program[] programs, out uint reasons);
[DllImport("rstrtmgr.dll")] static extern int RmEndSession(uint session);
public static List<string> Of(string[] files) {
    var names = new List<string>();
    uint session, needed, reasons, count = 64;
    if (RmStartSession(out session, 0, new StringBuilder(64)) != 0) return names;
    var programs = new Program[count];
    if (RmRegisterResources(session, files.Length, files, 0, IntPtr.Zero, 0, IntPtr.Zero) == 0 && RmGetList(session, out needed, ref count, programs, out reasons) == 0)
        for (int i = 0; i < count; i++)
            // Nobody can close what is critical, and the desktop comes back by itself.
            if (programs[i].Kind != 1000 && programs[i].Kind != 4)
                try { names.Add(System.Diagnostics.Process.GetProcessById(programs[i].Id).ProcessName); } catch (ArgumentException) { }
    RmEndSession(session);
    return names;
}
'@

# GitHub has a program on its computers that looks into everything that uses the network. If an
# installer begins in that moment, Windows closes this program together with LANlah, and the
# computer is never heard of again. So nothing begins before everybody else is done.
function Wait-Calm([int] $Long = 10) {
    $files = @("$env:ProgramFiles\LANlah", "$env:SystemDrive\My programs\LANlah", (Join-Path ([IO.Path]::GetTempPath()) 'LANlah') |
        ForEach-Object { "$_\lanlah.exe", "$_\lanlah.com" } | Where-Object { Test-Path $_ })
    if (-not $files) { return }
    $own = 'lanlah', 'lanlah-updater', 'msiexec', 'unins000', 'StartMenuExperienceHost'
    for ($tries = $calm = 0; $calm -lt $Long; $tries++) {
        $others = @([Lanlah.Users]::Of($files) | Where-Object { $_ -notin $own })
        $calm = if ($others) { 0 } else { $calm + 1 }
        Assert-That ($tries -lt 400) "$others does not let go of LANlah"
        Start-Sleep -Milliseconds 100
    }
}

# Somebody has had a file open all the same. The installer says so with 3010, and the file goes away
# when the computer starts the next time. This does what Windows does then.
function Complete-Work {
    $session = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager'
    Wait-Calm 30
    foreach ($entry in @((Get-ItemProperty $session).PendingFileRenameOperations) -match 'lanlah') {
        $path = $entry -replace '^[!*\d]*\\\?\?\\'
        "$path was still in use" | Out-Host
        Remove-Item -Recurse -Force $path
        $folder = Split-Path $path
        if ((Test-Path $folder) -and -not (Get-ChildItem $folder)) { Remove-Item $folder }
    }
    Remove-ItemProperty $session PendingFileRenameOperations
}

# Runs an installer and returns the code it ends with. Start-Process could wait as well, but then
# it also waits for everything that the installer has started, such as LANlah.
function Invoke-Installer([string] $File, [string] $Arguments) {
    Wait-Calm 25
    $installer = Start-Process -PassThru $File $Arguments
    $null = $installer.Handle
    Assert-That ($installer.WaitForExit(180000)) "'$File $Arguments' does not come to an end"
    $installer.ExitCode
}

function Invoke-Msi([string] $Action, [string] $File, [string] $More) {
    $log = Join-Path ([IO.Path]::GetTempPath()) 'lanlah-msi.txt'
    $code = Invoke-Installer msiexec "/$Action `"$File`" /qn /norestart /l*v `"$log`" $More"
    if ($code -eq 3010) {
        Complete-Work
        $code = 0
    }
    # The reason of a failure is above the first line with "value 3".
    if ($code) { Select-String 'value 3\.' $log -Context 12, 0 | Select-Object -First 1 | Out-Host }
    $code
}

# What the list of installed programs says about LANlah. Nobody sees those of the system.
function Get-Entry([string] $What = 'DisplayVersion') {
    'HKLM:', 'HKCU:' | ForEach-Object {
        Get-ItemProperty "$_\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*" -ErrorAction Ignore
    } | Where-Object { $_.DisplayName -eq 'LANlah' -and -not $_.SystemComponent } | ForEach-Object $What
}

function Assert-Installed([string] $Expected, [string] $Folder) {
    $entries = @(Get-Entry)
    Assert-That ("$entries" -eq $Expected) "the list of programs says '$entries' instead of $Expected"
    Assert-That (Test-Path "$Folder\THIRD-PARTY-LICENSES.txt") 'the licenses are missing'
    $said = (& "$Folder\lanlah.exe" --version | Out-String).Trim()
    Assert-That ($said -eq "lanlah $Version") "it says '$said'"
}

# Files with plugins and links open this LANlah, and terminals find it.
function Assert-Known([string] $Folder) {
    $kind = (Get-ItemProperty 'Registry::HKEY_CLASSES_ROOT\.lanlah').'(default)'
    Assert-That ($kind -eq 'LANlah.Plugin') "files with plugins are of the kind '$kind'"
    foreach ($name in $kind, 'lanlah') {
        $command = (Get-ItemProperty "Registry::HKEY_CLASSES_ROOT\$name\shell\open\command").'(default)'
        Assert-That ($command -like '"*\LANlah\lanlah.exe" "%1"') "$name is opened with $command"
    }
    $path = Get-WindowsPath
    Assert-That ($path -match '\\LANlah\\?(;|$)') "PATH is $path"
    Assert-That ($path -match 'System32') "the rest of PATH is gone: $path"
    $said = (& "$Folder\lanlah.com" --version | Out-String).Trim()
    Assert-That ($said -eq "lanlah $Version") "a terminal gets to see '$said'"
}

# What new terminals get, for everybody and for the current user.
function Get-WindowsPath {
    'Machine', 'User' | ForEach-Object { [Environment]::GetEnvironmentVariable('Path', $_) } | Join-String -Separator ';'
}

# Opens a plugin like somebody who has found it in a folder.
function Assert-Opening([string] $Folder) {
    $place = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) (New-Guid))
    & "$Folder\lanlah.com" plugin new look "$place\mine" | Out-Null
    & "$Folder\lanlah.com" plugin pack "$place\mine" "$place\my colours.lanlah" --data "$place\data" | Out-Null
    Start-Process "$place\my colours.lanlah"
    for ($seconds = 0; $seconds -lt 30; $seconds++) {
        $found = @(Get-CimInstance Win32_Process -Filter 'Name = "lanlah.exe"' | Where-Object CommandLine -Match 'my colours\.lanlah')
        if ($found) { break }
        Start-Sleep 1
    }
    Assert-That ($found.Count -eq 1) "$($found.Count) of them have opened the plugin"
    Stop-Process -Id $found[0].ProcessId -Force
    Remove-Item -Recurse -Force $place
}

# What LANlah tells Windows about itself.
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$notices = 'HKCU:\Software\Classes\AppUserModelId\Alyaqdhans.LANlah'

# Starts LANlah as somebody has it who has closed its window.
function Start-Lanlah([string] $Folder) {
    $data = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) "my $(New-Guid)")
    "[profile]`nname = `"Rayan`"" | Set-Content "$data\settings.toml"
    # LANlah writes the first one when somebody wants it to start together with the computer, and
    # the second one as soon as there is something to tell.
    $run, $notices | Where-Object { -not (Test-Path $_) } | ForEach-Object { $null = New-Item $_ -Force }
    Set-ItemProperty $run LANlah "`"$Folder\lanlah.exe`" --hidden"
    Set-ItemProperty $notices DisplayName LANlah
    $process = Start-Process -PassThru "$Folder\lanlah.exe" "--hidden --data `"$data`""
    # Without this, nobody learns later how it has ended.
    $null = $process.Handle
    for ($seconds = 0; $seconds -lt 60; $seconds++) {
        $isOpen = (Get-Content "$data\logs\*.log" -ErrorAction Ignore) -match 'everything is open'
        if ($isOpen) { break }
        Start-Sleep 1
    }
    Assert-That ([bool] $isOpen) 'it does not start'
    Start-Sleep 1
    Assert-That (-not $process.HasExited) 'it does not go on without its window'
    $process
}

# Everybody has to hear a goodbye, so nobody may simply switch it off.
function Assert-Ended($Process) {
    Assert-That ($Process.WaitForExit(10000)) 'it still runs'
    Assert-That ($Process.ExitCode -eq 0) "it was ended by force, with $($Process.ExitCode)"
}

# After an update, it goes on as before. Returns the new one.
function Assert-Back($Process) {
    Assert-Ended $Process
    for ($seconds = 0; $seconds -lt 30; $seconds++) {
        $found = @(Get-CimInstance Win32_Process -Filter 'Name = "lanlah.exe"')
        if ($found) { break }
        Start-Sleep 1
    }
    Assert-That ($found.Count -eq 1) "$($found.Count) of them run after the update"
    Assert-That ($found[0].CommandLine -match '--hidden --data "[^"]+\\my [-0-9a-f]+"') "it has come back as $($found[0].CommandLine)"
    $process = Get-Process -Id $found[0].ProcessId
    $null = $process.Handle
    $process
}

# What LANlah keeps for somebody who has used it for a while, where it usually is, and something
# that they have downloaded with it.
$kept = "$env:LOCALAPPDATA\LANlah\data\history.db", "$env:LOCALAPPDATA\LANlah\data\identity.key",
    "$env:LOCALAPPDATA\LANlah\data\files\19b64f1a2c0000\map.png", "$env:APPDATA\LANlah\config\settings.toml"
$download = "$HOME\Downloads\LANlah\film.mkv"

function New-Data {
    $kept + $download | ForEach-Object { $null = New-Item -Force -ItemType File $_ }
}

function Assert-Data([bool] $Stays) {
    $there = @($kept | Where-Object { Test-Path $_ })
    Assert-That (Test-Path $download) 'a download is gone'
    if ($Stays) {
        Assert-That ($there.Count -eq $kept.Count) "only this is still there: $there"
    } else {
        $folders = "$env:LOCALAPPDATA\LANlah", "$env:APPDATA\LANlah" | Where-Object { Test-Path $_ }
        Assert-That (-not $folders) "this is still there: $folders"
    }
}

# What Windows has written down about LANlah by itself. The keys of drivers and of the search
# cannot be changed by anybody else.
function Get-Memory([string] $Folder) {
    foreach ($what in "$Folder\lanlah.", 'Alyaqdhans.LANlah', "$($Folder -replace '\\', '#')#lanlah.") {
        foreach ($line in reg query HKCU /s /f $what) {
            if ($line -match '^HKEY') { $key = $line }
            if ($line -match 'lanlah' -and "$key$line" -notmatch 'AppListBackup|\\Search\\') { "$key $line" }
        }
    }
}

# Nothing waits for the next start of the computer, and Windows has forgotten LANlah. After the
# setup, it can still write down a little by itself.
function Assert-Gone([string] $Folder, [bool] $IsForgotten = $true) {
    $left = @(Get-Entry) + @($Folder, $notices | Where-Object { Test-Path $_ })
    $left += @((Get-ItemProperty $run).PSObject.Properties | Where-Object Name -EQ LANlah | ForEach-Object Value)
    $later = Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager' PendingFileRenameOperations -ErrorAction Ignore
    $left += @($later.PendingFileRenameOperations) -match 'lanlah'
    $left += @('.lanlah', 'lanlah', 'LANlah.Plugin' | Where-Object { Test-Path "Registry::HKEY_CLASSES_ROOT\$_" })
    $left += @('HKLM:\Software\LANlah', 'HKCU:\Software\LANlah' | Where-Object { Test-Path $_ })
    $memory = @(Get-Memory $Folder)
    if ($IsForgotten) { $left += $memory } else { $memory | ForEach-Object { "Windows remembers $_" } }
    $path = Get-WindowsPath
    $left += @($path -split ';') -match '\\LANlah\\?$'
    Assert-That ($path -match 'System32') "the rest of PATH is gone: $path"
    Assert-That (-not $left) "this is still there: $left"
}

# --- The wizard, for somebody who sees it ---
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing
$ui = [System.Windows.Automation.AutomationElement]
$pictures = New-Item -ItemType Directory -Force (Join-Path ([IO.Path]::GetTempPath()) 'wizard')
# Not every Windows says what the parts of the wizard are and what they can do. But every part is
# a window, and all of them listen to a mouse.
Add-Type -Namespace Lanlah -Name Window -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint what, uint x, uint y, uint data, UIntPtr extra);
[DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr a, IntPtr b);
[DllImport("user32.dll", EntryPoint = "SendMessageW", CharSet = CharSet.Unicode)] public static extern IntPtr SendText(IntPtr window, uint message, IntPtr a, string text);
[DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr window, int what);
[DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr window, uint what);
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint how);
[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int how);
[StructLayout(LayoutKind.Sequential)] public struct Place { public int X; public int Y; }
[DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Place place);
'@

# The computers of GitHub have a terminal on their desktop. When it comes to the front, a press that
# was meant for the wizard lands there.
foreach ($class in 'CASCADIA_HOSTING_WINDOW_CLASS', 'ConsoleWindowClass') {
    foreach ($terminal in $ui::RootElement.FindAll('Children', [System.Windows.Automation.PropertyCondition]::new($ui::ClassNameProperty, $class))) {
        $null = [Lanlah.Window]::ShowWindow($terminal.Current.NativeWindowHandle, 7)
    }
}

# Presses something with the mouse, but only if it is really what lies below the pointer. The
# wizard stays in front of everything else for that.
function Push-Button($Part) {
    Wait-Calm
    $handle = [IntPtr] $Part.Current.NativeWindowHandle
    $window = [Lanlah.Window]::GetAncestor($handle, 2)
    for ($tries = 0; $tries -lt 40; $tries++) {
        $null = [Lanlah.Window]::SetWindowPos($window, -1, 0, 0, 0, 0, 0x13)
        $place = $Part.Current.BoundingRectangle
        $middle = [Lanlah.Window+Place] @{ X = $place.X + $place.Width / 2; Y = $place.Y + $place.Height / 2 }
        $null = [Lanlah.Window]::SetCursorPos($middle.X, $middle.Y)
        Start-Sleep -Milliseconds 80
        if ([Lanlah.Window]::WindowFromPoint($middle) -eq $handle) {
            [Lanlah.Window]::mouse_event(2, 0, 0, 0, 0)
            [Lanlah.Window]::mouse_event(4, 0, 0, 0, 0)
            Start-Sleep -Milliseconds 200
            return
        }
    }
    Save-Screen "covered $($Part.Current.Name)" | Out-Null
    throw "something lies above '$($Part.Current.Name)'"
}

# Whether something can still be seen and pressed. What belongs to a page that is gone cannot.
function Test-There($Part) {
    try { $Part.Current.IsEnabled -and -not $Part.Current.IsOffscreen } catch { $false }
}

# Whether a button is a box that can be ticked.
function Test-Box($Button) {
    ([Lanlah.Window]::GetWindowLong($Button.Current.NativeWindowHandle, -16) -band 15) -in 2, 3, 5, 6
}

function Test-Tick($Box) {
    [Lanlah.Window]::SendMessage($Box.Current.NativeWindowHandle, 0x00F0, 0, 0) -eq 1
}

# Switches a box on or off, like somebody who sees it.
function Set-Tick($Box, [bool] $On) {
    if ((Test-Tick $Box) -eq $On) { return }
    Push-Button $Box
    for ($wait = 0; (Test-Tick $Box) -ne $On -and $wait -lt 20; $wait++) { Start-Sleep -Milliseconds 100 }
    Assert-That ((Test-Tick $Box) -eq $On) "'$($Box.Current.Name)' does not listen"
}

function Get-Condition($Property, $Value) {
    [System.Windows.Automation.PropertyCondition]::new($Property, $Value)
}

# The page of the wizard that says this, as soon as it is there.
function Get-Page([string] $Text, [int] $Seconds = 60) {
    $named = Get-Condition $ui::NameProperty $Text
    for ($tries = 0; $tries -lt $Seconds * 4; $tries++) {
        foreach ($class in 'MsiDialogCloseClass', 'MsiDialogNoCloseClass') {
            foreach ($page in $ui::RootElement.FindAll('Children', (Get-Condition $ui::ClassNameProperty $class))) {
                $found = $page.FindAll('Descendants', $named) | Where-Object { -not $_.Current.IsOffscreen }
                if ($found) { return $page }
            }
        }
        Start-Sleep -Milliseconds 250
    }
    Save-Screen "without $Text" | Out-Null
    throw "the wizard does not say '$Text'"
}

function Save-Screen([string] $Name, $Page) {
    $place = if ($Page) { $Page.Current.BoundingRectangle } else { [System.Windows.Rect]::new(0, 0, 1024, 768) }
    $picture = [System.Drawing.Bitmap]::new([int] $place.Width, [int] $place.Height)
    $pen = [System.Drawing.Graphics]::FromImage($picture)
    $pen.CopyFromScreen([int] $place.X, [int] $place.Y, 0, 0, $picture.Size)
    $picture.Save("$pictures\$($Name -replace '[^\w .-]').png")
}

function Get-Part($Page, [string] $Name) {
    $parts = $Page.FindAll('Descendants', (Get-Condition $ui::NameProperty $Name))
    $part = $parts | Where-Object { -not $_.Current.IsOffscreen -and $_.Current.IsEnabled } | Select-Object -First 1
    Assert-That ([bool] $part) "the page has no '$Name'"
    $part
}

# Does something on a page and presses a button there: a hashtable says which boxes are on, and a
# text goes into the field for the folder.
function Step-Page([string] $Text, [string] $Button, $Boxes = @{}, [string] $Folder) {
    $page = Get-Page $Text
    if ($Folder) {
        $field = $page.FindAll('Descendants', (Get-Condition $ui::ClassNameProperty 'RichEdit20W')) | Where-Object { -not $_.Current.IsOffscreen }
        Assert-That ([bool] $field) 'there is no field for the folder'
        # The wizard takes it over when somebody has written there and goes on somewhere else.
        Push-Button $field
        $null = [Lanlah.Window]::SendText($field.Current.NativeWindowHandle, 0x000C, 0, $Folder)
    }
    foreach ($name in $Boxes.Keys) {
        Set-Tick (Get-Part $page $name) $Boxes[$name]
    }
    Start-Sleep -Milliseconds 300
    Save-Screen "$('{0:00}' -f (Get-ChildItem $pictures).Count) $Text" $page
    # A press can get lost while the page is still appearing.
    $next = Get-Part $page $Button
    for ($tries = 0; $tries -lt 3; $tries++) {
        Push-Button $next
        for ($wait = 0; $wait -lt 20; $wait++) {
            if (-not (Test-There $next)) { return }
            Start-Sleep -Milliseconds 250
        }
    }
    Save-Screen "deaf $Text" | Out-Null
    throw "'$Button' does not listen"
}

# Which boxes of a page are on.
function Get-Boxes([string] $Text) {
    $buttons = (Get-Page $Text).FindAll('Descendants', (Get-Condition $ui::ClassNameProperty 'Button'))
    $buttons | Where-Object { -not $_.Current.IsOffscreen -and (Test-Box $_) -and (Test-Tick $_) } | ForEach-Object { $_.Current.Name }
}

# Opens the wizard. What is given back ends when somebody has pressed the last button.
function Open-Wizard([string] $Command) {
    $file, $arguments = $Command -split ' ', 2
    $wizard = Start-Process -PassThru $file "$arguments /l*v `"$pictures\log.txt`""
    $null = $wizard.Handle
    $wizard
}

function Assert-Finished($Wizard, [int] $Code = 0) {
    Assert-That ($Wizard.WaitForExit(20000)) 'the wizard is still open'
    if ($Wizard.ExitCode -eq 3010 -and -not $Code) {
        Complete-Work
        return
    }
    Assert-That ($Wizard.ExitCode -eq $Code) "the wizard ended with $($Wizard.ExitCode)"
}

$older = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) (New-Guid))
& "$PSScriptRoot\build.ps1" 0.0.1 $older $Program | Out-Null
$setups, $msis = '*-setup.exe', '*.msi' | ForEach-Object { , ($older, $Packages | Get-ChildItem -Filter $_ | ForEach-Object FullName) }

'Nobody restarts the computer'
$view = (New-Object -ComObject WindowsInstaller.Installer).OpenDatabase($msis[1], 0).OpenView("SELECT Value FROM Property WHERE Property = 'REBOOT'")
$view.Execute()
$restart = $view.Fetch()
Assert-That ($restart -and $restart.StringData(1) -eq 'ReallySuppress') 'the MSI package may restart the computer'
$view.Close()
$view = $restart = $null
[GC]::Collect()

'The MSI package'
$folder = "$env:ProgramFiles\LANlah"
$shortcut = "$env:ProgramData\Microsoft\Windows\Start Menu\Programs\LANlah.lnk"
Assert-That ((Invoke-Msi i $msis[0] 'ADDPATH=1') -eq 0) 'an older version cannot be installed'
Assert-Installed 0.0.1 $folder
Assert-Known $folder
Assert-Opening $folder
$process = Start-Lanlah $folder
Assert-That ((Invoke-Msi i $msis[1]) -eq 0) 'it cannot be updated'
$process = Assert-Back $process
Assert-Installed ($Version -replace '-.*') $folder
Assert-Known $folder
Assert-That (Test-Path $shortcut) 'it is not in the start menu'
$rules = @(Get-NetFirewallRule -DisplayName LANlah -ErrorAction Ignore)
Assert-That ($rules.Count -eq 1 -and $rules[0].Action -eq 'Allow') "there are $($rules.Count) rules in the firewall"
Assert-That ((Invoke-Msi i $msis[0]) -ne 0) 'a newer version was replaced by an older one'
$code = Invoke-Installer $setups[1] '/VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER /NORESTART'
Assert-That ($code -ne 0) 'the setup has installed it a second time'
Assert-Installed ($Version -replace '-.*') $folder
New-Data
Assert-That ((Invoke-Msi x $msis[1]) -eq 0) 'it cannot be removed'
Assert-Ended $process
Assert-Gone $folder
Assert-Data $true
Assert-That ((Invoke-Msi i $msis[1]) -eq 0) 'it cannot be installed again'
Assert-That ((Invoke-Msi x $msis[1] 'REMOVEDATA=1') -eq 0) 'it cannot be removed with everything'
Assert-Gone $folder
Assert-Data $false
$left = @($shortcut | Where-Object { Test-Path $_ }) + @(Get-NetFirewallRule -DisplayName LANlah -ErrorAction Ignore)
Assert-That (-not $left) "this is still there: $left"

'The wizard of the MSI package'
$number = $Version -replace '-.*'
$folder = "$env:SystemDrive\My programs\LANlah"
$onDesktop = "$env:PUBLIC\Desktop\LANlah.lnk"
$start, $desktop, $terminals = 'In the start menu', 'On the desktop', 'Make the lanlah command available in terminals (adds its folder to PATH)'
$firewall = 'Let people on your network reach you (allows LANlah in Windows Firewall)'
# In Arabic, only to look at it. Nothing happens before somebody presses "Install".
$wizard = Open-Wizard "msiexec /i `"$($msis[1])`" ARABIC=1"
Step-Page 'مرحبًا بك في إعداد LANlah' 'التالي'
Step-Page 'اختيار المجلد' 'التالي'
Step-Page 'الاختصارات والخيارات' 'إلغاء'
Assert-Finished $wizard 1602
Assert-Gone $folder
# An older version, in another folder and with other choices.
$wizard = Open-Wizard "msiexec /i `"$($msis[0])`""
Step-Page 'Welcome to the LANlah setup' 'Next'
Step-Page 'Choose a folder' 'Next' -Folder $folder
$boxes = @(Get-Boxes 'Shortcuts and options')
Assert-That ("$boxes" -eq "$start $firewall") "these boxes are on at first: $boxes"
Step-Page 'Shortcuts and options' 'Install' @{ $desktop = $true; $terminals = $true; $firewall = $false }
Step-Page 'LANlah is installed' 'Finish' @{ 'Open LANlah now' = $false }
Assert-Finished $wizard
Assert-Installed 0.0.1 $folder
Assert-Known $folder
Assert-That ((Test-Path $shortcut) -and (Test-Path $onDesktop)) 'a shortcut is missing'
Assert-That (-not (Get-NetFirewallRule -DisplayName LANlah -ErrorAction Ignore)) 'the firewall knows LANlah'
# The update asks for nothing but one press, closes LANlah and opens it again.
$process = Start-Lanlah $folder
$wizard = Open-Wizard "msiexec /i `"$($msis[1])`""
Step-Page 'Update LANlah' 'Update'
Step-Page 'LANlah is running' 'Continue'
Step-Page 'LANlah is up to date' 'Finish' @{ 'Open LANlah now' = $false }
Assert-Finished $wizard
$process = Assert-Back $process
Assert-Installed $number $folder
Assert-Known $folder
Assert-That (Test-Path $onDesktop) 'the update has lost the shortcut on the desktop'
Assert-That (-not (Get-NetFirewallRule -DisplayName LANlah -ErrorAction Ignore)) 'the update has opened the firewall'
# Another choice later.
$wizard = Open-Wizard (Get-Entry ModifyPath)
Step-Page 'LANlah is already installed' 'Change'
$boxes = @(Get-Boxes 'Shortcuts and options')
Assert-That ("$boxes" -eq "$start $desktop $terminals") "these boxes are on after the update: $boxes"
Step-Page 'Shortcuts and options' 'Apply' @{ $desktop = $false; $firewall = $true }
Step-Page 'All done' 'Finish'
Assert-Finished $wizard
Assert-That (-not (Test-Path $onDesktop)) 'the shortcut on the desktop is still there'
Assert-That ([bool] (Get-NetFirewallRule -DisplayName LANlah -ErrorAction Ignore)) 'the firewall does not know LANlah'
# Whoever uninstalls it in the settings of Windows is asked about their data.
New-Data
$wizard = Open-Wizard (Get-Entry UninstallString)
Step-Page 'Remove LANlah' 'Remove' @{ 'Yes, delete everything: my ID, messages, settings and small files' = $true }
Step-Page 'LANlah is running' 'Continue'
Step-Page 'LANlah has been removed' 'Finish'
Assert-Finished $wizard
Assert-Ended $process
Assert-Gone $folder
Assert-Data $false
$left = @($shortcut, $onDesktop | Where-Object { Test-Path $_ }) + @(Get-NetFirewallRule -DisplayName LANlah -ErrorAction Ignore)
Assert-That (-not $left) "this is still there: $left"

'The setup'
$folder = Join-Path ([IO.Path]::GetTempPath()) 'LANlah'
$quietly = "/VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER /NORESTART /DIR=`"$folder`""
Assert-That ((Invoke-Installer $setups[0] "$quietly /MERGETASKS=path") -eq 0) 'an older version cannot be installed'
Assert-Installed 0.0.1 $folder
Assert-Known $folder
$process = Start-Lanlah $folder
Assert-That ((Invoke-Installer $setups[1] $quietly) -eq 0) 'it cannot be updated'
$process = Assert-Back $process
Assert-Installed $Version $folder
Assert-Known $folder
Assert-That ((Invoke-Msi i $msis[1]) -ne 0) 'the MSI package has installed it a second time'
Assert-Installed $Version $folder
New-Data
foreach ($option in '', ' /REMOVEDATA') {
    if ($option) { Assert-That ((Invoke-Installer $setups[1] $quietly) -eq 0) 'it cannot be installed again' }
    Invoke-Installer "$folder\unins000.exe" "/VERYSILENT /NORESTART$option" | Out-Null
    Assert-Ended $process
    # The uninstaller removes itself a moment later.
    for ($seconds = 0; (Test-Path $folder) -and $seconds -lt 60; $seconds++) { Start-Sleep 1 }
    Assert-Gone $folder $false
    Assert-Data (-not $option)
}

# What happens when somebody presses "Update" in LANlah: a copy of it waits for its end, installs
# the package and starts what is there then.
function Update-Itself([string] $Package, [string] $Folder) {
    $place = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) (New-Guid))
    Copy-Item $Program "$place\lanlah-updater.exe"
    Copy-Item $Package $place
    $data = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) "my $(New-Guid)")
    "[profile]`nname = `"Rayan`"" | Set-Content "$data\settings.toml"
    $start = [Diagnostics.ProcessStartInfo]::new("$place\lanlah-updater.exe")
    $start.RedirectStandardInput = $true
    '--replace', "$place\$(Split-Path -Leaf $Package)", "$Folder\lanlah.exe", '--hidden', '--data', "$data" |
        ForEach-Object { $start.ArgumentList.Add($_) }
    $updater = [Diagnostics.Process]::Start($start)
    Start-Sleep 2
    Assert-That (-not $updater.HasExited) 'the updater does not wait'
    Wait-Calm 25
    $updater.StandardInput.Close()
    Assert-That ($updater.WaitForExit(120000)) 'the updater does not end'
    $trouble = Get-Content "$place\trouble.txt" -ErrorAction Ignore
    Assert-That ($updater.ExitCode -eq 0) "the updater has failed: $trouble"
    for ($seconds = 0; $seconds -lt 60; $seconds++) {
        $isOpen = (Get-Content "$data\logs\*.log" -ErrorAction Ignore) -match 'everything is open'
        if ($isOpen) { break }
        Start-Sleep 1
    }
    Assert-That ([bool] $isOpen) 'the new version does not start by itself'
    $said = (& "$Folder\lanlah.exe" --version | Out-String).Trim()
    Assert-That ($said -eq "lanlah $Version") "it says '$said' after the update"
    $found = @(Get-CimInstance Win32_Process -Filter 'Name = "lanlah.exe"')
    Assert-That ($found.Count -eq 1) "$($found.Count) of them run after the update"
    Stop-Process -Id $found[0].ProcessId -Force
}

'An update by LANlah itself'
$folder = Join-Path ([IO.Path]::GetTempPath()) 'LANlah'
Assert-That ((Invoke-Installer $setups[0] "$quietly /MERGETASKS=path") -eq 0) 'the older setup does not work'
Update-Itself $setups[1] $folder
Invoke-Installer "$folder\unins000.exe" '/VERYSILENT /NORESTART /REMOVEDATA' | Out-Null
for ($seconds = 0; (Test-Path $folder) -and $seconds -lt 60; $seconds++) { Start-Sleep 1 }
$folder = "$env:ProgramFiles\LANlah"
Assert-That ((Invoke-Msi i $msis[0] 'ADDPATH=1') -eq 0) 'the older MSI package does not work'
Update-Itself $msis[1] $folder
Assert-That ((Invoke-Msi x $msis[1] 'REMOVEDATA=1') -eq 0) 'it cannot be removed after that'
# Somebody has unpacked it, and keeps something of their own next to it.
$folder = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) "My $(New-Guid)")
'old', 'mine' | ForEach-Object { $_ | Set-Content "$folder\$(@{ old = 'lanlah.exe'; mine = 'notes.txt' }[$_])" }
Update-Itself (Get-ChildItem $Packages -Filter '*-portable.zip' | Select-Object -First 1 -ExpandProperty FullName) $folder
Assert-That ((Get-Content "$folder\notes.txt") -eq 'mine') 'somebody has lost their notes'

Remove-Item -Recurse -Force $older
'Everything was installed, updated and removed.'
# Whatever has looked for something in vain leaves a code behind that means failure.
exit 0
