"use client";

import { Button, Switch, Textarea, TextInput, useComputedColorScheme } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconWorld } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useEffect, useEffectEvent, useRef, useState } from "react";
import {
  documentOf,
  EMBED,
  frameAddress,
  namesSites,
  onlyFrame,
  policyOf,
  READY,
  sandboxOf,
  SITE_ALLOW,
  SITE_SANDBOX,
} from "@bragnan/client/embeds";
import { configOf, MOST_CODE, siteAddress, type TileConfig, type TileKind } from "@bragnan/client/pages";
import { siteOf } from "@bragnan/client/views";
import { useFraming, useMe } from "@/lib/api";
import { BASE, DEMO } from "@/lib/history";
import { useUpdateTile, type Page, type PageTile } from "@/lib/pages";
import { usePlayer } from "../answer/views/Media";
import { Explained } from "../Explain";
import { Notice } from "../Notice";
import { useNotify } from "../panels/ui";

const FRAME = "page-frame";

/**
 * One of the empty pages of `lib/embedFrames.ts`, given what to show once it is there. Not in an address, where anybody
 * could write something else.
 */
function Held({ path, said, title }: { path: string; said: string; title: string }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const heard = useEffectEvent((e: MessageEvent) => {
    const page = frame.current?.contentWindow;
    if (!page || e.source !== page || e.data !== READY) return;
    // Code runs in a document of no site: it has no name to send to.
    page.postMessage(said, path === EMBED.site ? window.location.origin : "*");
  });
  useEffect(() => {
    const listen = (e: MessageEvent) => heard(e);
    window.addEventListener("message", listen);
    return () => window.removeEventListener("message", listen);
  }, []);
  return (
    <iframe
      ref={frame}
      className={FRAME}
      src={`${BASE}${path}`}
      title={title}
      // The page says it too, in its headers: one is enough, and none is missing if the other ever is.
      sandbox={path === EMBED.site ? undefined : sandboxOf(path === EMBED.outside)}
      allow={SITE_ALLOW}
    />
  );
}

/** Code somebody wrote or pasted, away from this Bragnan (ADR-0295). */
function CodeFrame({ code, outside, title }: { code: string; outside: boolean; title: string }) {
  const dark = useComputedColorScheme("dark") === "dark";
  const path = outside ? EMBED.outside : EMBED.alone;
  // The demo has no server to give a page its policy: the document carries it.
  if (DEMO)
    return (
      <iframe
        className={FRAME}
        srcDoc={documentOf(code, { dark, policy: policyOf(outside) })}
        title={title}
        sandbox={sandboxOf(outside)}
      />
    );
  const said = documentOf(code, { dark });
  return <Held key={`${path} ${said}`} path={path} said={said} title={title} />;
}

function SiteFrame({ url, title }: { url: string; title: string }) {
  if (DEMO)
    return (
      <iframe
        className={FRAME}
        src={url}
        title={title}
        sandbox={SITE_SANDBOX}
        allow={SITE_ALLOW}
        loading="lazy"
        referrerPolicy="strict-origin-when-cross-origin"
      />
    );
  return <Held key={url} path={EMBED.site} said={url} title={title} />;
}

/** Whether somebody said yes or no to other sites, kept with the widget. */
export function useAnswer(page: Page, tile: PageTile) {
  const update = useUpdateTile(page.id);
  const notify = useNotify();
  return {
    pending: update.isPending,
    give: (outside: boolean) =>
      update.mutate(
        { tile: tile.id, config: { ...configOf(tile.config), outside } as object as Record<string, never> },
        { onError: notify.error },
      ),
  };
}

/** Turned off by an administrator since it was added: nothing of it runs. */
function Off() {
  const t = useTranslations("pages.site");
  return <p className="m-0 p-4 text-sm text-muted">{t("off")}</p>;
}
const useAllowed = () => {
  const me = useMe().data;
  return !me || !!me.features?.includes("page_embeds");
};

/** Another site, in a frame of its own. One that Bragnan put there waits for somebody to look at its address. */
export function SiteTile({ page, tile, name }: { page: Page; tile: PageTile; name: string }) {
  const t = useTranslations("pages.site");
  const tips = useTranslations("tips.pages");
  const answer = useAnswer(page, tile);
  const allowed = useAllowed();
  const config = configOf(tile.config);
  const url = siteAddress(config.url ?? "");
  if (!allowed) return <Off />;
  if (!url) return null;
  if (config.outside) return <SiteFrame url={url} title={name} />;
  return (
    <div className="flex min-h-full flex-col items-center justify-center gap-3 p-4 text-center">
      <span className="grid size-14 place-items-center rounded-2xl bg-[color-mix(in_srgb,var(--accent)_14%,transparent)] text-accent">
        <IconWorld size={28} stroke={1.5} aria-hidden="true" />
      </span>
      <p className="m-0 max-w-full text-sm font-medium [overflow-wrap:anywhere]" dir="ltr">
        {url}
      </p>
      <p className="m-0 max-w-[420px] text-xs text-muted">
        {t(page.access === "see" ? "waitsOther" : "waits", { site: siteOf(url) })}
      </p>
      {page.access !== "see" && (
        <Explained info={tips("siteShow")}>
          <Button size="sm" loading={answer.pending} onClick={() => answer.give(true)}>
            {t("show")}
          </Button>
        </Explained>
      )}
    </div>
  );
}

