"use client";

import { ActionIcon, Button, Loader, Tooltip } from "@mantine/core";
import { IconEye, IconTextPlus, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect, useRef, useState } from "react";
import { characters, viewOf, type DraftItem } from "@bragnan/client/draft";
import { fileContentUrl } from "@/lib/api";
import { useUi } from "@/lib/store";
import { DisabledReason } from "../Explain";
import { FileNumber } from "../FileNumber";
import { FormModal } from "../FormModal";
import { FileIcon } from "../panels/files/Rows";

/** Bytes of a text file shown before it is sent: the rest is sent, not drawn. */
const SHOWN_BYTES = 200_000;

/** A ref that shows `blob` in an image, and lets go of its address with the element. */
function useBlob(blob: Blob) {
  return useCallback(
    (el: HTMLImageElement | null) => {
      if (!el) return;
      const url = URL.createObjectURL(blob);
      el.src = url;
      return () => URL.revokeObjectURL(url);
    },
    [blob],
  );
}

/** The same for a file of a draft: one that was sent already is read from Files, a picture there in small. */
function useShown({ file, sent }: DraftItem, small: boolean) {
  const blob = useBlob(file);
  return sent ? { src: small ? `/api/v1/files/${sent}/picture` : fileContentUrl(sent, {}) } : { ref: blob };
}

/** A picture to be drawn: what is in Files has a small copy, whatever its kind. */
const isPicture = ({ file, sent }: DraftItem) =>
  sent ? file.type.startsWith("image/") : viewOf(file) === "image";

/** The files of the message being written, as small squares above the text. */
export function Attachments({
  items,
  onRemove,
  onInsert,
  insertProblem,
}: {
  items: DraftItem[];
  onRemove: (item: DraftItem) => void;
  /** Puts a pasted text back in the message. */
  onInsert: (item: DraftItem) => void;
  /** Why a pasted text cannot go back in the message; null when it can. */
  insertProblem: (item: DraftItem) => string | null;
}) {
  const t = useTranslations("composer");
  const tc = useTranslations("common");
  // The item stays while its dialog closes.
  const [viewed, setViewed] = useState<{ item: DraftItem; open: boolean } | null>(null);
  const [removing, setRemoving] = useState<{ item: DraftItem; open: boolean } | null>(null);
  // The last one added is in sight.
  const list = useRef<HTMLUListElement>(null);
  const last = items.at(-1)?.key;
  useEffect(() => {
    const row = list.current;
    if (!row) return;
    // Where lines are read from right to left, a row scrolls towards negative positions.
    const rtl = getComputedStyle(row).direction === "rtl";
    row.scrollTo({ left: rtl ? -row.scrollWidth : row.scrollWidth });
  }, [last]);
  const close = () => setRemoving((r) => r && { ...r, open: false });

  return (
    <>
      <ul
        ref={list}
        className="m-0 flex list-none gap-2 overflow-x-auto px-1.5 pb-2 pt-0.5"
        aria-label={t("attachments.list")}
      >
        {items.map((item, i) => (
          <Tile
            key={item.key}
            item={item}
            number={items.length > 1 ? i + 1 : null}
            onView={() => setViewed({ item, open: true })}
            onRemove={() => setRemoving({ item, open: true })}
            onInsert={() => onInsert(item)}
            insertProblem={item.text === undefined ? null : insertProblem(item)}
          />
        ))}
      </ul>
      {viewed && (
        <FormModal
          opened={viewed.open}
          onClose={() => setViewed({ ...viewed, open: false })}
          title={viewed.item.label}
          size="xl"
        >
          {isPicture(viewed.item) ? <LargeImage item={viewed.item} /> : <LargeText item={viewed.item} />}
        </FormModal>
      )}
      {removing && (
        <FormModal opened={removing.open} onClose={close} title={t("attachments.removeTitle")} size="sm">
          <p className="m-0 text-sm text-muted [overflow-wrap:anywhere]">
            {t("attachments.removeBody", { name: removing.item.label })}
          </p>
          <div className="mt-5 flex justify-end gap-2">
            <Button variant="default" size="sm" onClick={close}>
              {tc("cancel")}
            </Button>
            <Button
              color="red"
              variant="light"
              size="sm"
              data-autofocus
              onClick={() => {
                close();
                onRemove(removing.item);
              }}
            >
              {t("attachments.remove")}
            </Button>
          </div>
        </FormModal>
      )}
    </>
  );
}

