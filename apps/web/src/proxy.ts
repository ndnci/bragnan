import { NextResponse, type NextRequest } from "next/server";
import { PAGE, STREETS } from "@bragnan/maps";
import { elsewhere, hostName, redirectTarget } from "@/lib/hostRedirect";
import { embedFrame } from "@/lib/embedFrames";
import { playerFrames } from "@/lib/playerFrames";
import { checkFrame } from "@/lib/robotCheckFrame";

const apiUrl = process.env.BRAGNAN_API_URL ?? "http://127.0.0.1:8080";

/**
 * Content-Security-Policy for every page, with a fresh nonce per request: only scripts that carry
 * it (Next.js's own, and the colour-scheme script) run, so injected markup cannot run code.
 * Styles allow inline: Mantine sets CSS variables through style attributes, which nonces cannot
 * cover. The API sets its own, stricter policy on its responses.
 *
 * A page asked on an extra domain of the instance goes to the main one first (lib/hostRedirect), but for the root of a domain
 * that opens a page of its own.
 */
export async function proxy(request: NextRequest) {
  const host = hostName(request.headers.get("host"));
  // What a domain of its own opens, in the place of the home screen.
  let page: URL | null = null;
  if (host) {
    const there = await elsewhere(host, apiUrl);
    if (there?.page && request.nextUrl.pathname === "/") {
      page = request.nextUrl.clone();
      page.pathname = `/page/${there.page}`;
    }
    const target =
      there && !page ? redirectTarget(there.main, request.nextUrl.pathname + request.nextUrl.search) : null;
    if (target && new URL(target).hostname !== host) {
      // 301 for reads; 308 keeps the method and body of anything else.
      const status = request.method === "GET" || request.method === "HEAD" ? 301 : 308;
      return NextResponse.redirect(target, status);
    }
  }
  // The worker that listens for the phrase (ADR-0146) runs WebAssembly, which no page may: a policy of its
  // own lets it, and lets it reach nothing but its files.
  if (/^\/wake\/[^/]+\/worker\.js$/.test(request.nextUrl.pathname)) {
    const response = NextResponse.next();
    response.headers.set(
      "content-security-policy",
      "default-src 'none'; script-src 'wasm-unsafe-eval'; connect-src 'self'; frame-ancestors 'none'",
    );
    return response;
  }
  // The page of the phone app that listens for it: its script, that worker, and nothing else.
  if (request.nextUrl.pathname === "/wake/phone.html") {
    const response = NextResponse.next();
    response.headers.set(
      "content-security-policy",
      "default-src 'none'; script-src 'self'; worker-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
    );
    return response;
  }
  // The page on which the phone app draws a terminal of the server (ADR-0263): the app gives it everything, and it
  // may reach nothing. xterm.js writes the styles of its lines.
  if (request.nextUrl.pathname === "/terminal/phone.html") {
    const response = NextResponse.next();
    response.headers.set(
      "content-security-policy",
      "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
    );
    return response;
  }
  // The page of the streets of a map (ADR-0280), in a frame of an answer or in the phone app: its script, and the one
  // service its streets come from.
  if (request.nextUrl.pathname === PAGE) {
    const response = NextResponse.next();
    response.headers.set(
      "content-security-policy",
      `default-src 'none'; script-src 'self'; worker-src 'self'; style-src 'self' 'unsafe-inline'; img-src data: blob:; connect-src ${STREETS.origin}; frame-ancestors 'self'; base-uri 'none'; form-action 'none'`,
    );
    return response;
  }
  // The check against robots of an outside service, shown in a frame of the sign-in page and of its setting.
  if (request.nextUrl.pathname === "/robot-check") {
    const page = checkFrame(request.nextUrl.searchParams, btoa(crypto.randomUUID()));
    if (!page) return new NextResponse(null, { status: 404 });
    return new NextResponse(page.html, {
      headers: {
        "content-type": "text/html; charset=utf-8",
        "content-security-policy": page.csp,
        "cache-control": "no-store",
        // The services check for which site they are asked.
        "referrer-policy": "strict-origin-when-cross-origin",
        "x-content-type-options": "nosniff",
        "x-frame-options": "SAMEORIGIN",
      },
    });
  }
  const nonce = btoa(crypto.randomUUID());
  // What holds a site or some code on a page (ADR-0295), away from the app.
  const frame = embedFrame(request.nextUrl.pathname, nonce);
  if (frame)
    return new NextResponse(frame.html, {
      headers: {
        "content-type": "text/html; charset=utf-8",
        "content-security-policy": frame.csp,
        "cache-control": "no-store",
        // YouTube refuses to play for a page that does not say its address (error 153); the path is never said.
        "referrer-policy": "strict-origin-when-cross-origin",
        "x-content-type-options": "nosniff",
        "x-frame-options": "SAMEORIGIN",
      },
    });
  const dev = process.env.NODE_ENV === "development";
  const csp = [
    "default-src 'self'",
    // React needs eval in development only, to rebuild server error stacks.
    `script-src 'self' 'nonce-${nonce}' 'strict-dynamic'${dev ? " 'unsafe-eval'" : ""}`,
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' blob: data:",
    "media-src 'self' blob:",
    "font-src 'self'",
    // The pictures inside a 3D model are read from the page's own memory (ADR-0112).
    "connect-src 'self' blob:",
    // File previews come from the API on the same origin; the players of other platforms are those of the
    // contract (ADR-0180), opened by a click.
    ["frame-src 'self'", ...(await playerFrames(apiUrl))].join(" "),
    "worker-src 'self'",
    "manifest-src 'self'",
    "object-src 'none'",
    "base-uri 'self'",
    "form-action 'self'",
    "frame-ancestors 'none'",
  ].join("; ");

  const headers = new Headers(request.headers);
  headers.set("x-nonce", nonce);
  // Which address was asked for: a layout is not told, and signing in comes back to it.
  headers.set("x-bragnan-path", request.nextUrl.pathname + request.nextUrl.search);
  headers.set("content-security-policy", csp);
  const response = page
    ? NextResponse.rewrite(page, { request: { headers } })
    : NextResponse.next({ request: { headers } });
  response.headers.set("content-security-policy", csp);
  return response;
}

export const config = {
  matcher: [
    {
      // Pages only: not the API, static assets, the photos behind pages (a page can have a domain of its own), the service worker or probes.
      source:
        "/((?!api|_next/static|_next/image|backgrounds/|favicon.ico|sw.js|manifest.webmanifest|healthz|readyz|\\.well-known).*)",
      missing: [
        { type: "header", key: "next-router-prefetch" },
        { type: "header", key: "purpose", value: "prefetch" },
      ],
    },
  ],
};
