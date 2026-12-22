/**
 * Phone features: talking (recording, then the instance's speech-to-text), reading answers aloud,
 * files in and out, and content-free notifications. Audio is never kept on the phone.
 */
import {
  createAudioPlayer,
  requestRecordingPermissionsAsync,
  setAudioModeAsync,
  type AudioRecorder,
} from "expo-audio";
import Constants from "expo-constants";
import * as DocumentPicker from "expo-document-picker";
import { File, Paths } from "expo-file-system";
import * as Notifications from "expo-notifications";
import * as Sharing from "expo-sharing";
import * as Speech from "expo-speech";
import { Platform } from "react-native";
import type { Session } from "@bragnan/client";
import { openText, type Opened } from "@bragnan/client/edit";
import { ApiError, type components, type Problem } from "@bragnan/sdk";

export async function startRecording(recorder: AudioRecorder): Promise<boolean> {
  if (!(await requestRecordingPermissionsAsync()).granted) return false;
  await setAudioModeAsync({ allowsRecording: true, playsInSilentMode: true });
  await recorder.prepareToRecordAsync();
  recorder.record();
  return true;
}

/** Stops, sends the recording to the instance and returns the text; the file is deleted. */
export async function transcribe(
  recorder: AudioRecorder,
  session: Session,
  language: string,
): Promise<string> {
  await recorder.stop();
  await setAudioModeAsync({ allowsRecording: false, playsInSilentMode: true });
  const uri = recorder.uri;
  if (!uri) return "";
  const file = new File(uri);
  try {
    const r = await session.fetch(
      `${session.instance.url}/api/v1/voice/transcribe?language=${encodeURIComponent(language)}`,
      { method: "POST", headers: { "content-type": "audio/mp4" }, body: await file.bytes() },
    );
    if (!r.ok) throw new Error(`transcribe ${r.status}`);
    return ((await r.json()) as { text?: string }).text?.trim() ?? "";
  } finally {
    if (file.exists) file.delete();
  }
}

/** Reads an answer aloud: with this phone's speech, or the instance's voice (local or provider). */
export async function speak(
  text: string,
  mode: string,
  session: Session,
  language: string,
  rate: number,
): Promise<void> {
  if (mode === "system") {
    Speech.stop();
    Speech.speak(text, { language, rate });
    return;
  }
  const r = await session.fetch(`${session.instance.url}/api/v1/voice/speak`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ text, language }),
  });
  if (!r.ok) return;
  const out = new File(Paths.cache, `reply-${Date.now()}.audio`);
  out.write(new Uint8Array(await r.arrayBuffer()));
  const player = createAudioPlayer(out.uri);
  player.addListener("playbackStatusUpdate", (s) => {
    if (s.didJustFinish) {
      player.remove();
      if (out.exists) out.delete();
    }
  });
  player.play();
}

/** Picks a file on the phone and uploads it to the folder. */
export async function upload(session: Session, folderId: string | null): Promise<string | null> {
  const picked = await DocumentPicker.getDocumentAsync({ copyToCacheDirectory: true, multiple: false });
  const asset = picked.canceled ? undefined : picked.assets[0];
  if (!asset) return null;
  const file = new File(asset.uri);
  const q = new URLSearchParams({ name: asset.name });
  if (folderId) q.set("folder_id", folderId);
  try {
    const r = await session.fetch(`${session.instance.url}/api/v1/files/upload?${q.toString()}`, {
      method: "POST",
      headers: { "content-type": "application/octet-stream" },
      body: await file.bytes(),
    });
    if (!r.ok) throw new ApiError(r.status, (await r.json().catch(() => undefined)) as Partial<Problem>);
    return asset.name;
  } finally {
    if (file.exists) file.delete();
  }
}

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
    body: new TextEncoder().encode(text),
  });
  if (!r.ok) throw new ApiError(r.status, (await r.json().catch(() => undefined)) as Partial<Problem>);
  return (await r.json()) as components["schemas"]["FileEntry"];
}

/** Downloads a file to the cache and offers it to the phone's apps (open, save, send). */
export async function openFile(session: Session, id: string, name: string): Promise<void> {
  const token = await session.accessToken();
  const dest = new File(Paths.cache, name.replace(/[/\\]/g, "_"));
  if (dest.exists) dest.delete();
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

export type PushState = "on" | "off" | "denied" | "no_build";

/** Asks for permission, gets this phone's Expo push token and registers it with the instance. */
export async function enablePush(session: Session, label: string): Promise<PushState> {
  const projectId = (Constants.expoConfig?.extra as { eas?: { projectId?: string } } | undefined)?.eas
    ?.projectId;
  if (!projectId) return "no_build";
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
