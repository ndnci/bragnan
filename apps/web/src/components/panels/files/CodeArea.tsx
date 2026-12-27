"use client";

import "./editor.css";
import type { CodeToken } from "@bragnan/client/highlight";
import { colourOf } from "@bragnan/client/together";
import { indent, indentUnit, newLine, outdent, type Change, type EditKind } from "@bragnan/client/edit";
import {
  memo,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type RefObject,
} from "react";

type Highlight = (text: string, lang: string) => CodeToken[] | null;

/** The colours, loaded once a file that has some is opened. */
function useHighlight(lang: string): Highlight | null {
  const [colours, setColours] = useState<{ highlight: Highlight } | null>(null);
  useEffect(() => {
    if (!lang) return;
    let here = true;
    void import("@bragnan/client/highlight").then(
      ({ highlight }) => here && setColours({ highlight }),
      () => undefined, // Without its colours, the text is still there.
    );
    return () => {
      here = false;
    };
  }, [lang]);
  return lang ? (colours?.highlight ?? null) : null;
}

/** The numbers of the lines, in one text: a long file has thousands of them. */
const Numbers = memo(function Numbers({ count }: { count: number }) {
  const text = useMemo(() => Array.from({ length: count }, (_, i) => i + 1).join("\n"), [count]);
  return (
    <div className="edit-numbers" aria-hidden="true">
      {text}
    </div>
  );
});

/** Writes a change as if it were typed, so that the browser's own undo takes it back. */
export function typeIn(area: HTMLTextAreaElement, change: Change, onChange: (text: string) => void) {
  area.setSelectionRange(change.from, change.to);
  const typed =
    change.insert === ""
      ? document.execCommand("delete")
      : document.execCommand("insertText", false, change.insert);
  if (!typed) {
    area.setRangeText(change.insert, change.from, change.to);
    onChange(area.value);
  }
  area.setSelectionRange(...change.select);
}

/** Where a place of the text is on the screen: read from the same text in colours, laid out the same. */
export function placeOnScreen(area: HTMLTextAreaElement, at: number): DOMRect | null {
  const paint = area.previousElementSibling;
  if (!paint) return null;
  const walk = document.createTreeWalker(paint, NodeFilter.SHOW_TEXT);
  let left = at;
  while (walk.nextNode()) {
    const text = walk.currentNode as Text;
    if (left <= text.length) {
      const range = document.createRange();
      range.setStart(text, left);
      range.collapse(true);
      return range.getClientRects()[0] ?? range.getBoundingClientRect();
    }
    left -= text.length;
  }
  return null;
}

/** The cursor of somebody else in the same text. */
export interface Mark {
  id: string;
  name: string;
  at: number;
}

const NO_MARKS: Mark[] = [];
/** The colours of `editor.css`. */
const COLOURS = 6;

/** Where the others are, over the text. Who they are is also written above it, for whoever does not see this. */
function Marks({
  marks,
  area,
  text,
}: {
  marks: Mark[];
  area: RefObject<HTMLTextAreaElement | null>;
  text: string;
}) {
  const [places, setPlaces] = useState<(Mark & { top: number; left: number; height: number })[]>([]);
  useLayoutEffect(() => {
    const field = area.current;
    const sheet = field?.parentElement;
    if (!field || !sheet) return;
    const place = () => {
      const from = sheet.getBoundingClientRect();
      setPlaces(
        marks.flatMap((m) => {
          const there = placeOnScreen(field, m.at);
          if (!there) return [];
          return [{ ...m, top: there.top - from.top, left: there.left - from.left, height: there.height }];
        }),
      );
    };
    place();
    const size = new ResizeObserver(place);
    size.observe(sheet);
    return () => size.disconnect();
  }, [marks, area, text]);
  return (
    <div className="edit-marks" aria-hidden="true">
      {places.map((m) => (
        <span
          key={m.id}
          className="edit-mark"
          data-colour={colourOf(m.id, COLOURS)}
          style={{ top: m.top, left: m.left, height: m.height }}
        >
          {/* On the first line, there is no room above. */}
          <span className="edit-mark-name" data-under={m.top < 20 || undefined}>
            {m.name}
          </span>
        </span>
      ))}
    </div>
  );
}

