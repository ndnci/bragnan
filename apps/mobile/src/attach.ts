/** Files of the phone that go with a message: picked, photographed or pasted, then uploaded. */
import * as DocumentPicker from "expo-document-picker";
import { File, Paths } from "expo-file-system";
import * as ImagePicker from "expo-image-picker";
import { Alert, Platform } from "react-native";
import type { Session } from "@bragnan/client";
import type { FileLike } from "@bragnan/client/draft";
import { scanPdf } from "@bragnan/client/scan";
import { isDemo } from "./demo";
import { ApiError, type Problem, type Schemas } from "@bragnan/sdk";

/** A copy of what was picked, in the app's cache, until it is sent or taken away. */
export interface PhoneFile extends FileLike {
  uri: string;
}

const two = (n: number) => String(n).padStart(2, "0");

/** A picture the camera gave no name to, by its date. */
function named(type: string, now = new Date()): string {
  const day = `${now.getFullYear()}-${two(now.getMonth() + 1)}-${two(now.getDate())}`;
  const ext = type.split("/")[1]?.replace("jpeg", "jpg").replace("quicktime", "mov") ?? "jpg";
  return `${day} ${two(now.getHours())}.${two(now.getMinutes())}.${two(now.getSeconds())}.${ext}`;
}

function ofPictures(picked: ImagePicker.ImagePickerResult): PhoneFile[] {
  return (picked.assets ?? []).map((a) => {
    const type = a.mimeType ?? (a.type === "video" ? "video/mp4" : "image/jpeg");
    const file = new File(a.uri);
    return {
      uri: a.uri,
      name: a.fileName ?? named(type),
      type,
      size: a.fileSize ?? file.size ?? 0,
      lastModified: file.modificationTime ?? 0,
    };
  });
}

/** Pictures and videos of the phone. The system shows them: the app sees only those that are chosen. */
export async function pickPhotos(): Promise<PhoneFile[]> {
  return ofPictures(
    await ImagePicker.launchImageLibraryAsync({
      mediaTypes: ["images", "videos"],
      allowsMultipleSelection: true,
      orderedSelection: true,
      // An iPhone's HEIC pictures become JPEG, which every model reads.
      preferredAssetRepresentationMode: ImagePicker.UIImagePickerPreferredAssetRepresentationMode.Compatible,
      quality: 0.9,
    }),
  );
}

/** A picture taken now; null when the camera is not allowed. */
export async function takePicture(): Promise<PhoneFile[] | null> {
  if (!(await ImagePicker.requestCameraPermissionsAsync()).granted) return null;
  return ofPictures(await ImagePicker.launchCameraAsync({ mediaTypes: ["images"], quality: 0.9 }));
}

/** The words of [`scanPages`], in the person's language. */
export interface ScanWords {
  /** The title of the question asked after each page. */
  taken: (pages: number) => string;
  another: string;
  done: string;
  /** The name of the document, without its ending. */
  name: string;
}

/** What a document made of photos may weigh, under what Bragnan reads of one (`MAX_INPUT_BYTES`). */
const MAX_SCAN_BYTES = 24 * 1024 * 1024;

/** Whether to photograph another page. */
const another = (pages: number, words: ScanWords): Promise<boolean> =>
  new Promise((resolve) =>
    Alert.alert(
      words.taken(pages),
      undefined,
      [
        { text: words.another, onPress: () => resolve(true) },
        { text: words.done, style: "cancel", onPress: () => resolve(false) },
      ],
      { cancelable: false },
    ),
  );

/** Photographs a paper document page by page, as one PDF; null when the camera is not allowed. */
export async function scanPages(words: ScanWords): Promise<PhoneFile[] | null> {
  if (!(await ImagePicker.requestCameraPermissionsAsync()).granted) return null;
  const pages: Uint8Array[] = [];
  let weight = 0;
  do {
    // Enough to read small print, and light enough for many pages.
    const taken = ofPictures(await ImagePicker.launchCameraAsync({ mediaTypes: ["images"], quality: 0.5 }));
    const photo = taken[0];
    if (!photo) break;
    const bytes = await new File(photo.uri).bytes();
    forget(taken);
    pages.push(bytes);
    weight += bytes.length;
  } while (weight < MAX_SCAN_BYTES * 0.8 && (await another(pages.length, words)));
  if (pages.length === 0) return [];
  const file = new File(Paths.cache, `scan-${Date.now()}.pdf`);
  file.write(scanPdf(pages));
  return [
    {
      uri: file.uri,
      name: `${words.name}.pdf`,
      type: "application/pdf",
      size: file.size ?? 0,
      lastModified: Date.now(),
    },
  ];
}

export async function pickFiles(multiple = true): Promise<PhoneFile[]> {
  // On Android the picker would put its copies where Expo Go does not let the app read them.
  const ours = Platform.OS === "android";
  const picked = await DocumentPicker.getDocumentAsync({ copyToCacheDirectory: !ours, multiple });
  return Promise.all(
    (picked.assets ?? []).map(async (a, i) => {
      let uri = a.uri;
      if (ours) {
        const copy = new File(Paths.cache, `picked-${Date.now()}-${i}`);
        await new File(a.uri).copy(copy);
        uri = copy.uri;
      }
      return { uri, name: a.name, type: a.mimeType ?? "", size: a.size ?? 0, lastModified: a.lastModified };
    }),
  );
}