function Tile({
  item,
  number,
  onView,
  onRemove,
  onInsert,
  insertProblem,
}: {
  item: DraftItem;
  /** Its place among several: what the message can call it. */
  number: number | null;
  onView: () => void;
  onRemove: () => void;
  onInsert: () => void;
  insertProblem: string | null;
}) {
  const t = useTranslations("composer");
  const tv = useTranslations("views");
  const openFile = useUi((s) => s.openFile);
  const [broken, setBroken] = useState(false);
  const kind = viewOf(item.file);
  const image = isPicture(item) && !broken;
  const shown = useShown(item, true);
  // Files shows it, whatever it is.
  const inFiles = image ? undefined : item.sent;
  const reason = inFiles
    ? null
    : broken
      ? t("attachments.broken")
      : kind === null && !image
        ? t("attachments.noView")
        : kind === "pdf" && !navigator.pdfViewerEnabled
          ? t("attachments.noPdf")
          : null;

  const view = () => {
    if (inFiles) return openFile(inFiles);
    if (kind !== "pdf") return onView();
    // In its own tab: our pages may not frame anything but this origin (proxy.ts), apps rely on it.
    const url = URL.createObjectURL(item.file);
    window.open(url, "_blank", "noopener");
    // The tab has read it by then.
    window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
  };

  const onImage = image ? "bg-surface/85 backdrop-blur-sm" : "";
  const badge = number !== null && (
    <FileNumber n={number} hint={t("attachments.numberHint", { n: number })} over={image} />
  );
  return (
    <li
      className={`relative flex h-[84px] shrink-0 flex-col justify-between overflow-hidden rounded-xl border border-line bg-surface-2 ${
        item.text !== undefined ? "w-[196px]" : image || !badge ? "w-[84px]" : "w-[106px]"
      }`}
    >
      {image && (
        // eslint-disable-next-line @next/next/no-img-element -- a file of this computer, or served by the API
        <img
          {...shown}
          alt={item.label}
          title={item.label}
          onError={() => setBroken(true)}
          className="absolute inset-0 h-full w-full object-cover"
        />
      )}
      <div className="relative flex items-center justify-end gap-0.5 p-1">
        {!image && (
          <span className="me-auto ps-1 text-muted">
            <FileIcon mime={item.file.type || (kind === "text" ? "text/plain" : "")} size={18} />
          </span>
        )}
        <Tooltip
          label={
            inFiles
              ? tv("openTitle", { title: item.label })
              : kind === "pdf"
                ? t("attachments.viewTab")
                : t("attachments.view")
          }
          disabled={reason !== null}
        >
          <span className="inline-flex">
            <DisabledReason reason={reason}>
              <ActionIcon
                className={`data-[disabled]:bg-transparent ${onImage}`}
                variant="subtle"
                color="gray"
                size={25}
                disabled={reason !== null}
                aria-label={t("attachments.viewNamed", { name: item.label })}
                onClick={view}
              >
                <IconEye size={15} stroke={1.7} />
              </ActionIcon>
            </DisabledReason>
          </span>
        </Tooltip>
        <Tooltip label={t("attachments.remove")}>
          <ActionIcon
            className={onImage}
            variant="subtle"
            color="gray"
            size={25}
            aria-label={t("remove", { name: item.label })}
            data-does={t("attachments.remove")}
            onClick={onRemove}
          >
            <IconX size={15} stroke={1.8} />
          </ActionIcon>
        </Tooltip>
      </div>
      {!image && item.text === undefined && (
        // Padded by the parent: a clamped line would show in the padding.
        <div className="flex items-end justify-between gap-1 pb-1.5 ps-2 pe-1.5">
          <span
            title={item.label}
            className="line-clamp-2 text-[11px] leading-[1.25] text-ink [overflow-wrap:anywhere]"
          >
            {item.label}
          </span>
          {badge}
        </div>
      )}
      {item.text !== undefined && (
        <div className="flex items-end justify-between gap-1 pb-1.5 ps-2 pe-1.5">
          <span className="min-w-0 text-[11px] leading-[1.35]">
            <span className="block truncate text-ink">{item.label}</span>
            <span className="block truncate text-muted">
              {t("attachments.characters", { count: characters(item.text) })}
            </span>
          </span>
          <Tooltip label={t("attachments.insertHint")} disabled={insertProblem !== null}>
            <span className="inline-flex shrink-0">
              <DisabledReason reason={insertProblem}>
                <Button
                  size="compact-xs"
                  variant="light"
                  leftSection={<IconTextPlus size={13} aria-hidden="true" />}
                  styles={{ section: { marginInlineEnd: 4 } }}
                  disabled={insertProblem !== null}
                  aria-label={t("attachments.insertNamed", { name: item.label })}
                  onClick={onInsert}
                >
                  {t("attachments.insert")}
                </Button>
              </DisabledReason>
            </span>
          </Tooltip>
          {badge}
        </div>
      )}
      {image && badge && <span className="absolute bottom-1 end-1 inline-flex">{badge}</span>}
    </li>
  );
}

function LargeImage({ item }: { item: DraftItem }) {
  const shown = useShown(item, false);
  return (
    // eslint-disable-next-line @next/next/no-img-element -- a file of this computer, or served by the API
    <img
      {...shown}
      alt={item.label}
      className="mx-auto block max-h-[72dvh] max-w-full rounded-xl object-contain"
    />
  );
}

function LargeText({ item }: { item: DraftItem }) {
  const t = useTranslations("composer.attachments");
  const tc = useTranslations("common");
  const [text, setText] = useState<string | null>(null);
  const cut = item.file.size > SHOWN_BYTES;
  useEffect(() => {
    let current = true;
    item.file
      .slice(0, SHOWN_BYTES)
      .text()
      // The last character may be cut in two.
      .then((s) => current && setText(cut ? s.replace(/�$/, "") : s))
      .catch(() => current && setText(""));
    return () => {
      current = false;
    };
  }, [item, cut]);
  if (text === null) return <Loader color="accent" size="sm" aria-label={tc("loading")} />;
  return (
    <>
      <pre
        // Scrolls with the keyboard too.
        tabIndex={0}
        aria-label={item.label}
        className="m-0 max-h-[68dvh] overflow-auto rounded-xl border border-line bg-bg p-4 font-sans text-[13px] leading-relaxed whitespace-pre-wrap [overflow-wrap:anywhere]"
      >
        {text}
      </pre>
      {cut && <p className="m-0 mt-2 text-xs text-muted">{t("cut")}</p>}
    </>
  );
}
