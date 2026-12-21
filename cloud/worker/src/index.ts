export interface Env {
  DB: D1Database;
  JWT_SECRET?: string;
  ADMIN_SECRET?: string;
  GITHUB_REPO: string;
  JSDELIVR_BASE: string;
}

const CORS_HEADERS = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, POST, PUT, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, Authorization, X-Admin-Secret",
};

function json(data: unknown, status = 200): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "Content-Type": "application/json", ...CORS_HEADERS },
  });
}

function toHex(buf: ArrayBuffer): string {
  return Array.from(new Uint8Array(buf))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

function fromHex(hex: string): Uint8Array {
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < hex.length; i += 2) {
    bytes[i / 2] = parseInt(hex.slice(i, i + 2), 16);
  }
  return bytes;
}

async function hashPassword(password: string, saltHex: string): Promise<string> {
  const enc = new TextEncoder();
  const keyMaterial = await crypto.subtle.importKey(
    "raw",
    enc.encode(password),
    "PBKDF2",
    false,
    ["deriveBits"]
  );
  const bits = await crypto.subtle.deriveBits(
    { name: "PBKDF2", salt: fromHex(saltHex), iterations: 100000, hash: "SHA-256" },
    keyMaterial,
    256
  );
  return toHex(bits);
}

function base64UrlEncode(data: Uint8Array | string): string {
  const bytes = typeof data === "string" ? new TextEncoder().encode(data) : data;
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function base64UrlDecode(str: string): string {
  const pad = str.length % 4 === 0 ? "" : "=".repeat(4 - (str.length % 4));
  const bin = atob(str.replace(/-/g, "+").replace(/_/g, "/") + pad);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return new TextDecoder().decode(bytes);
}

async function signJwt(payload: Record<string, unknown>, secret: string): Promise<string> {
  const header = base64UrlEncode(JSON.stringify({ alg: "HS256", typ: "JWT" }));
  const body = base64UrlEncode(JSON.stringify(payload));
  const data = `${header}.${body}`;
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"]
  );
  const sig = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(data));
  return `${data}.${base64UrlEncode(new Uint8Array(sig))}`;
}

async function verifyJwt(token: string, secret: string): Promise<Record<string, unknown> | null> {
  const parts = token.split(".");
  if (parts.length !== 3) return null;
  const data = `${parts[0]}.${parts[1]}`;
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["verify"]
  );
  const pad = parts[2].length % 4 === 0 ? "" : "=".repeat(4 - (parts[2].length % 4));
  const bin = atob(parts[2].replace(/-/g, "+").replace(/_/g, "/") + pad);
  const sig = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) sig[i] = bin.charCodeAt(i);

  const ok = await crypto.subtle.verify("HMAC", key, sig, new TextEncoder().encode(data));
  if (!ok) return null;
  const payload = JSON.parse(base64UrlDecode(parts[1]));
  if (typeof payload.exp === "number" && Date.now() / 1000 > payload.exp) return null;
  return payload;
}

// Constant-time string comparison (hashes, admin secret).
function safeEqual(a: string, b: string): boolean {
  const enc = new TextEncoder();
  const x = enc.encode(a);
  const y = enc.encode(b);
  let diff = x.length ^ y.length;
  for (let i = 0; i < Math.max(x.length, y.length); i++) diff |= (x[i] ?? 0) ^ (y[i] ?? 0);
  return diff === 0;
}

