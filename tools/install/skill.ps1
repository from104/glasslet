# Glasslet agent skill: one-touch install for Claude Code, Codex CLI and Gemini CLI (Windows).
#
#   irm https://glasslet.atit.app/skill.ps1 | iex
#   & ([scriptblock]::Create((irm https://glasslet.atit.app/skill.ps1))) -Remove
#
# Puts skills/glasslet of one pinned commit into %USERPROFILE%\.claude\skills\glasslet and
# %USERPROFILE%\.agents\skills\glasslet. Every file is checked against the SHA-256 below before
# anything is moved into place. No admin rights, no change outside those two folders.
# A folder that this script did not make (no .glasslet-skill file) or a link is left alone.
# The skill drives glasslet-cli; install the Suite first (https://glasslet.atit.app/install.ps1).
param([switch]$Remove)

& {
param([bool]$Remove)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

# --- pin: written by tools/install/pin-skill.sh ---
$Commit = '9b8608d37abfaf86f8213ac8af9f00aaf4e2da0d'
$Files = @'
0bcf5c9ff9a285cccc0361ba38415cf72fa441d19758037101e0970af3e30eec  SKILL.md
fceaa56dacbd4ce9e60fba8c440792734044cda441e112157740794db3438276  references/calc.md
ec59ce4cd11b0dce7d5c679f94662b4a0a453ac5ea660d178bb27fafe5003972  references/clock.md
0e638497169e6a8cf154b47f46858f091fb19ad3dec1172b731cc7a98196698f  references/day.md
94ef88fb8db2d9ee7fd7c2d7182838eb2fdcd55f4630f15a33778bd97c013666  references/memo.md
a2aec393ed3b613708cef2431086b39d460138a95f95dbca0b09cc187f0cf67d  references/overview.md
b1c9940cc3fa39033acf93fb1f6110251d3d1f5251b87e80aab1408f2e356bc0  references/sync.md
eec4765edecf376f7762a58240c7143268b1814c7b3fdec6f7ce57bd12e67c01  references/todo.md
'@
# --- end pin ---

function Say($m) { Write-Host "glasslet skill: $m" }
function IsLink($p) { (Get-Item -LiteralPath $p -Force).Attributes -band [IO.FileAttributes]::ReparsePoint }

$base = "https://raw.githubusercontent.com/from104/glasslet/$Commit/skills/glasslet"
$home_ = [Environment]::GetFolderPath('UserProfile')
$targets = @((Join-Path $home_ '.claude\skills'), (Join-Path $home_ '.agents\skills'))
$mark = '.glasslet-skill'

if ($Remove) {
  foreach ($dir in $targets) {
    $t = Join-Path $dir 'glasslet'
    if (-not (Test-Path -LiteralPath $t)) { continue }
    if (IsLink $t) { Say "skip ${t}: a link, not made by this script" }
    elseif (Test-Path -LiteralPath (Join-Path $t $mark)) { Remove-Item -LiteralPath $t -Recurse -Force; Say "removed $t" }
    else { Say "skip ${t}: not made by this script" }
  }
  return
}

[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("glasslet-skill-" + [guid]::NewGuid())
try {
  $src = Join-Path $tmp 'glasslet'
  New-Item -ItemType Directory -Force -Path (Join-Path $src 'references') | Out-Null
  foreach ($line in ($Files -split "`r?`n" | Where-Object { $_ })) {
    $want, $path = $line -split '\s+', 2
    $out = Join-Path $src $path
    Invoke-WebRequest -UseBasicParsing -Uri "$base/$path" -OutFile $out
    $have = (Get-FileHash -Algorithm SHA256 -LiteralPath $out).Hash.ToLower()
    if ($have -ne $want) { throw "checksum mismatch: $path (nothing installed)" }
  }
  Set-Content -LiteralPath (Join-Path $src $mark) -Value $Commit -NoNewline

  foreach ($dir in $targets) {
    $t = Join-Path $dir 'glasslet'
    $m = Join-Path $t $mark
    if (Test-Path -LiteralPath $t) {
      if (IsLink $t) { Say "skip ${t}: a link (a source checkout?), left as is"; continue }
      if (-not (Test-Path -LiteralPath $m)) { Say "skip ${t}: a folder this script did not make"; continue }
      if ((Get-Content -LiteralPath $m -Raw).Trim() -eq $Commit) { Say "up to date: $t"; continue }
    }
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    $new = "$t.new"
    if (Test-Path -LiteralPath $new) { Remove-Item -LiteralPath $new -Recurse -Force }
    Copy-Item -LiteralPath $src -Destination $new -Recurse
    if (Test-Path -LiteralPath $t) { Remove-Item -LiteralPath $t -Recurse -Force }
    Move-Item -LiteralPath $new -Destination $t
    Say "installed $t ($($Commit.Substring(0, 7)))"
  }
} finally {
  if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
}

if (-not (Get-Command glasslet-cli -ErrorAction SilentlyContinue)) {
  Say 'glasslet-cli not found: install the Suite first'
  Say '  irm https://glasslet.atit.app/install.ps1 | iex'
}
Say 'Gemini CLI reads .agents\skills only with its experimental skills setting on'
} $Remove.IsPresent
