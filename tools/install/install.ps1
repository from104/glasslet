# Glasslet Suite: one-touch install on Windows 10 and 11 (x64).
#
#   irm https://glasslet.atit.app/install.ps1 | iex
#
# Takes the MSI of the latest GitHub release ($env:GLASSLET_VERSION picks another), checks it
# against the release's SHA256SUMS and runs it with a progress bar. Windows asks for admin
# rights once (the Suite installs for all users). Running it again updates, or does nothing when
# that version is in place.

& {
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
function Say($m) { Write-Host "glasslet: $m" }

$repo = 'https://github.com/from104/glasslet'
if (-not [Environment]::Is64BitOperatingSystem) { throw 'glasslet: the Suite is for 64-bit Windows' }
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
if ($env:GLASSLET_VERSION) { $dl = "$repo/releases/download/v$($env:GLASSLET_VERSION.TrimStart('v'))" }
else { $dl = "$repo/releases/latest/download" }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("glasslet-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
  $sums = (Invoke-WebRequest -UseBasicParsing -Uri "$dl/SHA256SUMS").Content
  if ($sums -is [byte[]]) { $sums = [Text.Encoding]::UTF8.GetString($sums) }
  $line = $sums -split "`r?`n" | Where-Object { $_ -match '^[0-9a-f]{64}  GlassletSuite-.*-x86_64\.msi$' } | Select-Object -First 1
  if (-not $line) { throw "glasslet: the release at $dl has no MSI" }
  $want, $file = $line -split '  ', 2
  $ver = $file -replace '^GlassletSuite-(.+)-x86_64\.msi$', '$1'

  $now = Get-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction SilentlyContinue |
    Where-Object { $_.DisplayName -eq 'Glasslet Suite' } | Select-Object -First 1 -ExpandProperty DisplayVersion
  if ($now -and -not $env:GLASSLET_REINSTALL) {
    $a = $null; $b = $null
    if ([version]::TryParse($now, [ref]$a) -and [version]::TryParse($ver, [ref]$b)) {
      if ($a -eq $b) { Say "Glasslet $ver is already installed"; return }
      if ($a -gt $b) { Say "Glasslet $now is installed, newer than $ver; nothing to do"; return }
    }
  }

  Say "downloading $file"
  $msi = Join-Path $tmp $file
  Invoke-WebRequest -UseBasicParsing -Uri "$dl/$file" -OutFile $msi
  if ((Get-FileHash -Algorithm SHA256 -LiteralPath $msi).Hash.ToLower() -ne $want) {
    throw "glasslet: checksum mismatch: $file (nothing installed)"
  }
  Say 'installing (Windows asks for admin rights)'
  $p = Start-Process msiexec.exe -ArgumentList @('/i', "`"$msi`"", '/passive', '/norestart') -Wait -PassThru
  if ($p.ExitCode -notin 0, 3010) { throw "glasslet: msiexec exit code $($p.ExitCode)" }
  Say "installed Glasslet $ver; the apps are in the Start menu"
  Say 'agent skill for Claude Code, Codex, Gemini: irm https://glasslet.atit.app/skill.ps1 | iex'
} finally {
  Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
}
