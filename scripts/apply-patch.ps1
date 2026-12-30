[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [string]$Path,
    [switch]$Check,
    [switch]$Reverse,
    [switch]$Clipboard
)

$ErrorActionPreference = 'Stop'

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    Write-Host "[ОШИБКА] git не найден в PATH." -ForegroundColor Red
    exit 1
}

$useClipboard = $Clipboard -or [string]::IsNullOrWhiteSpace($Path)
if ($useClipboard) {
    $raw = Get-Clipboard -Raw
    if ([string]::IsNullOrWhiteSpace($raw)) {
        Write-Host "[ОШИБКА] Буфер обмена пуст. Укажи файл патча или скопируй diff." -ForegroundColor Red
        exit 1
    }
    $sourceLabel = "буфер обмена"
} else {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        Write-Host "[ОШИБКА] Файл патча не найден: $Path" -ForegroundColor Red
        exit 1
    }
    $resolved = (Resolve-Path -LiteralPath $Path).ProviderPath
    $raw = [System.IO.File]::ReadAllText($resolved, [System.Text.Encoding]::UTF8)
    $sourceLabel = $Path
}

# Убираем возможный UTF-8 BOM и нормализуем переводы строк в LF
$text = $raw.TrimStart([char]0xFEFF) -replace "`r`n", "`n" -replace "`r", "`n"

# Если diff скопирован из чата вместе с обёрткой из обратных кавычек — аккуратно вырезаем её
$lines = $text -split "`n"
$startIdx = 0
for ($i = 0; $i -lt $lines.Length; $i++) {
    if ($lines[$i] -match '^(diff --git |--- a/|--- )') {
        $startIdx = $i
        break
    }
}
$endIdx = $lines.Length - 1
while ($endIdx -ge $startIdx -and ($lines[$endIdx].Trim() -eq '' -or $lines[$endIdx].Trim().StartsWith('```'))) {
    $endIdx--
}
if ($endIdx -lt $startIdx) {
    Write-Host "[ОШИБКА] В источнике ($sourceLabel) не найден unified diff." -ForegroundColor Red
    exit 1
}
$cleanPatch = (($lines[$startIdx..$endIdx]) -join "`n") + "`n"

$tempFile = [System.IO.Path]::GetTempFileName()
try {
    $utf8NoBom = [System.Text.UTF8Encoding]::new($false)
    [System.IO.File]::WriteAllText($tempFile, $cleanPatch, $utf8NoBom)

    $commonArgs = @('apply', '--whitespace=nowarn')
    if ($Reverse) {
        $commonArgs += '--reverse'
    }

    Write-Host "[1/2] Проверка патча ($sourceLabel)..." -ForegroundColor Cyan
    & git @($commonArgs + @('--check', $tempFile))
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[ОШИБКА] Патч не ложится чисто. Ни один файл не изменён." -ForegroundColor Red
        exit $LASTEXITCODE
    }

    if ($Check) {
        Write-Host "[OK] Проверка пройдена чисто (режим -Check, файлы не изменялись)." -ForegroundColor Green
        & git @($commonArgs + @('--stat', $tempFile))
        exit 0
    }

    Write-Host "[2/2] Применение патча..." -ForegroundColor Cyan
    & git @($commonArgs + @($tempFile))
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[ОШИБКА] Сбой при применении патча." -ForegroundColor Red
        exit $LASTEXITCODE
    }

    Write-Host "[OK] Патч применён." -ForegroundColor Green
    & git status --short
} finally {
    if (Test-Path -LiteralPath $tempFile) {
        Remove-Item -LiteralPath $tempFile -Force -ErrorAction SilentlyContinue
    }
}
