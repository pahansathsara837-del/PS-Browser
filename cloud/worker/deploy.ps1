param(
  [string]$DatabaseName = "psb-cloud-db"
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "==> 1. Installing dependencies..." -ForegroundColor Cyan
npm install

Write-Host "==> 2. Checking Cloudflare login..." -ForegroundColor Cyan
npx wrangler whoami

Write-Host "==> 3. Creating D1 database '$DatabaseName' (or reusing existing)..." -ForegroundColor Cyan
$d1Out = npx wrangler d1 create $DatabaseName 2>&1 | Out-String
Write-Host $d1Out
if ($d1Out -match 'database_id\s*=\s*"([0-9a-f-]+)"') {
  $dbId = $Matches[1]
  $toml = Get-Content wrangler.toml -Raw
  $toml = $toml -replace 'database_id = "REPLACE_WITH_YOUR_D1_DATABASE_ID"', "database_id = `"$dbId`""
  Set-Content wrangler.toml $toml -NoNewline
  Write-Host "Updated wrangler.toml with database_id: $dbId" -ForegroundColor Green
}

Write-Host "==> 4. Applying D1 schema..." -ForegroundColor Cyan
npx wrangler d1 execute $DatabaseName --remote --file=./schema.sql

Write-Host "==> 5. Setting secrets (JWT_SECRET & ADMIN_SECRET)..." -ForegroundColor Cyan
Write-Host "Enter a strong random JWT_SECRET when prompted, and an ADMIN_SECRET for your Control Panel:" -ForegroundColor Yellow
npx wrangler secret put JWT_SECRET
npx wrangler secret put ADMIN_SECRET

Write-Host "==> 6. Deploying Cloudflare Worker..." -ForegroundColor Cyan
npx wrangler deploy
