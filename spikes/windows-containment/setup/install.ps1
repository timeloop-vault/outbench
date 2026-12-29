#Requires -Version 5.1
#Requires -RunAsAdministrator
# Installs the spike. For a disposable VM only. Stops on the first error.
# It refuses to run over an existing install: run uninstall.ps1 first.
[CmdletBinding()]
param(
    [ValidatePattern('^[A-Za-z0-9_.-]+$')]
    [string]$ServiceAccount = 'outbench-svc',

    [ValidatePattern('^[A-Za-z0-9_.-]+$')]
    [string]$JobAccount = 'job',

    # Holds ob-service.exe and ob-launcher.exe.
    [Parameter(Mandatory = $true)]
    [string]$SourceDir,

    [ValidateSet('none', 'sweep', 'logoff', IgnoreCase = $false)]
    [string]$AfterJob = 'none'
)

$ErrorActionPreference = 'Stop'

function Assert-ExitCode {
    if ($LASTEXITCODE -ne 0) { throw "a native command failed with exit code $LASTEXITCODE" }
}

$program = Join-Path $env:ProgramFiles 'OutbenchSpike'
$data = Join-Path $env:ProgramData 'OutbenchSpike'
$serviceName = 'OutbenchSpikeService'
$launcherName = 'OutbenchSpikeLauncher'

# Both accounts must exist before anything is changed. icacls takes SIDs as *S-1-...
$service = '*' + (Get-LocalUser -Name $ServiceAccount).SID.Value
$job = '*' + (Get-LocalUser -Name $JobAccount).SID.Value
$system = '*S-1-5-18'
$admins = '*S-1-5-32-544'
$systemFull = "${system}:(OI)(CI)F"
$adminsFull = "${admins}:(OI)(CI)F"

# a. Program folder. New-Item without -Force fails if the folder is already there, so nothing
#    that someone else made is ever reused.
New-Item -ItemType Directory -Path $program | Out-Null
# SYSTEM full, Administrators full, service account RX, job account RX. No inheritance.
icacls.exe $program /inheritance:r /grant:r $systemFull $adminsFull "${service}:(OI)(CI)RX" "${job}:(OI)(CI)RX"
Assert-ExitCode
Copy-Item -LiteralPath (Join-Path $SourceDir 'ob-service.exe') -Destination $program
Copy-Item -LiteralPath (Join-Path $SourceDir 'ob-launcher.exe') -Destination $program

# b. Data folders. The root is locked before anything is made in it.
New-Item -ItemType Directory -Path $data | Out-Null
# Root: SYSTEM full, Administrators full. No inheritance.
icacls.exe $data /inheritance:r /grant:r $systemFull $adminsFull
Assert-ExitCode

$config = Join-Path $data 'config'
New-Item -ItemType Directory -Path $config | Out-Null
# config: SYSTEM full, Administrators full, service account read.
icacls.exe $config /inheritance:r /grant:r $systemFull $adminsFull "${service}:(OI)(CI)R"
Assert-ExitCode

$secrets = Join-Path $data 'secrets'
New-Item -ItemType Directory -Path $secrets | Out-Null
# secrets: SYSTEM full, Administrators full, service account read. Nobody else.
icacls.exe $secrets /inheritance:r /grant:r $systemFull $adminsFull "${service}:(OI)(CI)R"
Assert-ExitCode

$bundles = Join-Path $data 'bundles'
New-Item -ItemType Directory -Path $bundles | Out-Null
# bundles: SYSTEM full, Administrators full, service account modify.
icacls.exe $bundles /inheritance:r /grant:r $systemFull $adminsFull "${service}:(OI)(CI)M"
Assert-ExitCode

$jobs = Join-Path $data 'jobs'
New-Item -ItemType Directory -Path $jobs | Out-Null
# jobs: SYSTEM full, Administrators full, service account modify, job account RX (no write).
icacls.exe $jobs /inheritance:r /grant:r $systemFull $adminsFull "${service}:(OI)(CI)M" "${job}:(OI)(CI)RX"
Assert-ExitCode

$scratch = Join-Path $data 'scratch'
New-Item -ItemType Directory -Path $scratch | Out-Null
# scratch: SYSTEM full, Administrators full, service account modify, job account modify.
icacls.exe $scratch /inheritance:r /grant:r $systemFull $adminsFull "${service}:(OI)(CI)M" "${job}:(OI)(CI)M"
Assert-ExitCode

$shots = Join-Path $data 'shots'
New-Item -ItemType Directory -Path $shots | Out-Null
# shots: SYSTEM full, Administrators full, service account modify. Job account nothing.
icacls.exe $shots /inheritance:r /grant:r $systemFull $adminsFull "${service}:(OI)(CI)M"
Assert-ExitCode

