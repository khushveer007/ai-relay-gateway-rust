# Routing a Provider Through a Cloudflare Worker Proxy

Some upstream AI relays restrict, geo-block, or rate-limit shared cloud VPS IP ranges (for example, Oracle Cloud or other datacenter ranges). Because each provider in AI Relay Gateway has its own **Upstream base URL** and **Custom HTTP headers**, you can route a single provider through a lightweight Cloudflare Worker without changing your VPS networking or affecting any other providers.

## How It Works

```text
Request:  Client -> AI Relay Gateway -> Cloudflare Worker -> Upstream Provider
Response: Upstream Provider -> Cloudflare Worker -> AI Relay Gateway -> Client
```

- **Streaming, token counts, prompt caching, and cost capture** work identically: the Worker streams request and response bodies directly without buffering or modifying payloads.
- **API keys stay encrypted** in your gateway's SQLite database; the Worker only forwards incoming headers after checking an optional shared secret (`x-proxy-secret`).
- **Cloudflare Workers Free tier notes**:
  - **100,000 requests/day** counted per HTTP request (not per token or SSE chunk).
  - Up to **100 MB** request body size (the gateway's own default limit is 64 MiB).
  - Waiting on upstream I/O and streaming chunks does not count toward the 10 ms CPU time limit.
  - Only avoid long non-streaming requests where the upstream sends zero bytes for ~100 seconds (Cloudflare idle timeout).

## Setup

### 1. Copy the provider's current URL

In the AI Relay Gateway dashboard, open **Providers**, edit the provider, and copy its current **Upstream base URL**.

### 2. Deploy the Cloudflare Worker

1. Log in to [dash.cloudflare.com](https://dash.cloudflare.com) -> **Compute (Workers)** -> **Workers & Pages**.
2. Click **Create** -> **Start with Hello World!**, give the Worker a name (for example `provider-proxy`), and click **Deploy**.
3. Click **Edit code**, replace `worker.js` with the contents of [`deploy/cloudflare-worker-proxy.js`](../deploy/cloudflare-worker-proxy.js), and click **Deploy**.

### 3. Configure Worker variables

Open the Worker's **Settings** -> **Variables and Secrets** -> **Add**:

| Type | Variable name | Value |
| --- | --- | --- |
| `Text` | `UPSTREAM_BASE` | The provider's real base URL from Step 1 (must start with `https://`, no quotes) |
| `Secret` | `PROXY_SECRET` | A random shared secret (for example `proxy-secret-change-me`) so others cannot use your Worker |

Click **Deploy** to apply the variables, then copy your Worker URL (`https://<worker-name>.<your-subdomain>.workers.dev`).

> Opening the Worker URL directly in a browser should return `Unauthorized`, confirming it is live and protected by `PROXY_SECRET`.
>
> Cloudflare may display a notice saying *"Update your Wrangler configuration with these changes to keep deployments in sync."* You can safely ignore that if you edit the Worker directly in the Cloudflare dashboard rather than deploying with Wrangler CLI.

### 4. Update the provider in AI Relay Gateway

1. In the dashboard, go to **Providers** and edit the provider.
2. Set **Upstream base URL** to your Worker URL (`https://<worker-name>.<your-subdomain>.workers.dev`).
3. Under **Custom HTTP headers**, add:
   ```text
   x-proxy-secret: <your PROXY_SECRET value>
   ```
4. Click **Test** to verify connectivity, then click **Save**.
