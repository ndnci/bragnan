import { MAX_TOGETHER_BYTES, type Writer } from "@bragnan/client/together";
import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { flushSync } from "react-dom";
import { useMe, type FileEntry } from "@/lib/api";
import { useOffered } from "@/lib/access";
import { enter, type Place, type Together } from "@/lib/together";

/** How long the room is waited for: past it, the file is written alone, as it always could be. */
const PATIENCE_MS = 8_000;

/** Whether this file is written with others: a text of a shared space that is not too long. */
export function useIsShared(f: FileEntry): boolean {
  const offered = useOffered("write_together");
  const me = useMe();
  const space = me.data?.workspaces.find((w) => w.id === f.workspace_id);
  return offered && !!space && space.kind !== "personal" && f.size <= MAX_TOGETHER_BYTES;
}

export interface Shared {
  /** `entering`: the text of the others is on its way, nothing is typed yet. */
  state: "alone" | "entering" | "in";
  room: Together | null;
  writers: Writer[];
  /** What is typed does not leave for now. */
  cut: boolean;
}

interface Heard {
  /** The text of the room, on entering it. */
  onEnter: (text: string, room: Together) => void;
  onText: (text: string) => void;
  onSaved: (version: number) => void;
  /** The room gave its place to another; `unsent`: something typed here never left. */
  onOver: (unsent: boolean) => void;
}

/** The room of a file, entered while its editor is open (ADR-0219). */
export function useTogether({
  file,
  opened,
  on,
  area,
  text,
  ...heard
}: {
  file: string;
  opened: { version: number; text: string };
  on: boolean;
  area: RefObject<HTMLTextAreaElement | null>;
  text: string;
} & Heard): Shared {
  const [shared, setShared] = useState<Shared>({
    state: on ? "entering" : "alone",
    room: null,
    writers: [],
    cut: false,
  });
  const hear = useRef<Heard>(heard);
  useEffect(() => {
    hear.current = heard;
  });

  // The cursor stays with its words when the text changes around it.
  const cursor = useRef<Place | null>(null);
  useLayoutEffect(() => {
    const place = cursor.current;
    const field = area.current;
    if (place && field && document.activeElement === field) field.setSelectionRange(place.start, place.end);
  }, [area, text]);

  const { version, text: start } = opened;
  useEffect(() => {
    if (!on) return;
    let left = false;
    let room: Together | null = null;
    const alone = () => {
      if (left) return;
      left = true;
      room?.close();
      setShared({ state: "alone", room: null, writers: [], cut: false });
    };
    const patience = setTimeout(alone, PATIENCE_MS);
    const placeNow = () => {
      const field = area.current;
      return field && { start: field.selectionStart, end: field.selectionEnd };
    };
    // At once: a letter typed before the field has the text of the others would erase it. The place is for this text alone:
    // kept, it would move the cursor at the next letter typed here.
    const show = (place: Place | null, put: () => void) => {
      cursor.current = place;
      flushSync(put);
      cursor.current = null;
    };
    enter(
      file,
      { version, text: start },
      {
        onText: (now, place) => show(place, () => hear.current.onText(now)),
        place: placeNow,
        onWriters: (writers) => setShared((s) => ({ ...s, writers })),
        onSaved: (v) => hear.current.onSaved(v),
        onOver: (unsent) => !left && hear.current.onOver(unsent),
        onCut: (cut) => setShared((s) => ({ ...s, cut })),
      },
    ).then(async (entered) => {
      room = entered;
      if (left) return entered.close();
      const now = await entered.ready();
      clearTimeout(patience);
      if (left) return;
      show(placeNow(), () => {
        hear.current.onEnter(now, entered);
        setShared((s) => ({ ...s, state: "in", room: entered }));
      });
    }, alone);

    const leave = () => room?.close();
    // A page brought back as it was has left its room.
    const back = (e: PageTransitionEvent) => e.persisted && hear.current.onOver(false);
    window.addEventListener("pagehide", leave);
    window.addEventListener("pageshow", back);
    return () => {
      left = true;
      clearTimeout(patience);
      window.removeEventListener("pagehide", leave);
      window.removeEventListener("pageshow", back);
      leave();
    };
  }, [on, file, version, start, area]);

  return shared;
}
