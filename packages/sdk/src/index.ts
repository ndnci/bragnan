// Bragnan API client. Types are generated from the server's OpenAPI document (`make sdk-generate`);
// do not edit `schema.d.ts` by hand.
import createClient, { type Middleware } from "openapi-fetch";
import type { components, paths } from "./schema";

export type { components, paths };
export type Schemas = components["schemas"];
export type Problem = Schemas["Problem"];
export type Me = Schemas["MeDto"];

export const CSRF_COOKIE = "bragnan_csrf";
export const CSRF_HEADER = "x-csrf-token";

/** Error thrown for non-2xx responses, carrying the RFC 9457 problem body when present. */
export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly fields: { field: string; code: string }[];
  /** What is full, when that is why it was refused (ADR-0142). */
  readonly blocked: Problem["blocked"];
  /** Seconds before the next try is accepted, when the server said it. */
  readonly retryAfter: number | null;

  constructor(status: number, problem: Partial<Problem> | undefined) {
    super(problem?.title ?? `HTTP ${status}`);
    this.name = "ApiError";
    this.status = status;
    // Without a body of ours, a proxy in front answered: Cloudflare refuses an upload over 100 MB itself.
    this.code =
      problem?.code ?? (status === 0 ? "network" : status === 413 ? "payload_too_large" : "generic");
    this.fields = problem?.fields ?? [];
    this.blocked = problem?.blocked ?? null;
    this.retryAfter = problem?.retry_after ?? null;
  }
}

export interface ClientOptions {
  /** Base URL of the instance. Empty string = same origin (web app behind the reverse proxy). */
  baseUrl?: string;
  /** Bearer token for non-browser clients (mobile, extension, CLI). */
  token?: () => string | null | undefined;
  fetch?: typeof fetch;
}

function readCookie(name: string): string | undefined {
  if (typeof document === "undefined") return undefined;
  const match = document.cookie.split("; ").find((c) => c.startsWith(`${name}=`));
  return match ? decodeURIComponent(match.slice(name.length + 1)) : undefined;
}

const SAFE_METHODS = new Set(["GET", "HEAD", "OPTIONS"]);

export function createBragnanClient(options: ClientOptions = {}) {
  const client = createClient<paths>({
    baseUrl: options.baseUrl ?? "",
    credentials: "include",
    // Looked up on each call, not when the client is made: the static demo answers by replacing
    // `fetch` once the page has loaded (ADR-0047).
    fetch: options.fetch ?? ((request: Request) => globalThis.fetch(request)),
  });
  const auth: Middleware = {
    onRequest({ request }) {
      const token = options.token?.();
      if (token) {
        request.headers.set("authorization", `Bearer ${token}`);
      } else if (!SAFE_METHODS.has(request.method)) {
        const csrf = readCookie(CSRF_COOKIE);
        if (csrf) request.headers.set(CSRF_HEADER, csrf);
      }
      return request;
    },
  };
  client.use(auth);
  return client;
}

export type BragnanClient = ReturnType<typeof createBragnanClient>;

/** Unwraps an openapi-fetch result, throwing `ApiError` on failure. */
export async function unwrap<T>(
  promise: Promise<{ data?: T; error?: unknown; response: Response }>,
): Promise<T> {
  let result: { data?: T; error?: unknown; response: Response };
  try {
    result = await promise;
  } catch {
    throw new ApiError(0, undefined);
  }
  if (!result.response.ok) {
    throw new ApiError(result.response.status, result.error as Partial<Problem> | undefined);
  }
  return result.data as T;
}

export * from "./pairing";
export * from "./passkeys";