async function requireUser(request: Request, env: Env): Promise<string | null> {
  const auth = request.headers.get("Authorization") || "";
  if (!auth.startsWith("Bearer ")) return null;
  const secret = env.JWT_SECRET;
  if (!secret) return null; // fail closed: never fall back to a built-in secret
  const payload = await verifyJwt(auth.slice(7), secret);
  return typeof payload?.sub === "string" ? payload.sub : null;
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: CORS_HEADERS });
    }

    const url = new URL(request.url);
    const path = url.pathname;
    const jwtSecret = env.JWT_SECRET || "";

    try {
      if (path === "/api/health" && request.method === "GET") {
        return json({ ok: true, service: "psb-cloud-worker", cdn: env.JSDELIVR_BASE });
      }

      if (path === "/api/auth/register" && request.method === "POST") {
        const body = (await request.json()) as { email?: string; password?: string };
        const email = (body.email || "").trim().toLowerCase();
        const password = body.password || "";
        if (!email.includes("@") || password.length < 8) {
          return json({ error: "Valid email and 8+ char password required" }, 400);
        }
        const salt = toHex(crypto.getRandomValues(new Uint8Array(16)).buffer);
        const hash = await hashPassword(password, salt);
        const id = crypto.randomUUID();
        try {
          await env.DB.prepare("INSERT INTO users (id, email, password_hash, salt) VALUES (?, ?, ?, ?)")
            .bind(id, email, hash, salt)
            .run();
        } catch {
          return json({ error: "Account already exists" }, 409);
        }
        if (!jwtSecret) return json({ error: "Server is not configured" }, 503);
        const token = await signJwt({ sub: id, email, exp: Math.floor(Date.now() / 1000) + 60 * 60 * 24 * 30 }, jwtSecret);
        return json({ token, user: { id, email } }, 201);
      }

      if (path === "/api/auth/login" && request.method === "POST") {
        const body = (await request.json()) as { email?: string; password?: string };
        const email = (body.email || "").trim().toLowerCase();
        const password = body.password || "";
        const row = await env.DB.prepare("SELECT id, email, password_hash, salt FROM users WHERE email = ?")
          .bind(email)
          .first<{ id: string; email: string; password_hash: string; salt: string }>();
        if (!row) return json({ error: "Invalid credentials" }, 401);
        const hash = await hashPassword(password, row.salt);
        if (!safeEqual(hash, row.password_hash)) return json({ error: "Invalid credentials" }, 401);
        if (!jwtSecret) return json({ error: "Server is not configured" }, 503);
        const token = await signJwt({ sub: row.id, email: row.email, exp: Math.floor(Date.now() / 1000) + 60 * 60 * 24 * 30 }, jwtSecret);
        return json({ token, user: { id: row.id, email: row.email } });
      }

      if (path === "/api/sync/vault") {
        const userId = await requireUser(request, env);
        if (!userId) return json({ error: "Unauthorized" }, 401);

        if (request.method === "GET") {
          const row = await env.DB.prepare("SELECT ciphertext, iv, version, updated_at FROM vaults WHERE user_id = ?")
            .bind(userId)
            .first<{ ciphertext: string; iv: string; version: number; updated_at: string }>();
          return json({ vault: row || null });
        }

        if (request.method === "PUT") {
          const body = (await request.json()) as { ciphertext?: string; iv?: string; version?: number };
          if (!body.ciphertext || !body.iv) {
            return json({ error: "ciphertext and iv required" }, 400);
          }
          const nextVer = (body.version || 0) + 1;
          await env.DB.prepare(
            `INSERT INTO vaults (user_id, ciphertext, iv, version, updated_at)
             VALUES (?, ?, ?, ?, datetime('now'))
             ON CONFLICT(user_id) DO UPDATE SET
               ciphertext = excluded.ciphertext,
               iv = excluded.iv,
               version = excluded.version,
               updated_at = datetime('now')`
          )
            .bind(userId, body.ciphertext, body.iv, nextVer)
            .run();
          return json({ ok: true, version: nextVer, updated_at: new Date().toISOString() });
        }
      }

      if (path === "/api/analytics/ping" && request.method === "POST") {
        const body = (await request.json()) as {
          clientId?: string;
          platform?: string;
          appVersion?: string;
          trackersBlocked?: number;
        };
        const clientId = (body.clientId || "").slice(0, 64);
        const platform = body.platform === "android" ? "android" : "windows";
        const appVersion = (body.appVersion || "0.2.0").slice(0, 24);
        const blocked = Math.max(0, Math.min(100000, Number(body.trackersBlocked || 0)));
        const day = new Date().toISOString().slice(0, 10);

        if (clientId) {
          await env.DB.prepare(
            `INSERT INTO installs (client_id, platform, app_version, last_seen)
             VALUES (?, ?, ?, datetime('now'))
             ON CONFLICT(client_id) DO UPDATE SET
               app_version = excluded.app_version,
               last_seen = datetime('now')`
          )
            .bind(clientId, platform, appVersion)
            .run();
        }

        await env.DB.prepare(
          `INSERT INTO analytics_daily (day, platform, active_count, trackers_blocked)
           VALUES (?, ?, 1, ?)
           ON CONFLICT(day, platform) DO UPDATE SET
             active_count = active_count + 1,
             trackers_blocked = trackers_blocked + excluded.trackers_blocked`
        )
          .bind(day, platform, blocked)
          .run();

        return json({ ok: true });
      }

      if (path === "/api/admin/stats" && request.method === "GET") {
        const adminSecret = request.headers.get("X-Admin-Secret") || "";
        if (!env.ADMIN_SECRET || !safeEqual(adminSecret, env.ADMIN_SECRET)) {
          return json({ error: "Forbidden" }, 403);
        }
        const installs = await env.DB.prepare("SELECT platform, COUNT(*) as count FROM installs GROUP BY platform").all();
        const vaults = await env.DB.prepare("SELECT COUNT(*) as count FROM vaults").first<{ count: number }>();
        const users = await env.DB.prepare("SELECT COUNT(*) as count FROM users").first<{ count: number }>();
        const daily = await env.DB.prepare("SELECT * FROM analytics_daily ORDER BY day DESC LIMIT 14").all();
        return json({
          installs: installs.results,
          vaultCount: vaults?.count || 0,
          userCount: users?.count || 0,
          daily: daily.results,
        });
      }

      return json({ error: "Not found" }, 404);
    } catch (err) {
      return json({ error: String(err) }, 500);
    }
  },
};