/** Files that are in Bragnan already, read onto the phone to be given to something else. */
export async function fromFiles(
  session: Session,
  files: readonly Schemas["FileEntry"][],
): Promise<PhoneFile[]> {
  return Promise.all(
    files.map(async (f, i) => {
      const copy = new File(Paths.cache, `given-${Date.now()}-${i}`);
      const url = `${session.instance.url}/api/v1/files/${encodeURIComponent(f.id)}/content`;
      if (isDemo(session)) {
        const r = await session.fetch(url);
        if (!r.ok) throw new ApiError(r.status, undefined);
        copy.write(new Uint8Array(await r.arrayBuffer()));
      } else {
        await File.downloadFileAsync(url, copy, {
          headers: { authorization: `Bearer ${await session.accessToken()}` },
        });
      }
      return {
        uri: copy.uri,
        name: f.name,
        type: f.mime,
        size: f.size,
        lastModified: new Date(f.updated_at).getTime(),
      };
    }),
  );
}

/** A pasted text kept aside, as a text file. */
export function textFile(name: string, text: string): PhoneFile {
  const file = new File(Paths.cache, `pasted-${Date.now()}.txt`);
  file.write(text);
  return { uri: file.uri, name, type: "text/plain", size: file.size ?? 0, lastModified: Date.now() };
}

/** What a small text file says (the configuration of a VPN). */
export const textOf = (file: PhoneFile): Promise<string> => new File(file.uri).text();

/** Deletes the copies: they were sent, or taken away. */
export function forget(files: readonly PhoneFile[]) {
  for (const { uri } of files) {
    // Never the file of the person, which another app holds.
    if (!uri.startsWith("file:")) continue;
    try {
      const file = new File(uri);
      if (file.exists) file.delete();
    } catch {
      // The system empties the cache by itself.
    }
  }
}

/** Uploads a file as it is on the phone: its bytes do not go through the app's memory. */
export function uploadFile(
  session: Session,
  file: { uri: string; name: string },
  /** `forMessage`: it goes with the others that were sent, unless the person's rules say otherwise. `space`: the shared space
   *  it is kept in. */
  { folder, forMessage, space }: { folder?: string | null; forMessage?: boolean; space?: string },
  onProgress?: (share: number) => void,
): Promise<Schemas["FileEntry"]> {
  const q = new URLSearchParams({ name: file.name });
  if (folder) q.set("folder_id", folder);
  if (forMessage) q.set("for_message", "true");
  if (space) q.set("workspace_id", space);
  return send(session, `/api/v1/files/upload?${q.toString()}`, file, onProgress);
}

/** The archive of another assistant: what comes back is what it holds, nothing is imported yet. */
export function uploadImport(
  session: Session,
  file: { uri: string; name: string },
  onProgress?: (share: number) => void,
): Promise<Schemas["AgentImport"]> {
  return send(session, `/api/v1/imports?${new URLSearchParams({ name: file.name })}`, file, onProgress);
}

/** To the server, where its terminal is (ADR-0284). What was photographed has no folder to go to: a temporary one of its own. */
export function sendToTerminal(
  session: Session,
  id: string,
  file: PhoneFile,
  apart: boolean,
  onProgress?: (share: number) => void,
): Promise<Schemas["ServerTerminalFile"]> {
  const q = new URLSearchParams({
    name: file.name,
    // The one it really has: the server compares it with what comes.
    size: String(new File(file.uri).size || file.size),
    place: apart ? "apart" : "here",
  });
  return send(session, `/api/v1/admin/terminal/${id}/files?${q.toString()}`, file, onProgress);
}

async function send<T>(
  session: Session,
  path: string,
  file: { uri: string },
  onProgress?: (share: number) => void,
): Promise<T> {
  const url = `${session.instance.url}${path}`;
  if (isDemo(session)) {
    // Its file stays on the phone: the demo says what it takes.
    const r = await session.fetch(url, { method: "POST" });
    const said = (await r.json()) as unknown;
    if (!r.ok) throw new ApiError(r.status, said as Partial<Problem>);
    return said as T;
  }
  const r = await new File(file.uri).upload(url, {
    headers: {
      authorization: `Bearer ${await session.accessToken()}`,
      "content-type": "application/octet-stream",
    },
    sessionType: "foreground",
    onProgress: ({ bytesSent, totalBytes }) => onProgress?.(totalBytes > 0 ? bytesSent / totalBytes : 0),
  });
  let body: unknown;
  try {
    body = JSON.parse(r.body);
  } catch {
    // Not the instance's own words: its status says enough.
  }
  if (r.status < 200 || r.status > 299) throw new ApiError(r.status, body as Partial<Problem>);
  return body as T;
}
