# Runs in the signed-in user's session of a test VM (desktop.py): wide windows, tray, reopening.
# Real input (SendInput family), one result per line in C:\e2e\desktop.tsv.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices;
public struct R { public int L, T, Rt, B; }
public class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  public delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  static bool Real(IntPtr h, uint pid) {
    uint p; GetWindowThreadProcessId(h, out p); R r; GetWindowRect(h, out r);
    return p == pid && IsWindowVisible(h) && r.Rt - r.L > 100 && r.B - r.T > 100;
  }
  public static int Count(uint pid) { int n = 0; EnumWindows((h, l) => { if (Real(h, pid)) n++; return true; }, IntPtr.Zero); return n; }
  // The largest real window of a process: Memo shows a small note beside its list,
  // and the tray and the event loop own 16x16 ones.
  public static IntPtr Top(uint pid) {
    IntPtr found = IntPtr.Zero; int best = 0;
    EnumWindows((h, l) => {
      R r; GetWindowRect(h, out r); int size = (r.Rt - r.L) * (r.B - r.T);
      if (Real(h, pid) && size > best) { found = h; best = size; }
      return true; }, IntPtr.Zero);
    return found;
  }
}
'@
[W]::SetProcessDPIAware() | Out-Null
$out = 'C:\e2e\desktop.tsv'; Set-Content $out $null
$prog = 'C:\Program Files\Glasslet'
$area = [System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
$UIA = [System.Windows.Automation.AutomationElement]
$all = [System.Windows.Automation.Condition]::TrueCondition
function Say($id, $ok, $what, $detail) { "$id`t$(if ($ok) {'PASS'} else {'FAIL'})`t$what`t$detail" | Add-Content -Encoding utf8 $out }
function Win($a) { $p = Get-Process "glasslet-$a" -ea 0 | select -First 1; if ($p) { [W]::Top($p.Id) } else { [IntPtr]::Zero } }
# Every first window is over 400 high; a memo note, which may come before the list, is not.
function Wait-Win($a) { foreach ($i in 1..100) { $h = Win $a; $r = Rect $h; if ($r.B - $r.T -gt 400) { sleep -m 1500; return $h }; sleep -m 250 }; [IntPtr]::Zero }
function Windows($a) { $p = Get-Process "glasslet-$a" -ea 0 | select -First 1; if ($p) { [W]::Count($p.Id) } else { -1 } }
function Rect($h) { $r = New-Object R; [W]::GetWindowRect($h, [ref]$r) | Out-Null; $r }
function Str($h) { $r = Rect $h; "$($r.L),$($r.T) $($r.Rt - $r.L)x$($r.B - $r.T) max=$([W]::IsZoomed($h))" }
function Click($x, $y) { [W]::SetCursorPos($x, $y) | Out-Null; sleep -m 150; [W]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); sleep -m 60; [W]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); sleep -m 500 }
function Keys([byte[]]$k) { foreach ($c in $k) { [W]::keybd_event($c, 0, 0, [UIntPtr]::Zero); sleep -m 40 }; [array]::Reverse($k); foreach ($c in $k) { [W]::keybd_event($c, 0, 2, [UIntPtr]::Zero) }; sleep -m 1200 }
function Shot($n) { $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $m = New-Object System.Drawing.Bitmap $b.Width, $b.Height; [System.Drawing.Graphics]::FromImage($m).CopyFromScreen(0, 0, 0, 0, $b.Size); $m.Save("C:\e2e\$n.jpg", [System.Drawing.Imaging.ImageFormat]::Jpeg) }
# An empty part of the title row; in the narrow Memo list 180 is its + button.
function Front($h) { $r = Rect $h; Click ($r.L + $(if ($r.Rt - $r.L -lt 380) {130} else {180})) ([Math]::Max($r.T, 0) + 16); Keys 0x1B }
function Named($h) { try { $UIA::FromHandle($h).FindAll('Children', $all) | Out-Null; sleep -m 800; @($UIA::FromHandle($h).FindAll('Descendants', $all) | % { $_.Current.Name } | ? { $_ }) } catch { @() } }

