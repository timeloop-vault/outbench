# Setup scripts

**For a disposable VM only.** They install a throwaway spike that runs hostile code on purpose.

- `install.ps1` copies the two exes, makes the folders, writes both config files and fake secrets,
  sets a new random password on the service account, registers and starts both services. It stops
  on the first error and refuses to run over an existing install.
- `uninstall.ps1` removes both services and both folders. Safe to run twice. The service account's
  password stays changed; it cannot be restored.
- `show-acls.ps1` prints the folders' access lists and the services' settings. Changes nothing.

Both accounts must exist first. The service account needs the "log on as a service" right. The
scripts create no account and change no group, firewall, SSH, registry or Defender setting.

The job account must be logged on at the console when a job starts. Otherwise the launcher refuses
to start the game ("no session at the console" or "nobody is logged on").

## Run

In an elevated Windows PowerShell 5.1 session:

    powershell -ExecutionPolicy Bypass -File install.ps1 -SourceDir C:\path\to\exes
    powershell -ExecutionPolicy Bypass -File show-acls.ps1
    powershell -ExecutionPolicy Bypass -File uninstall.ps1

Optional: `-ServiceAccount` (`outbench-svc`), `-JobAccount` (`job`), `-AfterJob`
(`none`, `sweep` or `logoff`; default `none`).

## Access

`Program` is `C:\Program Files\OutbenchSpike`; the rest is under `C:\ProgramData\OutbenchSpike`.
SYSTEM and Administrators have full control everywhere. Inheritance is cut on every folder listed.

| Folder | Service account | Job account |
|---|---|---|
| Program | read, execute | read, execute |
| data root, `logs\`, `logs\launcher\` | none | none |
| `config\`, `secrets\` | read | none |
| `bundles\`, `shots\`, `logs\service\` | modify | none |
| `jobs\` | modify | read, execute |
| `scratch\` | modify | modify |
