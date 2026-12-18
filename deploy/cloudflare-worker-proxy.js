/**
 * Optional Cloudflare Worker reverse proxy for routing a specific upstream
 * provider through Cloudflare's edge instead of your VPS IP.
 *
 * Configure in Cloudflare Worker Settings -> Variables and Secrets:
 *   - UPSTREAM_BASE (Text):   Upstream provider base URL (e.g. https://api.example.com)
 *   - PROXY_SECRET  (Secret): Optional shared secret checked via `x-proxy-secret`
 *
 * See docs/cloudflare-worker-proxy.md for full setup instructions.
 */
export default {
  async fetch(request, env) {
    if (!env.UPSTREAM_BASE) {
      return new Response("Missing UPSTREAM_BASE variable", { status: 500 });
    }
    if (
      env.PROXY_SECRET &&
      request.headers.get("x-proxy-secret") !== env.PROXY_SECRET
    ) {
      return new Response("Unauthorized", { status: 401 });
    }

    const url = new URL(request.url);
    const base = env.UPSTREAM_BASE.trim().replace(/\/+$/, "");
    let path = url.pathname;
    if (base.toLowerCase().endsWith("/v1") && path.startsWith("/v1/")) {
      path = path.slice(3);
    }

    const headers = new Headers(request.headers);
    for (const h of [
      "host",
      "x-proxy-secret",
      "x-forwarded-for",
      "x-forwarded-host",
      "x-forwarded-proto",
      "x-real-ip",
      "true-client-ip",
      "cdn-loop",
    ]) {
      headers.delete(h);
    }
    for (const key of [...headers.keys()]) {
      if (key.toLowerCase().startsWith("cf-")) {
        headers.delete(key);
      }
    }

    const hasBody = request.method !== "GET" && request.method !== "HEAD";
    return fetch(base + path + url.search, {
      method: request.method,
      headers,
      body: hasBody ? request.body : undefined,
      redirect: "manual",
    });
  },
};