export function HtmlTile({ page, tile, name }: { page: Page; tile: PageTile; name: string }) {
  const t = useTranslations("pages.html");
  const tips = useTranslations("tips.pages");
  const answer = useAnswer(page, tile);
  const allowed = useAllowed();
  const { html = "", outside } = configOf(tile.config);
  if (!allowed) return <Off />;
  return (
    <div className="flex h-full flex-col">
      <CodeFrame code={html} outside={outside === true} title={name} />
      {/* Asked once: a no is kept too. */}
      {outside === undefined && page.access !== "see" && namesSites(html) && (
        <div className="flex flex-none flex-wrap items-center gap-x-3 gap-y-1.5 border-0 border-t border-solid border-line px-3 py-2">
          <p className="m-0 min-w-[160px] flex-1 text-xs text-muted">{t("asks")}</p>
          <div className="flex gap-1.5">
            <Explained info={tips("htmlAlone")}>
              <Button
                size="compact-xs"
                variant="default"
                disabled={answer.pending}
                data-reason-shown
                onClick={() => answer.give(false)}
              >
                {t("no")}
              </Button>
            </Explained>
            <Explained info={tips("htmlOutside")}>
              <Button size="compact-xs" loading={answer.pending} onClick={() => answer.give(true)}>
                {t("yes")}
              </Button>
            </Explained>
          </div>
        </div>
      )}
    </div>
  );
}

interface Fields {
  config: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
  /** Goes to another kind of widget with what was typed; absent for one that is there already. */
  onKind?: (kind: TileKind, config: TileConfig) => void;
}

/** The address of a site, or the code it gives to show it elsewhere. */
export function SiteFields({ config, errors, onChange, onKind }: Fields) {
  const t = useTranslations("pages.site");
  const tt = useTranslations("pages.tile");
  const [left, setLeft] = useState(false);
  const typed = config.url ?? "";
  const address = frameAddress(typed);
  const here = !!address && new URL(address).hostname === window.location.hostname;
  const plain = !!address?.startsWith("http:") && window.location.protocol === "https:";
  const plays = usePlayer(address ?? "");
  const [asked] = useDebouncedValue(here || plain || plays ? null : address, 600);
  const refuses = useFraming(asked).data?.allowed === false && asked === address;
  const site = address ? siteOf(address) : "";
  return (
    <div className="flex flex-col gap-2">
      <TextInput
        data-autofocus
        inputMode="url"
        label={t("url")}
        description={t("urlAbout")}
        placeholder="https://"
        maxLength={4000}
        value={typed}
        error={errors.url ?? (left && typed.trim() && !address ? tt("linkWrong") : undefined)}
        onBlur={() => setLeft(true)}
        onFocus={() => setLeft(false)}
        onChange={(e) => onChange({ url: e.currentTarget.value })}
      />
      {here && <Notice tone="warn">{t("here")}</Notice>}
      {plain && <Notice tone="warn">{t("plain", { site })}</Notice>}
      {refuses && <Notice tone="warn">{t("refuses", { site })}</Notice>}
      {plays && (
        <Notice tone="warn">
          {t("plays", { name: plays.name })}{" "}
          {onKind && (
            <Switched onClick={() => onKind("media", { url: address ?? typed })}>{t("toMedia")}</Switched>
          )}
        </Notice>
      )}
      <p className="m-0 text-xs text-muted">{t("before")}</p>
    </div>
  );
}

const Switched = ({ onClick, children }: { onClick: () => void; children: string }) => (
  <Button className="mt-1.5" size="compact-xs" variant="default" onClick={onClick}>
    {children}
  </Button>
);

/** Code, with what it makes under it. */
export function HtmlFields({ config, errors, onChange, onKind }: Fields) {
  const t = useTranslations("pages.html");
  const code = config.html ?? "";
  const [shown] = useDebouncedValue(code, 500);
  const outside = config.outside === true;
  const frame = onlyFrame(code);
  const long = new TextEncoder().encode(code).length > MOST_CODE;
  return (
    <>
      <Textarea
        data-autofocus
        label={t("code")}
        description={t("codeAbout")}
        placeholder="<h1>…</h1>"
        autosize
        minRows={7}
        maxRows={16}
        spellCheck={false}
        styles={{ input: { fontFamily: "var(--mantine-font-family-monospace)", fontSize: 12.5 } }}
        dir="ltr"
        value={code}
        error={errors.html ?? (long ? t("long") : undefined)}
        onChange={(e) => onChange({ ...config, html: e.currentTarget.value })}
      />
      {frame ? (
        <Notice tone="warn">
          {t("onlyFrame", { site: siteOf(frame) })}{" "}
          {onKind && <Switched onClick={() => onKind("site", { url: frame })}>{t("toSite")}</Switched>}
        </Notice>
      ) : (
        namesSites(code) && !outside && <Notice tone="warn">{t("names")}</Notice>
      )}
      <Switch
        label={t("outside")}
        description={t("outsideAbout")}
        checked={outside}
        onChange={(e) => onChange({ ...config, outside: e.currentTarget.checked })}
      />
      {shown.trim() && (
        <section
          aria-label={t("preview")}
          className="flex h-[240px] overflow-hidden rounded-xl border border-line"
        >
          <CodeFrame code={shown} outside={outside} title={t("preview")} />
        </section>
      )}
    </>
  );
}
