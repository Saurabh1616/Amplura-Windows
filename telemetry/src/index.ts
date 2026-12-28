export interface Env {
  DB: D1Database;
  ADMIN_TOKEN: string;
  ALLOWED_ORIGIN?: string;
  GITHUB_REPO?: string;
}

interface HeartbeatPayload {
  install_id: string;
  version: string;
  arch: "x64" | "arm64";
  os: "win10" | "win11" | "other";
}

const UUID_V4_RE =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const VERSION_RE = /^\d{1,5}\.\d{1,5}\.\d{1,5}$/;
const ALLOWED_ARCH = new Set(["x64", "arm64"]);
const ALLOWED_OS = new Set(["win10", "win11", "other"]);

function utcDate(offsetDays = 0): string {
  const d = new Date();
  d.setUTCDate(d.getUTCDate() + offsetDays);
  return d.toISOString().slice(0, 10);
}

function corsHeaders(env: Env): HeadersInit {
  return {
    "Access-Control-Allow-Origin": env.ALLOWED_ORIGIN || "*",
    "Access-Control-Allow-Methods": "GET, POST, DELETE, OPTIONS",
    "Access-Control-Allow-Headers": "Content-Type, Authorization",
    "Access-Control-Max-Age": "86400",
  };
}

function json(data: unknown, status: number, env: Env): Response {
  return new Response(JSON.stringify(data, null, 2), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
      ...corsHeaders(env),
    },
  });
}

function parseHeartbeat(raw: unknown): HeartbeatPayload | null {
  if (!raw || typeof raw !== "object") return null;
  const obj = raw as Record<string, unknown>;
  const install_id = typeof obj.install_id === "string" ? obj.install_id.trim().toLowerCase() : "";
  const version = typeof obj.version === "string" ? obj.version.trim().replace(/^v/i, "") : "";
  const arch = typeof obj.arch === "string" ? obj.arch.trim().toLowerCase() : "";
  const os = typeof obj.os === "string" ? obj.os.trim().toLowerCase() : "";

  if (!UUID_V4_RE.test(install_id)) return null;
  if (!VERSION_RE.test(version)) return null;
  if (!ALLOWED_ARCH.has(arch)) return null;
  if (!ALLOWED_OS.has(os)) return null;

  return {
    install_id,
    version,
    arch: arch as HeartbeatPayload["arch"],
    os: os as HeartbeatPayload["os"],
  };
}

function timingSafeEqual(a: string, b: string): boolean {
  const enc = new TextEncoder();
  const ab = enc.encode(a);
  const bb = enc.encode(b);
  if (ab.length !== bb.length) return false;
  let diff = 0;
  for (let i = 0; i < ab.length; i++) diff |= ab[i] ^ bb[i];
  return diff === 0;
}

function isAuthorized(request: Request, env: Env): boolean {
  if (!env.ADMIN_TOKEN || env.ADMIN_TOKEN.length < 16) return false;
  const header = request.headers.get("Authorization") || "";
  const match = /^Bearer\s+(.+)$/i.exec(header);
  return match ? timingSafeEqual(match[1].trim(), env.ADMIN_TOKEN) : false;
}

function compareSemver(a: string, b: string): number {
  const pa = a.replace(/^v/i, "").split(".").map((n) => parseInt(n, 10) || 0);
  const pb = b.replace(/^v/i, "").split(".").map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < 3; i++) {
    if ((pa[i] || 0) !== (pb[i] || 0)) return (pa[i] || 0) - (pb[i] || 0);
  }
  return 0;
}

