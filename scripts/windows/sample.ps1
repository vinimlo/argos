# The Windows sample, on a GitHub runner: installs
# the NSIS installer with no admin, starts argosd beside the window, opens one session (Claude Code
# at its first screen, no account), opens the window, shows the column Terminal (PowerShell) and
# takes a picture of the screen. Each step says what it saw; the pictures go to $Out.
param(
  [Parameter(Mandatory)] [string] $Installer,
  [Parameter(Mandatory)] [string] $Out
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force -Path $Out | Out-Null

# A native command's exit code, checked after each step that must work.
function Must([string] $what) {
  if ($LASTEXITCODE -ne 0) { throw "$what saiu com o codigo $LASTEXITCODE" }
}

# A value of the user's Run key, or $null when it is not there: the runner's pwsh refuses to read a
# property an object does not have, so the key is asked by name.
function RunValue([string] $name) {
  $run = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue
  if (-not $run) { return $null }
  $value = $run.PSObject.Properties[$name]
  if ($value) { $value.Value } else { $null }
}

# The session keeps the name it was opened with (the window renamed it "claude" from the console
# title on 26/11).
function Named([string] $name) {
  $rows = & $argosd list --json | ConvertFrom-Json
  Must 'argosd list'
  $names = ($rows | ForEach-Object { $_.name }) -join ', '
  Write-Host "sessoes: $names"
  if (-not ($rows | Where-Object { $_.name -eq $name })) { throw "nenhuma sessao se chama $name" }
}

function Shot([string] $name) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
  $bmp.Save((Join-Path $Out "$name.png"), [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
  Write-Host "captura: $name.png ($($b.Width)x$($b.Height))"
}

# A screen wide enough for the window (its minimum width is 1194).
try { Set-DisplayResolution -Width 1920 -Height 1080 -Force } catch { Write-Host "resolucao: $_" }

Write-Host 'instalando o Claude Code nativo'
Invoke-RestMethod https://claude.ai/install.ps1 | Invoke-Expression
$env:PATH = "$env:USERPROFILE\.local\bin;$env:PATH"
Get-Command claude.exe | Format-List Source
& claude.exe --version
Must 'claude --version'

# The installer, with no admin: it writes the Run key and starts argosd itself (`--argosd`).
Write-Host "instalando: $Installer"
# Only the installer is waited for: `-Wait` waits for every process it starts too, and the argosd
# it starts never ends.
$setup = Start-Process -FilePath $Installer -ArgumentList '/S' -PassThru
$setup.WaitForExit()
if ($setup.ExitCode -ne 0) { throw "o instalador saiu com o codigo $($setup.ExitCode)" }
$dir = Join-Path $env:LOCALAPPDATA 'Argos'
Get-ChildItem $dir | Format-Table Name, Length
$window = Get-ChildItem $dir -Filter '*.exe' | Where-Object { $_.Name -ieq 'argos.exe' } | Select-Object -First 1
$argosd = Join-Path $dir 'argosd.exe'
if (-not $window -or -not (Test-Path $argosd)) { throw "a instalacao nao deixou argos.exe e argosd.exe em $dir" }
Write-Host 'a chave Run:'
$argosRun = RunValue 'Argos'
if (-not $argosRun) { throw 'a instalacao nao gravou a chave Run do argosd' }
$argosRun

Write-Host 'o argosd que o instalador subiu:'
$up = $false
foreach ($i in 1..30) {
  & $argosd status *> $null
  if ($LASTEXITCODE -eq 0) { $up = $true; break }
  Start-Sleep -Seconds 1
}
& $argosd status
Get-Process | Where-Object { $_.Name -like 'argos*' } | Format-Table Id, Name, Path
if (-not $up) {
  Shot '0-sem-argosd'
  Write-Host 'processos argos:'
  Get-Process | Where-Object { $_.Name -like 'argos*' } | Format-Table Id, Name, Path
  Write-Host 'o argosd em primeiro plano, 8 s:'
  $p = Start-Process -FilePath $argosd -RedirectStandardError (Join-Path $Out 'argosd-err.log') -RedirectStandardOutput (Join-Path $Out 'argosd-out.log') -PassThru
  Start-Sleep -Seconds 8
  if ($p.HasExited) { Write-Host "saiu com o codigo $($p.ExitCode)" } else { Write-Host 'segue rodando' }
  Get-Content (Join-Path $Out 'argosd-err.log') -ErrorAction SilentlyContinue
  & $argosd status
  throw 'a janela nao subiu o argosd'
}

# No accounts proxy in the installer: no proxy or Python folder beside the window, no Run key for it,
# and nothing on its port even with a queue in place, since the window's --contas finds no proxy.
function Answers([int] $port) {
  $client = New-Object System.Net.Sockets.TcpClient
  try { $client.Connect('127.0.0.1', $port); $true } catch { $false } finally { $client.Dispose() }
}
foreach ($gone in 'proxy', 'python') {
  if (Test-Path (Join-Path $dir $gone)) { throw "a instalacao trouxe a pasta $gone" }
}
if (RunValue 'ArgosContas') { throw 'a instalacao gravou a chave Run das contas' }
$contas = Join-Path $env:USERPROFILE '.argos\contas'
New-Item -ItemType Directory -Force -Path $contas | Out-Null
$fila = Join-Path $contas 'politica.json'
@{ reserva = @{ argos = @() } } | ConvertTo-Json -Depth 4 | Set-Content -Path $fila -Encoding utf8
Start-Process -FilePath $window.FullName -ArgumentList '--contas'
Start-Sleep -Seconds 5
if (Answers 4130) { throw 'algo responde na 4130 sem o proxy' }
Remove-Item $fila
Write-Host 'sem proxy de contas: nenhuma pasta dele e nada na 4130'

# An install of the same version over an earlier one, which carried the proxy, runs no old
# uninstaller: the hooks take its folders away, each by the earlier installer's own file in it, and
# leave a python folder without that file (his own, in a folder he chose), and argosd comes back.
function Reinstall {
  $again = Start-Process -FilePath $Installer -ArgumentList '/S' -PassThru
  $again.WaitForExit()
  if ($again.ExitCode -ne 0) { throw "a reinstalacao saiu com o codigo $($again.ExitCode)" }
  $up = $false
  foreach ($i in 1..30) {
    & $argosd status *> $null
    if ($LASTEXITCODE -eq 0) { $up = $true; break }
    Start-Sleep -Seconds 1
  }
  if (-not $up) { throw 'a reinstalacao nao subiu o argosd de novo' }
}
$marks = @{ proxy = 'conta_proxy.py'; python = 'python313._pth' }
foreach ($gone in 'proxy', 'python') {
  New-Item -ItemType Directory -Force -Path (Join-Path $dir $gone) | Out-Null
  Set-Content -Path (Join-Path $dir "$gone\$($marks[$gone])") -Value 'sobra'
}
Reinstall
foreach ($gone in 'proxy', 'python') {
  if (Test-Path (Join-Path $dir $gone)) { throw "a reinstalacao deixou a pasta $gone" }
}
$his = Join-Path $dir 'python'
New-Item -ItemType Directory -Force -Path $his | Out-Null
Set-Content -Path (Join-Path $his 'meu.txt') -Value 'dele'
Reinstall
if (-not (Test-Path (Join-Path $his 'meu.txt'))) { throw 'a reinstalacao apagou uma pasta python sem a marca' }
Remove-Item -Recurse -Force $his
Write-Host 'a reinstalacao tirou as sobras marcadas do proxy, deixou um python sem marca e subiu o argosd'

$work = Join-Path $env:USERPROFILE 'trabalho'
New-Item -ItemType Directory -Force -Path $work | Out-Null
& $argosd open amostra $work
Must 'argosd open'
Write-Host 'abrindo a janela'
Start-Process -FilePath $window.FullName
Start-Sleep -Seconds 25
& $argosd list
Must 'argosd list'
Named 'amostra'
Write-Host 'a tela da sessao:'
& $argosd screen amostra
Must 'argosd screen'
Write-Host 'o plugin na conta:'
claude plugin list
Must 'claude plugin list'
Shot '1-janela'

# The session on the rail, then the column's Terminal lens (PowerShell), clicked where the window
# draws them: the rail's first row and the last chip of the lens switch, measured on a 1500 px window.
Add-Type -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(int f, int x, int y, int d, int e);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
public struct RECT { public int Left, Top, Right, Bottom; }
'@ -Name U -Namespace W
function Click([int] $x, [int] $y) {
  [W.U]::SetCursorPos($x, $y) | Out-Null
  [W.U]::mouse_event(2, 0, 0, 0, 0); [W.U]::mouse_event(4, 0, 0, 0, 0)
}
function Rect() {
  $p = Get-Process | Where-Object { $_.Path -ieq $window.FullName -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1
  if (-not $p) { throw 'a janela do Argos nao apareceu' }
  [W.U]::SetForegroundWindow($p.MainWindowHandle) | Out-Null
  $r = New-Object W.U+RECT
  [W.U]::GetWindowRect($p.MainWindowHandle, [ref] $r) | Out-Null
  Write-Host "janela: $($r.Left),$($r.Top) a $($r.Right),$($r.Bottom)"
  $r
}
$r = Rect
Click ($r.Left + 81) ($r.Top + 127)
Start-Sleep -Seconds 8
Shot '2-sessao'
Click ($r.Right - 79) ($r.Top + 93)
Start-Sleep -Seconds 6
Shot '3-terminal-da-coluna'

# Closing the window leaves argosd and the session alive (the rule of the two pieces).
Get-Process | Where-Object { $_.Path -ieq $window.FullName } | ForEach-Object { $_.CloseMainWindow() | Out-Null }
Start-Sleep -Seconds 5
Get-Process | Where-Object { $_.Path -ieq $window.FullName } | Stop-Process -ErrorAction SilentlyContinue
Start-Sleep -Seconds 3
Write-Host 'depois de fechar a janela:'
& $argosd list
if ($LASTEXITCODE -ne 0) { throw 'o argosd caiu com a janela' }
Start-Process -FilePath $window.FullName
Start-Sleep -Seconds 15
$r = Rect
Click ($r.Left + 81) ($r.Top + 127)
Start-Sleep -Seconds 8
Shot '4-janela-de-novo'
& $argosd list
Must 'argosd list'
Named 'amostra'
