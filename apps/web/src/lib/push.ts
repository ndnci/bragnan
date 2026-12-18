"use client";

/** Web Push in this browser (T-003, W-017): service worker registration and the subscription. */

export type PushSupport = "unsupported" | "insecure" | "denied" | "default" | "granted";

export function pushSupport(): PushSupport {
  if (typeof window === "undefined") return "unsupported";
  if (!("serviceWorker" in navigator) || !("PushManager" in window) || !("Notification" in window))
    return "unsupported";
  if (!window.isSecureContext) return "insecure";
  return Notification.permission as PushSupport;
}

export async function registration(): Promise<ServiceWorkerRegistration> {
  const existing = await navigator.serviceWorker.getRegistration("/");
  return existing ?? navigator.serviceWorker.register("/sw.js", { scope: "/" });
}

export async function currentSubscription(): Promise<PushSubscription | null> {
  if (pushSupport() === "unsupported") return null;
  const reg = await navigator.serviceWorker.getRegistration("/");
  return reg ? reg.pushManager.getSubscription() : null;
}

function fromBase64Url(s: string): Uint8Array<ArrayBuffer> {
  const pad = "=".repeat((4 - (s.length % 4)) % 4);
  const raw = atob((s + pad).replace(/-/g, "+").replace(/_/g, "/"));
  const out = new Uint8Array(new ArrayBuffer(raw.length));
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
  return out;
}

function toBase64Url(buf: ArrayBuffer | null): string {
  if (!buf) return "";
  let s = "";
  for (const b of new Uint8Array(buf)) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export type SubscriptionKeys = { endpoint: string; p256dh: string; auth: string; label: string };

/** A short, non-identifying name for this browser, e.g. "Firefox on Linux". */
export function browserLabel(): string {
  const ua = navigator.userAgent;
  const browser = /Edg\//.test(ua)
    ? "Edge"
    : /Firefox\//.test(ua)
      ? "Firefox"
      : /Chrome\//.test(ua)
        ? "Chrome"
        : /Safari\//.test(ua)
          ? "Safari"
          : "Browser";
  const os = /Android/.test(ua)
    ? "Android"
    : /iPhone|iPad/.test(ua)
      ? "iOS"
      : /Mac OS X/.test(ua)
        ? "macOS"
        : /Windows/.test(ua)
          ? "Windows"
          : /Linux/.test(ua)
            ? "Linux"
            : "";
  return os ? `${browser} · ${os}` : browser;
}

/** Asks for permission (from a click) and subscribes with the instance's VAPID key. */
export async function subscribe(publicKey: string): Promise<SubscriptionKeys> {
  const permission = await Notification.requestPermission();
  if (permission !== "granted") throw new Error("permission");
  const reg = await registration();
  await navigator.serviceWorker.ready;
  const key = fromBase64Url(publicKey);
  // Always a fresh subscription: the server does not know the old one, or the push service may have
  // ended it without telling the browser, which would hand the same dead address back for ever.
  const old = await reg.pushManager.getSubscription();
  if (old) await old.unsubscribe();
  const sub = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
  return {
    endpoint: sub.endpoint,
    p256dh: toBase64Url(sub.getKey("p256dh")),
    auth: toBase64Url(sub.getKey("auth")),
    label: browserLabel(),
  };
}

/** How the server names this browser's endpoint in the list of devices (`PushDevice.fingerprint`). */
export async function fingerprint(endpoint: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(endpoint));
  return Array.from(new Uint8Array(digest).slice(0, 16), (b) => b.toString(16).padStart(2, "0")).join("");
}

/** Calls back with the id of each notification this browser's service worker receives. */
export function onPushArrived(callback: (id: string) => void): () => void {
  if (typeof navigator === "undefined" || !("serviceWorker" in navigator)) return () => {};
  const listen = (e: MessageEvent) => {
    const data = e.data as { type?: string; id?: string } | null;
    if (data?.type === "bragnan:push" && typeof data.id === "string") callback(data.id);
  };
  navigator.serviceWorker.addEventListener("message", listen);
  return () => navigator.serviceWorker.removeEventListener("message", listen);
}

/** Removes this browser's subscription; returns its endpoint so the server can forget it. */
export async function unsubscribe(): Promise<string | null> {
  const sub = await currentSubscription();
  if (!sub) return null;
  const endpoint = sub.endpoint;
  await sub.unsubscribe();
  return endpoint;
}
