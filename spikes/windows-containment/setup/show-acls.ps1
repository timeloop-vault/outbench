#Requires -Version 5.1
#Requires -RunAsAdministrator
# Prints the access lists and the service settings, to record the state. Changes nothing.
$ErrorActionPreference = 'Stop'

function Assert-ExitCode {
    if ($LASTEXITCODE -ne 0) { throw "a native command failed with exit code $LASTEXITCODE" }
}

$data = Join-Path $env:ProgramData 'OutbenchSpike'
$folders = @(
    (Join-Path $env:ProgramFiles 'OutbenchSpike')
    $data
)
foreach ($name in 'config', 'secrets', 'bundles', 'jobs', 'scratch', 'shots', 'logs', 'logs\service', 'logs\launcher') {
    $folders += Join-Path $data $name
}

foreach ($folder in $folders) {
    icacls.exe $folder
    Assert-ExitCode
}

foreach ($name in 'OutbenchSpikeService', 'OutbenchSpikeLauncher') {
    Write-Output "== $name"
    sc.exe qc $name
    Assert-ExitCode
    sc.exe sdshow $name
    Assert-ExitCode
}
