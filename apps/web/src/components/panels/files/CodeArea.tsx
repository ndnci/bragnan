"use client";

import "./editor.css";
import type { CodeToken } from "@bragnan/client/highlight";
import { indent, indentUnit, newLine, outdent, type Change, type EditKind } from "@bragnan/client/edit";
import { memo, useEffect, useMemo, useRef, useState, type KeyboardEvent, type RefObject } from "react";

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
function type(area: HTMLTextAreaElement, change: Change, onChange: (text: string) => void) {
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
      if (change) type(field, change, onChange);
      return;
    }
    if (e.key === "Enter" && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey) {
      const change = newLine(value, start, end);
      // Nothing to repeat: the field does it by itself.
      if (change.insert !== "\n") {
        e.preventDefault();
        type(field, change, onChange);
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
      </div>
    </div>
  );
}
