/**
 * What another app of the phone shares with Bragnan: words, a link, pictures, files. They wait in the message, where the
 * person sees them, adds what they want and sends them, or not.
 */
import { useEffect, useEffectEvent } from "react";
import { AppState } from "react-native";
import { File, Paths } from "expo-file-system";
import { clearSharedPayloads, getResolvedSharedPayloadsAsync, getSharedPayloads } from "expo-sharing";
import type { PhoneFile } from "./attach";

export interface Incoming {
  text: string;
  files: PhoneFile[];
}

let reading = false;

/** Takes what waits, once. Null when nothing does. */
async function take(): Promise<Incoming | null> {
  const shared = getSharedPayloads();
  if (reading || shared.length === 0) return null;
  reading = true;
  try {
    const words = shared.filter((s) => s.shareType === "text" || s.shareType === "url");
    const files: PhoneFile[] = [];
    // Words are taken as they are: resolving a link would open it from this phone.
    if (words.length < shared.length) {
      for (const s of await getResolvedSharedPayloadsAsync()) {
        if (s.shareType === "text" || s.shareType === "url" || !s.contentUri) continue;
        const name = s.originalName ?? s.contentUri.split("/").pop() ?? "file";
        // Theirs is deleted below, and after a day.
        const copy = new File(Paths.cache, `shared-${Date.now()}-${files.length}`);
        await new File(s.contentUri).copy(copy);
        files.push({
          uri: copy.uri,
          name,
          type: s.contentMimeType ?? s.mimeType ?? "",
          size: s.contentSize ?? copy.size ?? 0,
          lastModified: Date.now(),
        });
      }
    }
    return { text: words.map((s) => s.value.trim()).join("\n"), files };
  } finally {
    clearSharedPayloads();
    reading = false;
  }
}

/** Gives what is shared, when the app opens and each time it comes back in front. */
export function useIncoming(onShared: (shared: Incoming) => void, onFailed: () => void) {
  const look = useEffectEvent(() => {
    take().then((shared) => {
      if (shared) onShared(shared);
    }, onFailed);
  });
  useEffect(() => {
    look();
    const sub = AppState.addEventListener("change", (state) => {
      if (state === "active") look();
    });
    return () => sub.remove();
  }, []);
}
