interface Env {
  ASSETS: {
    fetch(request: Request): Promise<Response>;
  };
}

// SHA-256 of the inline no-flash theme script shared by index.html and 404.html.
// If it changes, hash the built script body with HTML's LF newline normalization.
const THEME_SCRIPT_HASH = "'sha256-Mw8dzzmgi+g31kdVd6ybmYOQSHQSUDNIgwmrQ6XgZOQ='";

const CONTENT_SECURITY_POLICY = [
  "default-src 'self'",
  `script-src 'self' ${THEME_SCRIPT_HASH}`,
  // Inline style attributes carry CSS custom properties for the preview UI.
  "style-src 'self' 'unsafe-inline'",
  "img-src 'self' data:",
  "font-src 'self'",
  "connect-src 'self'",
  "object-src 'none'",
  "base-uri 'self'",
  "form-action 'self'",
  "frame-ancestors 'none'",
  "upgrade-insecure-requests",
].join("; ");

const SECURITY_HEADERS: Record<string, string> = {
  "Content-Security-Policy": CONTENT_SECURITY_POLICY,
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "strict-origin-when-cross-origin",
  "X-Frame-Options": "DENY",
  "Permissions-Policy": "camera=(), microphone=(), geolocation=()",
  "Cross-Origin-Opener-Policy": "same-origin",
  "Strict-Transport-Security": "max-age=31536000",
};

const SAFE_ZIP_FILENAME = /^[A-Za-z0-9._-]+\.zip$/;

function cacheControlFor(pathname: string, contentType: string | null): string | null {
  // Vite's content-hashed bundles never change at a given URL.
  if (pathname.startsWith("/_app/")) return "public, max-age=31536000, immutable";
  if (pathname.startsWith("/downloads/")) {
    return pathname.endsWith(".zip") ? "public, max-age=3600" : "public, max-age=300";
  }
  if (pathname.startsWith("/assets/") || pathname === "/favicon.ico") return "public, max-age=86400";
  if (contentType?.includes("text/html")) return "public, max-age=0, must-revalidate";
  return null;
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);

    const headers = new Headers(SECURITY_HEADERS);
    if (url.hostname === "www.windows-apps.co.uk") {
      url.protocol = "https:";
      url.hostname = "windows-apps.co.uk";
      url.port = "";
      headers.set("Location", url.href);
      return new Response(null, { status: 301, headers });
    }

    const response = await env.ASSETS.fetch(request);
    const assetHeaders = new Headers(response.headers);
    headers.forEach((value, name) => assetHeaders.set(name, value));

    if (response.ok || response.status === 304) {
      const cacheControl = cacheControlFor(url.pathname, assetHeaders.get("Content-Type"));
      if (cacheControl) assetHeaders.set("Cache-Control", cacheControl);
      if (url.pathname.startsWith("/downloads/") && url.pathname.endsWith(".zip")) {
        const filename = url.pathname.slice(url.pathname.lastIndexOf("/") + 1);
        if (SAFE_ZIP_FILENAME.test(filename)) {
          assetHeaders.set("Content-Disposition", `attachment; filename="${filename}"`);
        }
      }
    } else if (response.status === 404) {
      assetHeaders.set("Cache-Control", "no-store");
    }

    return new Response(request.method === "HEAD" ? null : response.body, {
      status: response.status,
      statusText: response.statusText,
      headers: assetHeaders,
    });
  },
};