/** A list offered while writing, for whoever does not see it. */
export interface Offered {
  list: string;
  active?: string;
}

/**
 * A text to edit, as light as it can be: the browser's own text field, over the same text in
 * colours (ADR-0110). Typing, undoing, searching, spell checking, dictating and screen readers
 * work as in any field. Code has its lines numbered and is never wrapped; the rest is.
 */
export function CodeArea({
  text,
  onChange,
  kind,
  lang,
  label,
  describedBy,
  area,
  onPlace,
  offered,
  marks = NO_MARKS,
  readOnly = false,
}: {
  text: string;
  onChange: (text: string) => void;
  kind: EditKind;
  lang: string;
  label: string;
  describedBy?: string;
  area?: RefObject<HTMLTextAreaElement | null>;
  /** The cursor moved. */
  onPlace?: (at: number) => void;
  offered?: Offered | null;
  /** Where the others are in this text. */
  marks?: Mark[];
  readOnly?: boolean;
}) {
  const highlight = useHighlight(lang);
  const tokens = useMemo(() => highlight?.(text, lang) ?? null, [highlight, text, lang]);
  const lines = useMemo(() => text.split("\n").length, [text]);
  // Escape gives Tab back to the page, for whoever moves around with the keyboard.
  const leaving = useRef(false);
  const code = kind === "code";

  const onKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (readOnly || kind === "text" || e.nativeEvent.isComposing) return;
    const field = e.currentTarget;
    const { selectionStart: start, selectionEnd: end, value } = field;
    if (e.key === "Escape") {
      leaving.current = true;
      return;
    }
    if (e.key === "Tab" && !leaving.current && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      const unit = indentUnit(value);
      const change = e.shiftKey ? outdent(value, start, end, unit) : indent(value, start, end, unit);
      if (change) typeIn(field, change, onChange);
      return;
    }
    if (e.key === "Enter" && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey) {
      const change = newLine(value, start, end);
      // Nothing to repeat: the field does it by itself.
      if (change.insert !== "\n") {
        e.preventDefault();
        typeIn(field, change, onChange);
      }
    }
    if (e.key !== "Shift") leaving.current = false;
  };

  return (
    <div className="edit-area" data-kind={kind} dir={code ? "ltr" : undefined}>
      {code && <Numbers count={lines} />}
      <div className="edit-sheet">
        <pre className="edit-paint" aria-hidden="true" dir={code ? "ltr" : "auto"}>
          {tokens
            ? tokens.map((token, i) =>
                token.scope ? (
                  <span key={i} data-scope={token.scope}>
                    {token.text}
                  </span>
                ) : (
                  token.text
                ),
              )
            : text}
          {/* A last line without a letter has its height too. */}
          {"\n"}
        </pre>
        <textarea
          ref={area}
          className="edit-ink"
          aria-label={label}
          aria-describedby={describedBy}
          aria-autocomplete={offered === undefined ? undefined : "list"}
          aria-controls={offered?.list}
          aria-activedescendant={offered?.active}
          value={text}
          readOnly={readOnly}
          dir={code ? "ltr" : "auto"}
          spellCheck={!code}
          autoCapitalize={code ? "off" : undefined}
          autoCorrect={code ? "off" : undefined}
          autoComplete="off"
          wrap={code ? "off" : "soft"}
          onChange={(e) => onChange(e.currentTarget.value)}
          onKeyDown={onKeyDown}
          onBlur={() => (leaving.current = false)}
          onSelect={(e) => onPlace?.(e.currentTarget.selectionStart)}
        />
        {area && marks.length > 0 && <Marks marks={marks} area={area} text={text} />}
      </div>
    </div>
  );
}
