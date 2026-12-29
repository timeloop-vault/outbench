#Requires -Version 5.1
#Requires -RunAsAdministrator
# Removes the spike: both services and both folders. Safe to run twice.
$ErrorActionPreference = 'Stop'

function Assert-ExitCode {
    if ($LASTEXITCODE -ne 0) { throw "a native command failed with exit code $LASTEXITCODE" }
}

# The service first: stopping it ends an open job.
foreach ($name in 'OutbenchSpikeService', 'OutbenchSpikeLauncher') {
    if (Get-Service -Name $name -ErrorAction SilentlyContinue) {
        Stop-Service -Name $name -Force
        sc.exe delete $name
        Assert-ExitCode
    }
}

# rd, not Remove-Item: the job can write to scratch\, and Windows PowerShell 5.1 may follow a
# junction left there and delete what it points to. rd removes the link only.
foreach ($folder in (Join-Path $env:ProgramData 'OutbenchSpike'), (Join-Path $env:ProgramFiles 'OutbenchSpike')) {
    if (Test-Path -LiteralPath $folder) {
        cmd.exe /d /c rd /s /q $folder
        Assert-ExitCode
        # rd can report success although something was left.
        if (Test-Path -LiteralPath $folder) { throw "could not remove all of $folder; run again" }
    }
}

Write-Output 'Removed. The service account password stays changed: the old one cannot be restored.'
