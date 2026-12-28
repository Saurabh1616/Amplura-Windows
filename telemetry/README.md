# Amplura Telemetry Worker (Cloudflare Workers + D1)

Optional, privacy-first backend for **opt-in** anonymous usage statistics:
- Active installations (7-day and 30-day)
- Version distribution
- Architecture (`x64` / `arm64`) and OS (`win10` / `win11`) breakdown
- Update adoption rate

## What it does NOT collect or store
- No IP addresses (`CF-Connecting-IP`, `X-Forwarded-For`, etc. are ignored)
- No User-Agent, cookies, emails, names, or hostnames
- No audio data, device names, or file paths
- Timestamps are truncated to UTC calendar dates (`YYYY-MM-DD`)

## 5-minute deploy (free tier)

1. Install dependencies / authenticate Wrangler:
   ```bash
   cd telemetry
   npx wrangler login
   ```
2. Create the D1 database:
   ```bash
   npx wrangler d1 create amplura-telemetry
   ```
   Copy the returned `database_id` into `wrangler.toml`.
3. Initialize the table:
   ```bash
   npx wrangler d1 execute amplura-telemetry --remote --file=./schema.sql
   ```
4. Set a strong admin token for your private dashboard (`>= 16` chars):
   ```bash
   npx wrangler secret put ADMIN_TOKEN
   ```
5. Deploy:
   ```bash
   npx wrangler deploy
   ```
   Wrangler prints your worker URL, e.g. `https://amplura-telemetry.<you>.workers.dev`.
6. Wire it into GitHub Actions builds:
   - In GitHub → **Settings → Secrets and variables → Actions → Variables**
   - Add variable `AMPLURA_TELEMETRY_URL` = `https://amplura-telemetry.<you>.workers.dev/heartbeat`
7. Open `dashboard/index.html` locally (or host it behind Cloudflare Access / a private URL), enter your Worker URL and `ADMIN_TOKEN`, and click **Load Telemetry**.

## Endpoints

| Method | Path | Auth | Purpose |
|---|---|---|---|
| `GET` | `/health` | Public | Health check |
| `POST` | `/heartbeat` | Public | Opt-in anonymous heartbeat (`install_id`, `version`, `arch`, `os`) |
| `DELETE` | `/install/:uuid` | Public | Lets a user delete their own anonymous record |
| `GET` | `/stats` | `Bearer <ADMIN_TOKEN>` | Aggregate counts, version distribution & update adoption rate |

> Keep `ADMIN_TOKEN` private. Never commit it to Git or put it in client builds.
