"use client";

import { Alert, SegmentedControl } from "@mantine/core";
import { IconAlertTriangle } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useFormatter, useLocale, useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { PAGE_WIDTH, slidesPage, wordPage } from "@/lib/office/pages";
import { columnName, readSheets, type Sheet } from "@/lib/office/sheets";
import { Select } from "../../Select";
import type { OfficeKind } from "./format";

/** Past it, a file is opened on a computer. */
const MOST_BYTES = 30 * 1024 * 1024;
/** Sheets shown side by side as buttons; more are a list. */
const A_FEW = 5;

type Read = { page: string } | { sheets: Sheet[] };

async function read(src: string, kind: OfficeKind, locale: string, signal: AbortSignal): Promise<Read> {
  const r = await fetch(src, { credentials: "include", signal });
  if (!r.ok) throw new Error(String(r.status));
  if (Number(r.headers.get("content-length") ?? 0) > MOST_BYTES) throw new Error("too large");
  const file = await r.arrayBuffer();
  if (kind === "word") return { page: await wordPage(file) };
  if (kind === "slides") return { page: await slidesPage(file) };
  const { default: JSZip } = await import("jszip");
  return { sheets: await readSheets(await JSZip.loadAsync(file), locale) };
}

/**
 * A Word, Excel or PowerPoint file (ADR-0162), read in the browser when it is shown. Pages and slides are in a
 * frame without scripts and without an origin, whatever the file holds; sheets are a table of plain text.
 */
export function OfficePreview({ src, name, kind }: { src: string; name: string; kind: OfficeKind }) {
  const t = useTranslations("files.office");
  const locale = useLocale();
  const file = useQuery({
    queryKey: ["office", src, locale],
    queryFn: ({ signal }) => read(src, kind, locale, signal),
    staleTime: Infinity,
    gcTime: 60_000,
    retry: false,
  });
  if (file.isError) {
    return (
      <Alert color="yellow" icon={<IconAlertTriangle size={18} aria-hidden="true" />} className="m-3 w-full">
        {t("failed")}
      </Alert>
    );
  }
  if (!file.data) return <p className="m-0 p-6 text-sm text-muted">{t("loading")}</p>;
  return (
    <div className="flex w-full flex-col self-stretch" data-testid="office-preview">
      {"page" in file.data ? (
        <Page html={file.data.page} title={t("page", { name })} />
      ) : (
        <Sheets sheets={file.data.sheets} name={name} />
      )}
      <p className="m-0 border-t border-line px-3 py-2 text-xs text-muted">{t("approximate")}</p>
    </div>
  );
}

/** A page drawn at one width, made as wide as its place: a phone shows it whole. */
function Page({ html, title }: { html: string; title: string }) {
  const place = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const at = place.current;
    if (!at) return;
    const seen = new ResizeObserver(() => setWidth(at.clientWidth));
    seen.observe(at);
    return () => seen.disconnect();
  }, []);
  const scale = Math.min(1, width / PAGE_WIDTH);
  return (
    <div ref={place} className="h-[min(480px,60vh)] w-full overflow-hidden bg-[#e9ebf0]">
      {width > 0 && (
        <iframe
          // A link of the file opens in a tab of its own; nothing else is allowed.
          sandbox="allow-popups allow-popups-to-escape-sandbox"
          srcDoc={html}
          title={title}
          className="block border-0"
          style={{
            width: width / scale,
            height: `${100 / scale}%`,
            transform: `scale(${scale})`,
            transformOrigin: "0 0",
          }}
        />
      )}
    </div>
  );
}

function Sheets({ sheets, name }: { sheets: Sheet[]; name: string }) {
  const t = useTranslations("files.office");
  const format = useFormatter();
  const [chosen, setChosen] = useState("0");
  const sheet = sheets[Number(chosen)] ?? sheets[0];
  const options = sheets.map((s, i) => ({ value: String(i), label: s.name }));
  if (!sheet) return <p className="m-0 p-6 text-center text-sm text-muted">{t("empty")}</p>;
  const columns = Math.max(0, ...sheet.rows.map((r) => r.length));
  return (
    <div className="flex w-full flex-col">
      {sheets.length > 1 && (
        <div className="border-b border-line p-2">
          {sheets.length <= A_FEW ? (
            <SegmentedControl
              size="xs"
              aria-label={t("sheets")}
              data={options}
              value={chosen}
              onChange={setChosen}
              className="max-w-full overflow-x-auto"
            />
          ) : (
            <Select
              size="xs"
              aria-label={t("sheets")}
              data={options}
              value={chosen}
              onChange={(v) => setChosen(v ?? "0")}
              className="max-w-64"
            />
          )}
        </div>
      )}
      {columns === 0 ? (
        <p className="m-0 p-6 text-center text-sm text-muted">{t("empty")}</p>
      ) : (
        // A table wider than its place is scrolled with the keyboard too.
        <div
          className="max-h-[min(440px,56vh)] w-full overflow-auto"
          tabIndex={0}
          role="region"
          aria-label={t("page", { name })}
          dir={sheet.fromRight ? "rtl" : "ltr"}
        >
          <table className="border-separate border-spacing-0 text-xs">
            <thead>
              <tr>
                <th className="sticky top-0 z-1 border-e border-b border-line bg-surface px-2 py-1" />
                {Array.from({ length: columns }, (_, i) => (
                  <th
                    key={i}
                    scope="col"
                    className="sticky top-0 border-e border-b border-line bg-surface px-2 py-1 font-normal text-muted"
                  >
                    {columnName(i)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {sheet.rows.map((row, r) => (
                <tr key={r}>
                  <th
                    scope="row"
                    className="border-e border-b border-line bg-surface px-2 py-1 text-end font-normal text-muted"
                  >
                    {r + 1}
                  </th>
                  {Array.from({ length: columns }, (_, c) => {
                    const cell = row[c];
                    return (
                      <td
                        key={c}
                        dir="auto"
                        className={`max-w-72 border-e border-b border-line px-2 py-1 align-top [overflow-wrap:anywhere] ${cell?.number ? "text-end whitespace-nowrap tabular-nums" : ""} ${cell?.bold ? "font-semibold" : ""}`}
                      >
                        {cell?.text}
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {sheet.total > sheet.rows.length && (
        <p className="m-0 border-t border-line px-3 py-2 text-xs text-muted">
          {t("rows", { shown: format.number(sheet.rows.length), total: format.number(sheet.total) })}
        </p>
      )}
    </div>
  );
}
