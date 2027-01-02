# Runs the portable .zip and installs and uninstalls with the setup file in dist/, and writes idle
# memory to the job summary. For CI and throwaway machines: it installs the app and, as
# administrator, adds and removes a local user. macOS and Linux have scripts/package-test.sh.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot)

$idleSeconds = 40
$memoryLimitMb = 100
$appId = 'id.itsmeyaw.mockaw'
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$appId"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Mockaw.lnk"
$root = "$env:LOCALAPPDATA\Programs\Mockaw"
$tmp = Join-Path ([IO.Path]::GetTempPath()) "mockaw-test-$PID"
New-Item -ItemType Directory $tmp | Out-Null

function Assert($condition, $message) {
    if (-not $condition) { throw "package test failed: $message" }
}

function Wait-Until($what, [scriptblock]$condition) {
    foreach ($try in 1..120) {
        if (& $condition) { return }
        Start-Sleep -Milliseconds 500
    }
    throw "package test failed: waited for $what"
}

function Test-Served {
    try { (Invoke-RestMethod http://127.0.0.1:3917/hello -TimeoutSec 2) -eq 'hello from the package' }
    catch { $false }
}

function Get-InstalledApp {
    Get-Process mockaw-desktop -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -like "$root\*" }
}

# The user's Path as the registry holds it, with its variables unexpanded.
function Get-UserPath {
    (Get-Item HKCU:\Environment).GetValue('Path', '', 'DoNotExpandEnvironmentNames')
}

function Set-UserPath($value) {
    New-ItemProperty HKCU:\Environment -Name Path -Value $value -PropertyType ExpandString -Force | Out-Null
}

function Assert-UserPath($expected, $message) {
    $found = Get-UserPath
    Assert ($found -ceq $expected) "$message, Path is $found"
    Assert ((Get-Item HKCU:\Environment).GetValueKind('Path') -eq 'ExpandString') "$message, the type of Path"
}

# Starts the installed app anew and waits past the moment it would change Path.
function Restart-InstalledApp {
    Get-InstalledApp | Stop-Process
    Wait-Until 'the installed app to end' { -not (Get-InstalledApp) }
    Start-Process "$root\mockaw-desktop.exe"
    Wait-Until 'the installed app' { Get-InstalledApp }
    Start-Sleep 5
}

function Install-App {
    $process = Start-Process $setup -ArgumentList '--quiet' -PassThru
    $null = $process.Handle
    $process.WaitForExit()
    Assert ($process.ExitCode -eq 0) "setup ended with $($process.ExitCode)"
    Wait-Until 'the installed app' { Get-InstalledApp }
    Wait-Until 'the command in Path' { (Get-UserPath) -like "*$root\bin*" }
    Assert-UserPath "$path;$root\bin" 'after the setup file'
}

# Uninstalls, while the app runs, as "Apps & features" does.
function Uninstall-App {
    Start-Process "$root\mockaw-desktop.exe" -ArgumentList '--uninstall', '--quiet' -Wait
    Wait-Until 'the install folder to go' { -not (Test-Path $root) }
    Assert-UserPath $path 'after uninstalling'
}

# A Path with a variable of its own, which has to come through everything below as it is.
$path = "$((Get-UserPath).TrimEnd(';'));%USERPROFILE%\mockaw-test-tools".TrimStart(';')
Set-UserPath $path

# The portable .zip. File names compare without case here, so `Mockaw-*` would also match the
# command line archive.
Expand-Archive (Get-Item dist\Mockaw-[0-9]*-windows-x64.zip).FullName "$tmp\portable"
$exe = (Get-ChildItem "$tmp\portable" -Recurse -Filter mockaw-desktop.exe).FullName
$folder = Split-Path $exe
foreach ($notice in 'LICENSE', 'THIRD_PARTY_NOTICES.md', 'THIRD_PARTY_LICENSES.txt') {
    Assert (Test-Path "$folder\$notice") "no $notice in the .zip"
}
Assert ((Get-Item $exe).VersionInfo.ProductName -eq 'Mockaw') 'no version resource in the .exe'
Assert (-not (Select-String -Path $exe -Pattern 'VCRUNTIME140' -Quiet)) 'the .exe needs the VC++ runtime'
Assert (-not (Test-Path "$folder\bin")) 'the .zip brings the command'
Copy-Item packaging\smoke.json "$tmp\portable.json"
$app = Start-Process $exe -ArgumentList "`"$tmp\portable.json`"", '--start' -PassThru
Wait-Until 'the Mock Server of the portable app' { Test-Served }
Start-Sleep $idleSeconds
Assert (-not $app.HasExited) 'the portable app did not stay up'
Assert (Test-Served) 'no answer after waiting'
Assert-UserPath $path 'the portable app changed Path'
$counters = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess=$($app.Id)"
$mb = [math]::Round($counters.WorkingSetPrivate / 1e6, 1)
Stop-Process -Id $app.Id
$app.WaitForExit()
$line = "### Idle memory, Windows, one Mock Server running: $mb MB (limit $memoryLimitMb MB)"
$line
if ($env:GITHUB_STEP_SUMMARY) { $line | Add-Content $env:GITHUB_STEP_SUMMARY }
Assert ($mb -le $memoryLimitMb) "idle memory $mb MB"

# The command line archive.
Expand-Archive (Get-Item dist\mockaw-cli-*-windows-x64.zip).FullName "$tmp\cli"
$cli = (Get-ChildItem "$tmp\cli" -Recurse -Filter mockaw.exe).FullName
& $cli --version
& $cli validate --data packaging\smoke.json

# The setup file installs for this user and starts the app.
$setup = (Get-Item dist\Mockaw-*-setup.exe).FullName
Install-App
Assert (Test-Path "$root\mockaw-desktop.exe") 'nothing installed'
Assert ((Get-FileHash "$root\mockaw-desktop.exe").Hash -eq (Get-FileHash $exe).Hash) 'the installed .exe is not the app'
Assert (Test-Path "$root\THIRD_PARTY_LICENSES.txt") 'no notices installed'
Assert ((Get-FileHash "$root\bin\mockaw.exe").Hash -eq (Get-FileHash $cli).Hash) 'the installed command'
Assert (Test-Path $uninstallKey) 'no entry in Apps & features'
Assert (Test-Path $shortcut) 'no Start menu shortcut'
$json = Get-Item HKCU:\Software\Classes\.json
Assert ((Get-Item HKCU:\Software\Classes\.json\OpenWithProgids).Property -contains "$appId.json") 'not under Open with'
Assert ($json.GetValue('') -notlike "$appId*") 'the app became the default for .json'
Assert (-not (Test-Path HKCU:\Software\Classes\mockaw)) 'a mockaw:// scheme was registered'
Start-Sleep 5
Assert (Get-InstalledApp) 'the installed app did not stay up'

# A new terminal, with the environment read from the registry, finds the command.
$process = Start-Process cmd.exe -ArgumentList '/c', 'where mockaw && mockaw --version' `
    -UseNewEnvironment -Wait -PassThru -RedirectStandardOutput "$tmp\found.txt"
$found = Get-Content "$tmp\found.txt" -Raw
Assert ($process.ExitCode -eq 0) "a new terminal does not run mockaw: $found"
Assert ($found -like "*$root\bin\mockaw.exe*") "a new terminal finds another mockaw: $found"

# A later start adds nothing twice, and gives nobody back an entry they took out.
Restart-InstalledApp
Assert-UserPath "$path;$root\bin" 'after a second start'
Set-UserPath $path
Restart-InstalledApp
Assert-UserPath $path 'after the user took the entry out'
Set-UserPath "$path;$root\bin"

$command = (Get-ItemProperty $uninstallKey).QuietUninstallString
Assert ($command -eq "`"$root\mockaw-desktop.exe`" --uninstall --quiet") "uninstall command: $command"
Uninstall-App
Assert (-not (Get-InstalledApp)) 'the app still runs'
Assert (-not (Test-Path $uninstallKey)) 'the Apps & features entry is left'
Assert (-not (Test-Path $shortcut)) 'the shortcut is left'
Assert (-not (Test-Path "HKCU:\Software\Classes\$appId.json")) 'the file type is left'

# Installing again adds the command again, and uninstalling also works while the command serves.
Install-App
Get-InstalledApp | Stop-Process
Wait-Until 'the installed app to end' { -not (Get-InstalledApp) }
Copy-Item packaging\smoke.json "$tmp\served.json"
$served = Start-Process "$root\bin\mockaw.exe" -ArgumentList 'start', '--data', "`"$tmp\served.json`"" -PassThru
Wait-Until 'the Mock Server of the installed command' { Test-Served }
Assert (-not $served.HasExited) 'the installed command did not stay up'
Start-Process "$root\mockaw-desktop.exe"
Wait-Until 'the installed app' { Get-InstalledApp }
Uninstall-App
Assert $served.HasExited 'the installed command still runs'

# The same for a user without administrator rights.
$name = 'mockawtest'
$secret = "Aa1!$([guid]::NewGuid())".Substring(0, 24)
$password = ConvertTo-SecureString $secret -AsPlainText -Force
New-LocalUser $name -Password $password | Out-Null
try {
    Add-LocalGroupMember -Group Users -Member $name
    $user = [pscredential]::new("$env:COMPUTERNAME\$name", $password)
    Copy-Item $setup "$env:PUBLIC\mockaw-setup.exe"
    # The user's own environment: otherwise LOCALAPPDATA is still the administrator's.
    $asUser = @{
        Credential = $user; LoadUserProfile = $true; UseNewEnvironment = $true
        WorkingDirectory = $env:PUBLIC; PassThru = $true
    }
    $process = Start-Process "$env:PUBLIC\mockaw-setup.exe" -ArgumentList '--quiet', '--no-launch' @asUser
    $null = $process.Handle
    $process.WaitForExit()
    # Another user's process may not tell its exit code; the files below show what happened.
    Assert (-not $process.ExitCode) "setup as a standard user ended with $($process.ExitCode)"
    $installed = "$env:SystemDrive\Users\$name\AppData\Local\Programs\Mockaw"
    Assert (Test-Path "$installed\mockaw-desktop.exe") 'nothing installed for the standard user'
    $process = Start-Process "$installed\mockaw-desktop.exe" -ArgumentList '--uninstall', '--quiet' @asUser
    $process.WaitForExit()
    Wait-Until 'the install folder of the standard user to go' { -not (Test-Path $installed) }
}
finally {
    Remove-LocalUser $name
}
'package test passed'
