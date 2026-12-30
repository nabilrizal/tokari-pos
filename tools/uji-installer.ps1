# Installs Tokari, updates it, and removes it again, on a Windows that does not
# have it yet. Run by CI. Data goes to a folder of its own.
#   tools\uji-installer.ps1 -Old <setup lama> -New <setup baru> -Data <folder kosong>
param(
    [Parameter(Mandatory)][string]$Old,
    [Parameter(Mandatory)][string]$New,
    [Parameter(Mandatory)][string]$Data
)
$ErrorActionPreference = 'Stop'
$silent = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-'
$Data = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Data)

function Find-Entry {
    # A new Windows has no such key until the first program is installed.
    Get-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\* -ErrorAction SilentlyContinue |
        Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -like 'Tokari*' }
}
function Assert-True($what, $ok) {
    if (-not $ok) { throw "GAGAL: $what" }
    Write-Output "ok: $what"
}
function Install-Setup($file) {
    $done = Start-Process $file $silent -Wait -PassThru
    Assert-True "$(Split-Path $file -Leaf) selesai" ($done.ExitCode -eq 0)
}
# Opens the program, waits until $ready says yes, and stops that same process.
function Test-Open($with, $ready) {
    $exe = Join-Path (Find-Entry).InstallLocation 'tokari.exe'
    $program = if ($with) { Start-Process $exe $with -PassThru } else { Start-Process $exe -PassThru }
    try {
        foreach ($i in 1..60) {
            if ($program.HasExited -or (& $ready)) { break }
            Start-Sleep -Milliseconds 500
        }
        (-not $program.HasExited) -and (& $ready)
    }
    finally {
        if (-not $program.HasExited) { $program.Kill(); $program.WaitForExit() }
    }
}

if (Find-Entry) { throw 'Tokari sudah terpasang di sini. Tidak ada yang diubah.' }
if ((Test-Path $Data) -and (Get-ChildItem $Data)) { throw "$Data tidak kosong." }
New-Item -ItemType Directory -Force "$Data\pembaruan" | Out-Null
$env:TOKARI_DATA_DIR = $Data
$database = "$Data\tokari.db"

Install-Setup $Old
$before = (Find-Entry).DisplayVersion
Assert-True "versi $before terbuka dan membuat data" (Test-Open $null { Test-Path $database })
Install-Setup $New
$after = (Find-Entry).DisplayVersion
Assert-True "$before menjadi $after, satu entri" ($after -ne $before -and @(Find-Entry).Count -eq 1)
$folder = (Find-Entry).InstallLocation
foreach ($text in 'LICENSE.txt', 'LICENSE-font.txt', 'LICENSE-pustaka.txt') {
    Assert-True "$text ikut terpasang" (Test-Path (Join-Path $folder $text))
}
$works = Test-Open '--setelah-pembaruan' { Test-Path "$Data\pembaruan\berhasil.txt" }
if (Test-Path "$Data\pembaruan\gagal.txt") { Get-Content "$Data\pembaruan\gagal.txt" }
Assert-True "versi $after membuka data lama dan menyatakan berhasil" $works

Start-Process (Find-Entry).UninstallString.Trim('"') $silent[0..2] -Wait
# The uninstaller goes on for a moment in a copy of itself.
foreach ($i in 1..20) { if (-not (Find-Entry)) { break }; Start-Sleep -Milliseconds 500 }
Assert-True 'sudah dicopot' (-not (Find-Entry))
Assert-True 'data toko tetap ada' ((Get-Item $database).Length -gt 0)
