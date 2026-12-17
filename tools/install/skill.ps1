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
$Commit = 'f32333a9ac4ecc87398994401e7d7bbb4c22486e'
$Files = @'
12e666b60466b44b8c19f05aef456eef3eb97d8c77793dd668086d3c8edf9e67  SKILL.md
fceaa56dacbd4ce9e60fba8c440792734044cda441e112157740794db3438276  references/calc.md
b593b83c1edb9fb6e019b450dbea6bbca221be35ce1a0680588f3a53704abac6  references/clock.md
ab10bbe5ab1f138f1c59aebf7a9e077b64780ca67408a13e8044f7bbe6d0b1ca  references/day.md
656ae2c7ab2c0b2ff4ff7814985719d3877f29b4ba08bda6af17e53c21cfaffd  references/memo.md
ae6225c37069089c43e0c2676bfbd6f90ec12cb0d737979b26c450e682b80774  references/overview.md
4413f8f3070d8225112d50afb39ec3ce7a7defbed41793b41c20d584aa6f4eaf  references/sync.md
3c21533c3bbbe661bbf895249c17ae82cebe1f6ff2fd01f9c1d737650a03ef44  references/todo.md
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
