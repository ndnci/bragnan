"use client";

import type { CodeToken } from "@bragnan/client/highlight";
import { ActionIcon, CopyButton, Tooltip } from "@mantine/core";
import { IconCheck, IconCopy } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useState } from "react";

/** Code as it was written, with a button to copy it and its colours once they are loaded. */
export function CodeBlock({ text, lang, closed }: { text: string; lang: string; closed: boolean }) {
  const t = useTranslations("answer");
  const [coloured, setColoured] = useState<{ text: string; tokens: CodeToken[] } | null>(null);

  useEffect(() => {
    // Still being written: it would be coloured again at every word.
    if (!closed || !lang) return;
    let here = true;
    void import("@bragnan/client/highlight").then(
      ({ highlight }) => {
        const tokens = highlight(text, lang);
        if (here && tokens) setColoured({ text, tokens });
      },
      () => undefined, // Without its colours, the code is still there.
    );
    return () => {
      here = false;
    };
  }, [text, lang, closed]);

  return (
    <div className="markdown-code">
      <div className="markdown-code-head">
        <span>{lang || t("code")}</span>
        <CopyButton value={text}>
          {({ copied, copy }) => (
            <Tooltip label={t(copied ? "copied" : "copyCode")}>
              <ActionIcon size="sm" variant="subtle" color="gray" onClick={copy} aria-label={t("copyCode")}>
                {copied ? (
                  <IconCheck size={14} aria-hidden="true" />
                ) : (
                  <IconCopy size={14} aria-hidden="true" />
                )}
              </ActionIcon>
            </Tooltip>
          )}
        </CopyButton>
      </div>
      <pre tabIndex={0}>
        <code>
          {coloured?.text === text
            ? coloured.tokens.map((token, i) =>
                token.scope ? (
                  <span key={i} data-scope={token.scope}>
                    {token.text}
                  </span>
                ) : (
                  token.text
                ),
              )
            : text}
        </code>
      </pre>
    </div>
  );
}
