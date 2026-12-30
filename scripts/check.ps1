$ErrorActionPreference = "Stop"

Write-Host "[1/2] cargo fmt --check..." -ForegroundColor Cyan
cargo fmt -- --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "[2/2] cargo clippy..." -ForegroundColor Cyan
cargo clippy --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "Все проверки пройдены!" -ForegroundColor Green
