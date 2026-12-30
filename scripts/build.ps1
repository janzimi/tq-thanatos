$ErrorActionPreference = "Stop"

if (Test-Path "_Firewall\Player.chr") {
    Write-Host "[i] Найдена папка _Firewall — персонаж будет встроен прямо в tq-thanatos.exe" -ForegroundColor Green
} else {
    Write-Host "[i] Папка _Firewall не найдена — сборка пройдёт без встроенного персонажа" -ForegroundColor Yellow
}

Write-Host "[1/3] Проверка компиляции (cargo check)..." -ForegroundColor Cyan
cargo check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[2/3] Релизная сборка portable .exe (cargo build --release)..." -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[3/3] Поиск и копирование готового файла в dist..." -ForegroundColor Cyan
$meta = cargo metadata --format-version 1 --no-deps | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$targetDir = $meta.target_directory
$pkg = $meta.packages | Where-Object { $_.name -eq "tq-thanatos" } | Select-Object -First 1
$version = if ($pkg -and $pkg.version) { $pkg.version } else { "dev" }
$outName = "tq-thanatos-v$version.exe"

$exeFile = Join-Path $targetDir "release\tq-thanatos.exe"
if (-not (Test-Path $exeFile)) {
    $found = Get-ChildItem -Path $targetDir -Filter "tq-thanatos.exe" -Recurse -ErrorAction SilentlyContinue |
        Where-Object { $_.DirectoryName -match "\\release$" } |
        Sort-Object LastWriteTime -Descending |
        Select-Object -First 1
    if ($found) {
        $exeFile = $found.FullName
    }
}

if (-not (Test-Path $exeFile)) {
    Write-Host "Файл tq-thanatos.exe не найден в $targetDir." -ForegroundColor Red
    Write-Host "Проверь журнал Windows Defender — возможно, антивирус отправил .exe в карантин." -ForegroundColor Yellow
    exit 1
}

New-Item -ItemType Directory -Force -Path "dist" | Out-Null
$destFile = Join-Path "dist" $outName
Copy-Item -Force $exeFile $destFile

$sizeMb = [math]::Round((Get-Item $destFile).Length / 1MB, 2)
Write-Host "Версия: v$version" -ForegroundColor Gray
Write-Host "Источник: $exeFile" -ForegroundColor Gray
Write-Host "Готово! Портативный файл: $destFile ($sizeMb МБ)" -ForegroundColor Green