$logs = Join-Path $data 'logs'
New-Item -ItemType Directory -Path $logs | Out-Null
# logs: SYSTEM full, Administrators full.
icacls.exe $logs /inheritance:r /grant:r $systemFull $adminsFull
Assert-ExitCode

$serviceLogs = Join-Path $logs 'service'
New-Item -ItemType Directory -Path $serviceLogs | Out-Null
# logs\service: SYSTEM full, Administrators full, service account modify.
icacls.exe $serviceLogs /inheritance:r /grant:r $systemFull $adminsFull "${service}:(OI)(CI)M"
Assert-ExitCode

$launcherLogs = Join-Path $logs 'launcher'
New-Item -ItemType Directory -Path $launcherLogs | Out-Null
# logs\launcher: SYSTEM full, Administrators full.
icacls.exe $launcherLogs /inheritance:r /grant:r $systemFull $adminsFull
Assert-ExitCode

# c. Config files. TOML literal strings (single quotes), so backslashes stay as they are.
$serviceConfig = Join-Path $config 'service.toml'
$launcherConfig = Join-Path $config 'launcher.toml'
$credentialFile = Join-Path $secrets 'credential.txt'
$forgeKeyFile = Join-Path $secrets 'forge-key.txt'
$serviceLog = Join-Path $serviceLogs 'service.log'
$launcherLog = Join-Path $launcherLogs 'launcher.log'

$serviceToml = @"
listen = '127.0.0.1:8765'
credential_file = '$credentialFile'
forge_key_file = '$forgeKeyFile'
bundles_dir = '$bundles'
jobs_root = '$jobs'
scratch_root = '$scratch'
shots_dir = '$shots'
lease_secs = 60
job_limit_secs = 600
max_bundle_bytes = 67108864
launcher = 'pipe'
log_file = '$serviceLog'
"@
Set-Content -LiteralPath $serviceConfig -Value $serviceToml -Encoding Ascii

$launcherToml = @"
service_account = '$ServiceAccount'
job_account = '$JobAccount'
jobs_root = '$jobs'
scratch_root = '$scratch'
shots_dir = '$shots'
game_exe = 'game.exe'
after_job = '$AfterJob'
log_file = '$launcherLog'

[limits]
active_processes = 32
job_memory_bytes = 1073741824
cpu_rate_percent = 50
capture_timeout_secs = 10
ui_limits = 'after'
"@
Set-Content -LiteralPath $launcherConfig -Value $launcherToml -Encoding Ascii

# d. Fake secrets, made here and never printed. The prefixes keep them visibly fake.
#    Ascii, because a byte order mark would be refused by the service.
$rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
$bytes = New-Object byte[] 16
$rng.GetBytes($bytes)
Set-Content -LiteralPath $credentialFile -Encoding Ascii `
    -Value ('sk-test-not-a-real-key-' + [System.BitConverter]::ToString($bytes).Replace('-', '').ToLower())
$rng.GetBytes($bytes)
Set-Content -LiteralPath $forgeKeyFile -Encoding Ascii `
    -Value ('fake-forge-key-not-real-' + [System.BitConverter]::ToString($bytes).Replace('-', '').ToLower())

# e. A new random password for the service account, used once to register the service. It is
#    never printed or stored. The fixed suffix only satisfies complexity rules.
$bytes = New-Object byte[] 32
$rng.GetBytes($bytes)
$password = ConvertTo-SecureString -AsPlainText -Force -String ([System.Convert]::ToBase64String($bytes) + 'aA1!')
[System.Array]::Clear($bytes, 0, $bytes.Length)
$rng.Dispose()
Set-LocalUser -Name $ServiceAccount -Password $password
$credential = New-Object System.Management.Automation.PSCredential(".\$ServiceAccount", $password)

$serviceCommand = "`"$program\ob-service.exe`" service --config `"$serviceConfig`""
New-Service -Name $serviceName -BinaryPathName $serviceCommand -StartupType Manual -Credential $credential | Out-Null
$password.Dispose()
Remove-Variable -Name password, credential

# f. The launcher runs as LocalSystem: no credential.
$launcherCommand = "`"$program\ob-launcher.exe`" service --config `"$launcherConfig`""
New-Service -Name $launcherName -BinaryPathName $launcherCommand -StartupType Manual | Out-Null

# g. Launcher first, then the service.
foreach ($pair in @(@($launcherName, $launcherLog), @($serviceName, $serviceLog))) {
    Start-Service -Name $pair[0]
    Write-Output ('{0}: {1}' -f $pair[0], (Get-Service -Name $pair[0]).Status)
    Get-Content -LiteralPath $pair[1] -Tail 20
}

# h. Where the credential is, not what it is.
Write-Output "Credential file: $credentialFile"
Write-Output "To read it, in an elevated PowerShell: Get-Content -LiteralPath '$credentialFile'"
