/** Phone features: files read, saved and offered to other apps, and content-free notifications. */
import Constants from "expo-constants";
import { Directory, File, Paths } from "expo-file-system";
import * as Notifications from "expo-notifications";
import * as Sharing from "expo-sharing";
import { Platform } from "react-native";
import type { Session } from "@bragnan/client";
import { openText, type Opened } from "@bragnan/client/edit";
import { ApiError, type components, type Problem } from "@bragnan/sdk";
import { isDemo } from "./demo";

/** The text of one version of a file, or null when it is not UTF-8 (ADR-0110). */
export async function readText(session: Session, id: string, version: number): Promise<Opened | null> {
  const r = await session.fetch(
    `${session.instance.url}/api/v1/files/${encodeURIComponent(id)}/content?version=${version}`,
  );
  if (!r.ok) throw new ApiError(r.status, (await r.json().catch(() => undefined)) as Partial<Problem>);
  return openText(new Uint8Array(await r.arrayBuffer()));
}

/** What a file holds, or null when it is no longer there or is larger than `most`. */
export async function readBytes(session: Session, id: string, most: number): Promise<ArrayBuffer | null> {
  const r = await session.fetch(`${session.instance.url}/api/v1/files/${encodeURIComponent(id)}/content`);
  if (!r.ok || Number(r.headers.get("content-length") ?? 0) > most) return null;
  return r.arrayBuffer();
}

/** Saves a text as a new version of a file, refused when it has changed since `base`. */
export async function saveText(
  session: Session,
  file: { id: string; name: string; base: number },
  text: string,
): Promise<components["schemas"]["FileEntry"]> {
  const q = new URLSearchParams({ name: file.name, replace: file.id, base: String(file.base) });
  const r = await session.fetch(`${session.instance.url}/api/v1/files/upload?${q.toString()}`, {
    method: "POST",
    headers: { "content-type": "application/octet-stream" },
    // The demo answers on this phone, and reads a text as it is.
    body: isDemo(session) ? text : new TextEncoder().encode(text),
  });
  if (!r.ok) throw new ApiError(r.status, (await r.json().catch(() => undefined)) as Partial<Problem>);
  return (await r.json()) as components["schemas"]["FileEntry"];
}

const pictures = new Directory(Paths.cache, "pictures");
let kept = 0;

/** Removes every picture kept on this phone. */
export function forgetPictures(): void {
  if (pictures.exists) pictures.delete();
}

/**
 * Asks the instance for a picture and keeps it on this phone until the app starts again: where it is.
 * `Image` cannot ask for it itself: on Android, React Native 0.88 loses the headers of its address, and with them
 * this phone's access.
 */
export async function keepPicture(session: Session, path: string): Promise<string> {
  // One that starts with `/` is served by the web app itself.
  const r = await session.fetch(`${session.instance.url}${path.startsWith("/") ? path : `/api/v1/${path}`}`);
  if (!r.ok) throw new ApiError(r.status, undefined);
  const bytes = new Uint8Array(await r.arrayBuffer());
  if (kept === 0) forgetPictures();
  pictures.create({ intermediates: true, idempotent: true });
  const file = new File(pictures, String(++kept));
  file.write(bytes);
  return file.uri;
}

/** Downloads a file to the cache and offers it to the phone's apps (open, save, send). */
export async function openFile(session: Session, id: string, name: string): Promise<void> {
  const dest = new File(Paths.cache, name.replace(/[/\\]/g, "_"));
  if (dest.exists) dest.delete();
  if (isDemo(session)) {
    // Nothing to download: the demo has it on this phone.
    const bytes = await readBytes(session, id, Infinity);
    if (!bytes) throw new ApiError(404, undefined);
    dest.write(new Uint8Array(bytes));
    await Sharing.shareAsync(dest.uri);
    return;
  }
  const token = await session.accessToken();
  const file = await File.downloadFileAsync(
    `${session.instance.url}/api/v1/files/${encodeURIComponent(id)}/content?download=true`,
    dest,
    { headers: { authorization: `Bearer ${token}` } },
  );
  await Sharing.shareAsync(file.uri);
}

/** Offers a text as a file to the phone's apps, such as the rows of a table to a spreadsheet. */
export async function shareText(name: string, text: string, mimeType: string): Promise<void> {
  const file = new File(Paths.cache, name.replace(/[\\/:*?"<>|]/g, "-"));
  if (file.exists) file.delete();
  // Spreadsheets take a CSV for the alphabet of the device unless it starts with this mark.
  file.write((mimeType === "text/csv" ? "\ufeff" : "") + text);
  await Sharing.shareAsync(file.uri, { mimeType });
}

/** Offers a picture made here to the phone's apps, its gallery among them. */
export async function sharePicture(uri: string): Promise<void> {
  await Sharing.shareAsync(uri, { mimeType: "image/png", UTI: "public.png" });
}

export type PushState = "on" | "off" | "denied" | "no_build";

/** Asks for permission, gets this phone's Expo push token and registers it with the instance. */
export async function enablePush(session: Session, label: string): Promise<PushState> {
  const extra = Constants.expoConfig?.extra as
    { androidPush?: boolean; eas?: { projectId?: string } } | undefined;
  const projectId = extra?.eas?.projectId;
  if (!projectId || (Platform.OS === "android" && !extra?.androidPush)) return "no_build";
  if (Platform.OS === "android") {
    await Notifications.setNotificationChannelAsync("default", {
      name: "Bragnan",
      importance: Notifications.AndroidImportance.DEFAULT,
    });
  }
  const current = await Notifications.getPermissionsAsync();
  const granted = current.granted || (await Notifications.requestPermissionsAsync()).granted;
  if (!granted) return "denied";
  const { data: token } = await Notifications.getExpoPushTokenAsync({ projectId });
  const r = await session.fetch(`${session.instance.url}/api/v1/notifications/phone`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ token, platform: Platform.OS === "ios" ? "ios" : "android", label }),
  });
  return r.ok ? "on" : "off";
}

export async function disablePush(session: Session): Promise<void> {
  await session.fetch(`${session.instance.url}/api/v1/notifications/phone`, { method: "DELETE" });
}
