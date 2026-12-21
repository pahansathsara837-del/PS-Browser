param(
  [string]$DatabaseName = "psb-cloud-db"
)

$ErrorActionPreference = "Continue"
Set-Location $PSScriptRoot

Write-Host "==> 1. Installing dependencies..." -ForegroundColor Cyan
npm install
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> 2. Checking Cloudflare login..." -ForegroundColor Cyan
npx wrangler whoami
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> 3. Creating D1 database '$DatabaseName' (or reusing existing)..." -ForegroundColor Cyan
$d1Out = cmd /c "npx wrangler d1 create $DatabaseName 2>&1" | Out-String
Write-Host $d1Out
if ($d1Out -notmatch 'database_id\s*=\s*"([0-9a-f-]+)"') {
  $d1Out = cmd /c "npx wrangler d1 info $DatabaseName 2>&1" | Out-String
}
if ($d1Out -match '([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})') {
  $dbId = $Matches[1]
  $toml = Get-Content wrangler.toml -Raw
  $toml = $toml -replace 'database_id = "[^"]+"', "database_id = `"$dbId`""
  Set-Content wrangler.toml $toml -NoNewline
  Write-Host "Updated wrangler.toml with database_id: $dbId" -ForegroundColor Green
} else {
  Write-Host "Could not detect D1 database_id automatically. Check output above." -ForegroundColor Red
  exit 1
}

Write-Host "==> 4. Applying D1 schema..." -ForegroundColor Cyan
npx wrangler d1 execute $DatabaseName --remote --file=./schema.sql
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> 5. Setting secrets (JWT_SECRET & ADMIN_SECRET)..." -ForegroundColor Cyan
Write-Host "Enter a random string for JWT_SECRET (no need to remember), and a password for ADMIN_SECRET (remember this for Admin Panel):" -ForegroundColor Yellow
npx wrangler secret put JWT_SECRET
npx wrangler secret put ADMIN_SECRET

Write-Host "==> 6. Deploying Cloudflare Worker..." -ForegroundColor Cyan
npx wrangler deploy