foreach ($a in 'calc', 'clock', 'day', 'todo', 'memo') {
  Get-Process glasslet-* -ea 0 | Stop-Process -Force; sleep -m 500
  $arg = if ($a -eq 'memo') { '--list' } else { $null }
  if ($arg) { Start-Process "$prog\glasslet-$a.exe" $arg } else { Start-Process "$prog\glasslet-$a.exe" }
  $h = Wait-Win $a
  if ($h -eq [IntPtr]::Zero) { Say "win.$a.start" $false 'opens a window' ''; continue }
  $r = Rect $h; $normal = Str $h
  Say "win.$a.first" ($r.T -ge 0 -and $r.L -ge 0 -and $r.B -le $area.Bottom -and $r.Rt -le $area.Right) 'first window lies inside the work area' $normal
  Front $h
  $n0 = (Named $h).Count
  Keys 0x5B, 0x26                                  # Win+Up
  $r = Rect $h
  Say "win.$a.max" ([W]::IsZoomed($h) -and $r.B -le $area.Bottom + 8 -and $r.Rt - $r.L -ge $area.Width) 'Win+Up fills the screen and leaves the taskbar' (Str $h)
  $wasMax = [W]::IsZoomed($h)
  Shot "$a-max"
  Say "win.$a.names" ($n0 -gt 3) 'names for a screen reader' "$n0 -> $((Named $h).Count) wide"
  # Close with Alt+F4 while maximized, open again.
  Keys 0x12, 0x73; sleep -m 1500
  Get-Process "glasslet-$a" -ea 0 | Stop-Process -Force   # Memo and Clock stay in the tray
  sleep -m 700
  if ($arg) { Start-Process "$prog\glasslet-$a.exe" $arg } else { Start-Process "$prog\glasslet-$a.exe" }
  $h = Wait-Win $a; $r = Rect $h
  $whole = $r.T -ge 0 -and $r.L -ge 0 -and $r.B -le $area.Bottom -and $r.Rt -le $area.Right
  Say "win.$a.reopen" ($wasMax -and ([W]::IsZoomed($h) -or $whole)) 'closed while maximized, opens again maximized or whole on the screen' (Str $h)
}

function Tray {
  # Opens the overflow with a click on its button and returns the icons in it.
  $bar = $UIA::RootElement.FindFirst('Children', (New-Object System.Windows.Automation.PropertyCondition($UIA::ClassNameProperty, 'Shell_TrayWnd')))
  $btn = $bar.FindAll('Descendants', $all) | ? { $_.Current.Name -match '숨겨진 아이콘|hidden icons' } | select -First 1
  if ($btn) { $b = $btn.Current.BoundingRectangle; Click ([int]($b.X + $b.Width / 2)) ([int]($b.Y + $b.Height / 2)); sleep 1 }
  $UIA::RootElement.FindAll('Children', $all) | ? { $_.Current.ClassName -match 'Overflow|Shell_TrayWnd' } |
    % { $_.FindAll('Descendants', $all) } | ? { $_.Current.ClassName -match 'SystemTray' -or $_.Current.AutomationId -eq 'NotifyItemIcon' }
}
foreach ($a in 'clock', 'memo') {
  Get-Process glasslet-* -ea 0 | Stop-Process -Force; sleep -m 700
  if ($a -eq 'memo') { Start-Process "$prog\glasslet-memo.exe" '--list' } else { Start-Process "$prog\glasslet-clock.exe" }
  $h = Wait-Win $a; Front $h
  $before = Windows $a                             # Memo may show a note beside its list
  Keys 0x12, 0x73; sleep 1
  $closed = Windows $a
  Say "tray.$a.close" ($closed -eq $before - 1) 'closing the window leaves the app in the tray' "windows $before -> $closed"
  $want = if ($a -eq 'clock') { '^(Glasslet )?Clock|^Glasslet' } else { '^(Glasslet )?Memo|^Glasslet' }
  foreach ($try in 1..3) {                         # the click may close a flyout that was open
    $icons = @(Tray); $i = $icons | ? { $_.Current.Name -match $want } | select -First 1
    if ($i) { break }
  }
  Shot "tray-$a"
  if ($i) { $b = $i.Current.BoundingRectangle; Click ([int]($b.X + $b.Width / 2)) ([int]($b.Y + $b.Height / 2)); sleep 2 }
  Say "tray.$a.open" ($i -and (Windows $a) -gt $closed) 'a click on the tray icon opens the window again' "icon: $($i.Current.Name)"
}
# The Memo list (600 high; a note is 260) opens on every start, also right after the app was stopped.
$shown = 0; $slow = 0.0; $miss = @()
foreach ($n in 1..15) {
  Get-Process glasslet-* -ea 0 | Stop-Process -Force; sleep -m 700
  Start-Process "$prog\glasslet-memo.exe" '--list'
  $ok = $false; $t = Get-Date
  while (-not $ok -and ((Get-Date) - $t).TotalSeconds -lt 15) { sleep -m 250; $r = Rect (Win 'memo'); $ok = ($r.B - $r.T) -gt 400 }
  if ($ok) { $shown++; $slow = [Math]::Max($slow, ((Get-Date) - $t).TotalSeconds) } else { $miss += $n; Shot "memo-miss-$n" }
}
Say 'win.memo.repeat' ($shown -eq 15) 'the list opens on each of 15 starts' "$shown of 15, slowest $([Math]::Round($slow, 1)) s, missed: $($miss -join ' ')"
Get-Process glasslet-* -ea 0 | Stop-Process -Force
$bad = @($Error | ? { "$_" -match 'W\]|MethodNotFound|Win32|DllImport' -or $_.FullyQualifiedErrorId -eq 'MethodNotFound' })
Say 'win.script' ($bad.Count -eq 0) 'the script itself ran without errors' "$($bad | select -First 1)"
Add-Content $out 'done'