async function fetchLatestVersion(repo: string): Promise<string | null> {
  try {
    const res = await fetch(`https://api.github.com/repos/${repo}/releases?per_page=10`, {
      headers: {
        "User-Agent": "Amplura-Telemetry-Worker",
        Accept: "application/vnd.github+json",
      },
    });
    if (!res.ok) return null;
    const releases = (await res.json()) as Array<{ tag_name?: string; draft?: boolean }>;
    let best: string | null = null;
    for (const r of releases) {
      if (r.draft || !r.tag_name) continue;
      const v = r.tag_name.replace(/^v/i, "");
      if (!VERSION_RE.test(v)) continue;
      if (!best || compareSemver(v, best) > 0) best = v;
    }
    return best;
  } catch {
    return null;
  }
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);

    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: corsHeaders(env) });
    }

    if (url.pathname === "/health" && request.method === "GET") {
      return json({ ok: true }, 200, env);
    }

    // Opt-in anonymous heartbeat.
    // Explicitly ignores IP headers (CF-Connecting-IP, X-Forwarded-For), User-Agent, cookies, etc.
    if (url.pathname === "/heartbeat" && request.method === "POST") {
      const contentLength = Number(request.headers.get("Content-Length") || "0");
      if (contentLength > 1024) {
        return json({ error: "payload_too_large" }, 413, env);
      }

      let raw: unknown;
      try {
        const text = await request.text();
        if (text.length > 1024) return json({ error: "payload_too_large" }, 413, env);
        raw = JSON.parse(text);
      } catch {
        return json({ error: "invalid_json" }, 400, env);
      }

      const payload = parseHeartbeat(raw);
      if (!payload) {
        return json({ error: "invalid_payload" }, 400, env);
      }

      const today = utcDate(0);
      const existing = await env.DB.prepare(
        "SELECT current_version FROM installs WHERE install_id = ?"
      )
        .bind(payload.install_id)
        .first<{ current_version: string }>();

      if (!existing) {
        await env.DB.prepare(
          `INSERT INTO installs (install_id, first_version, current_version, arch, os, first_seen, last_seen)
           VALUES (?, ?, ?, ?, ?, ?, ?)`
        )
          .bind(
            payload.install_id,
            payload.version,
            payload.version,
            payload.arch,
            payload.os,
            today,
            today
          )
          .run();
      } else if (existing.current_version !== payload.version) {
        await env.DB.prepare(
          `UPDATE installs
           SET previous_version = ?, current_version = ?, arch = ?, os = ?, last_seen = ?, updated_at = ?
           WHERE install_id = ?`
        )
          .bind(
            existing.current_version,
            payload.version,
            payload.arch,
            payload.os,
            today,
            today,
            payload.install_id
          )
          .run();
      } else {
        await env.DB.prepare(
          `UPDATE installs
           SET arch = ?, os = ?, last_seen = ?
           WHERE install_id = ?`
        )
          .bind(payload.arch, payload.os, today, payload.install_id)
          .run();
      }

      return new Response(null, { status: 204, headers: corsHeaders(env) });
    }

    // Allows any user to delete their own anonymous installation ID record if they wish.
    if (url.pathname.startsWith("/install/") && request.method === "DELETE") {
      const id = url.pathname.slice("/install/".length).trim().toLowerCase();
      if (!UUID_V4_RE.test(id)) return json({ error: "invalid_id" }, 400, env);
      await env.DB.prepare("DELETE FROM installs WHERE install_id = ?").bind(id).run();
      return new Response(null, { status: 204, headers: corsHeaders(env) });
    }

    // Private admin aggregate stats endpoint (requires Authorization: Bearer <ADMIN_TOKEN>).
    if (url.pathname === "/stats" && request.method === "GET") {
      if (!isAuthorized(request, env)) {
        return json({ error: "unauthorized" }, 401, env);
      }

      const d7 = utcDate(-7);
      const d30 = utcDate(-30);
      const latestParam = url.searchParams.get("latest")?.trim().replace(/^v/i, "");
      const repo = env.GITHUB_REPO || "Saurabh1616/Amplura-Windows";
      const latestVersion =
        latestParam && VERSION_RE.test(latestParam)
          ? latestParam
          : await fetchLatestVersion(repo);

      const [totals, versions, arches, oses, upgraded] = await Promise.all([
        env.DB.prepare(
          `SELECT
             COUNT(*) AS total_opted_in,
             SUM(CASE WHEN last_seen >= ? THEN 1 ELSE 0 END) AS active_7d,
             SUM(CASE WHEN last_seen >= ? THEN 1 ELSE 0 END) AS active_30d
           FROM installs`
        )
          .bind(d7, d30)
          .first<{ total_opted_in: number; active_7d: number | null; active_30d: number | null }>(),
        env.DB.prepare(
          `SELECT current_version AS version, COUNT(*) AS count
           FROM installs
           WHERE last_seen >= ?
           GROUP BY current_version
           ORDER BY count DESC, current_version DESC`
        )
          .bind(d30)
          .all<{ version: string; count: number }>(),
        env.DB.prepare(
          `SELECT arch, COUNT(*) AS count
           FROM installs
           WHERE last_seen >= ?
           GROUP BY arch
           ORDER BY count DESC`
        )
          .bind(d30)
          .all<{ arch: string; count: number }>(),
        env.DB.prepare(
          `SELECT os, COUNT(*) AS count
           FROM installs
           WHERE last_seen >= ?
           GROUP BY os
           ORDER BY count DESC`
        )
          .bind(d30)
          .all<{ os: string; count: number }>(),
        env.DB.prepare(
          `SELECT COUNT(*) AS count
           FROM installs
           WHERE last_seen >= ? AND previous_version IS NOT NULL AND previous_version != current_version`
        )
          .bind(d30)
          .first<{ count: number }>(),
      ]);

      const active30d = totals?.active_30d ?? 0;
      const versionRows = versions.results ?? [];
      const fallbackLatest = versionRows
        .map((r) => r.version)
        .sort((a, b) => compareSemver(b, a))[0] ?? null;
      const resolvedLatest = latestVersion || fallbackLatest;
      const onLatest = resolvedLatest
        ? versionRows.find((r) => r.version === resolvedLatest)?.count ?? 0
        : 0;
      const ratePercent = active30d > 0 ? Math.round((onLatest / active30d) * 1000) / 10 : 0;

      return json(
        {
          generated_at: new Date().toISOString(),
          window_days: { short: 7, active: 30 },
          total_opted_in: totals?.total_opted_in ?? 0,
          active_7d: totals?.active_7d ?? 0,
          active_30d: active30d,
          version_distribution: versionRows,
          arch_distribution: arches.results ?? [],
          os_distribution: oses.results ?? [],
          update_adoption: {
            latest_version: resolvedLatest,
            on_latest: onLatest,
            total_active_30d: active30d,
            rate_percent: ratePercent,
            upgraded_from_older: upgraded?.count ?? 0,
          },
        },
        200,
        env
      );
    }

    return json({ error: "not_found" }, 404, env);
  },
};
