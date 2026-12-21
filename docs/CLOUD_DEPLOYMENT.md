# PS Browser Cloud Deployment Guide

## 1. Cloudflare Worker + D1 Database (`cloud/worker/`)
1. Authenticate Wrangler:
   ```powershell
   cd cloud\worker
   npx wrangler login
   ```
2. Deploy D1 database, schema, secrets (`JWT_SECRET`, `ADMIN_SECRET`), and Worker:
   ```powershell
   $env:CLOUDFLARE_ACCOUNT_ID = "<YOUR_ACCOUNT_ID>"
   powershell -ExecutionPolicy Bypass -File .\deploy.ps1
   ```
   Live endpoint: `https://psb-cloud-worker.vinecity.workers.dev`

## 2. Admin Control Panel (`site/admin/`)
Deploy static site + `/admin/` panel to Cloudflare Pages:
```powershell
npx wrangler pages deploy site --project-name ps-browser-admin --commit-dirty=true
```
Live Control Panel: `https://ps-browser-admin.pages.dev/admin/`

## 3. Remote Live UI & Shield Rules (`remote/*.json`)
Make the GitHub repository (`pahansathsara837-del/PS-Browser`) **Public** so jsDelivr CDN (`https://cdn.jsdelivr.net/gh/pahansathsara837-del/PS-Browser@main/remote/...`) serves live `ui-config.json`, `announcements.json`, `shortcuts.json`, and `shield-rules.json` globally.
