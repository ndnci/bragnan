"use client";

import { ActionIcon, Button, Menu, Pagination, TextInput, Tooltip, UnstyledButton } from "@mantine/core";
import {
  IconDots,
  IconHome,
  IconPlus,
  IconSearch,
  IconSettings,
  IconShare2,
  IconTrash,
  IconUserMinus,
} from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { MOST_PAGES, pagesWith, startsFor, startTiles, type Start } from "@bragnan/client/pages";
import { fold } from "@bragnan/client/table";
import { useMe } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { isOwn, mayChange, useDeletePage, useLeavePage, usePages, type Page } from "@/lib/pages";
import { useFirstPage } from "@/lib/preferences";
import { useUi } from "@/lib/store";
import { useRelativeTime } from "@/lib/time";
import { useSure } from "@/lib/useSure";
import { DisabledReason, InfoBadge } from "../Explain";
import { Alert } from "../Alert";
import { ListSkeleton, useNotify } from "../panels/ui";
import { AskForPage } from "./AskForPage";
import { PageData } from "./data";
import { PageMark, useTone } from "./meta";
import { behindUrl } from "./Behind";
import { Miniature } from "./Miniature";
import { PageForm } from "./PageForm";
import { PageSettings } from "./PageSettings";
import { PageBadges, SharePage } from "./SharePage";

/** Cards on one page of the list. */
const PER_PAGE = 12;
/** From this many, looking for one by its words is quicker than by its picture. */
const SEARCHED_FROM = 7;

/** Every page at once, as cards with a picture of each. */
export function Overview() {
  const t = useTranslations("pages");
  const tips = useTranslations("tips.pages");
  const ta = useTranslations();
  const pages = usePages();
  const [search, setSearch] = useState("");
  const [at, setAt] = useState(1);
  const [form, setForm] = useState<{ start?: Start } | null>(null);
  const all = pages.data ?? [];
  const found = pagesWith(all, search, fold);
  const last = Math.max(1, Math.ceil(found.length / PER_PAGE));
  const shown = Math.min(at, last);
  // Those of others are not counted.
  const full = all.filter(isOwn).length >= MOST_PAGES;

  return (
    <div className="mx-auto flex w-full max-w-[1240px] flex-col gap-6" data-place={t("title")}>
      <div className="flex flex-wrap items-center gap-3">
        <div className="min-w-0 flex-1">
          <h1 className="m-0 text-[26px] font-medium tracking-[-0.6px]">{t("title")}</h1>
          <p className="m-0 mt-1 text-sm text-muted">{t("intro")}</p>
        </div>
        {all.length >= SEARCHED_FROM && (
          <TextInput
            type="search"
            aria-label={t("search")}
            placeholder={t("search")}
            leftSection={<IconSearch size={16} aria-hidden="true" />}
            value={search}
            className="w-[240px] max-sm:w-full"
            onChange={(e) => {
              setSearch(e.currentTarget.value);
              setAt(1);
            }}
          />
        )}
        {all.length > 0 && (
          // A right-click beside the cards offers it too (ADR-0275).
          <div data-place-acts="screen" className="contents">
            <DisabledReason reason={full ? t("full", { max: MOST_PAGES }) : null} info={tips("new")}>
              <Button
                leftSection={<IconPlus size={16} aria-hidden="true" />}
                disabled={full}
                onClick={() => setForm({})}
              >
                {t("new")}
              </Button>
            </DisabledReason>
          </div>
        )}
      </div>

      {pages.isError && !pages.data ? (
        <Alert color="red">{errorMessage(pages.error, ta)}</Alert>
      ) : !pages.data ? (
        <ListSkeleton rows={4} />
      ) : all.length === 0 ? (
        <>
          <AskForPage />
          <Starts onStart={(start) => setForm({ start })} />
        </>
      ) : found.length === 0 ? (
        <p className="m-0 text-sm text-muted">{t("noneFound", { words: search.trim() })}</p>
      ) : (
        <ul className="page-cards" aria-label={t("title")}>
          {found.slice((shown - 1) * PER_PAGE, shown * PER_PAGE).map((p) => (
            <PageCard key={p.id} page={p} />
          ))}
        </ul>
      )}
      {last > 1 && (
        <Pagination
          className="self-center"
          total={last}
          value={shown}
          onChange={setAt}
          getItemProps={(n) => ({ "aria-label": t("list.at", { n }) })}
          getControlProps={(control) => ({ "aria-label": t(`list.${control}`) })}
        />
      )}
      {form && <PageForm start={form.start} onClose={() => setForm(null)} />}
    </div>
  );
}

/** Nobody has a page yet: what each start gives, in a picture. */
function Starts({ onStart }: { onStart: (start: Start) => void }) {
  const t = useTranslations("pages.starts");
  const me = useMe().data;
  return (
    <section aria-labelledby="page-starts" className="flex flex-col gap-3">
      <h2 id="page-starts" className="m-0 text-base font-medium">
        {t("title")}
      </h2>
      <p className="m-0 text-sm text-muted">{t("about")}</p>
      <ul className="page-cards">
        {startsFor(me).map((start) => (
          <li key={start} className="page-card">
            <UnstyledButton className="page-card-open" onClick={() => onStart(start)}>
              <Miniature tiles={startTiles(start, me)} />
              <span className="block px-4 pb-4 pt-3">
                <span className="block text-[15px] font-medium">{t(`${start}.name`)}</span>
                <span className="block text-[13px] text-muted">{t(`${start}.about`)}</span>
              </span>
            </UnstyledButton>
          </li>
        ))}
      </ul>
    </section>
  );
}

function PageCard({ page }: { page: Page }) {
  const t = useTranslations("pages");
  const ago = useRelativeTime();
  const go = useUi((s) => s.go);
  const tone = useTone();
  const sure = useSure();
  const remove = useDeletePage();
  const leave = useLeavePage();
  const notify = useNotify();
  const [first, setFirst] = useFirstPage();
  const opens = first === page.id;
  const [sharing, setSharing] = useState(false);
  const [settings, setSettings] = useState(false);
  const own = isOwn(page);
  const src = behindUrl(page, true);
  return (
    <li className="page-card" style={tone(page.colour)} data-testid="page-card">
      <UnstyledButton
        className="page-card-open"
        data-does={t("tile.open", { name: page.name })}
        onClick={() => go({ panel: null, pages: page.id })}
      >
        <Miniature tiles={page.tiles} behind={src && page.picture ? { src, looks: page.picture } : null} />
        <span className="flex items-center gap-3 px-3.5 pb-3.5 pt-3 pe-12">
          <PageMark page={page} />
          <span className="min-w-0">
            <span className="block truncate text-[15px] font-medium" dir="auto">
              {page.name}
            </span>
            <span className="block truncate text-xs text-muted">
              {page.owner != null
                ? t("share.by", { name: page.owner })
                : t("holds", { count: page.tiles.length })}{" "}
              · {ago(page.updated_at)}
            </span>
          </span>
        </span>
      </UnstyledButton>
      {(opens || page.shared || page.on_the_web) && (
        <span className="absolute end-2.5 top-2.5 flex gap-1.5">
          {opens && (
            <InfoBadge
              info={t("first.badgeInfo")}
              className="normal-case!"
              leftSection={<IconHome size={12} aria-hidden="true" />}
            >
              {t("first.badge")}
            </InfoBadge>
          )}
          <PageBadges page={page} />
        </span>
      )}
      <Menu position="bottom-end" withinPortal>
        <Tooltip label={t("more", { name: page.name })}>
          <Menu.Target>
            <ActionIcon
              variant="subtle"
              color="gray"
              className="absolute! end-2.5 bottom-4"
              aria-label={t("more", { name: page.name })}
            >
              <IconDots size={18} aria-hidden="true" />
            </ActionIcon>
          </Menu.Target>
        </Tooltip>
        <Menu.Dropdown>
          {mayChange(page) && (
            <Menu.Item
              leftSection={<IconSettings size={16} aria-hidden="true" />}
              onClick={() => setSettings(true)}
            >
              {t("settings.open")}
            </Menu.Item>
          )}
          <Menu.Item
            leftSection={<IconHome size={16} aria-hidden="true" />}
            onClick={() => setFirst(opens ? "" : page.id)}
          >
            <span className="block">{t(opens ? "first.undo" : "first.do")}</span>
            <span className="block max-w-[250px] text-xs text-muted">
              {t(opens ? "first.undoAbout" : "first.doAbout")}
            </span>
          </Menu.Item>
          {own ? (
            <>
              <Menu.Item
                leftSection={<IconShare2 size={16} aria-hidden="true" />}
                onClick={() => setSharing(true)}
              >
                {t("share.menu")}
              </Menu.Item>
              <Menu.Item
                color="red"
                leftSection={<IconTrash size={16} aria-hidden="true" />}
                onClick={() =>
                  void sure("page", { name: page.name }, () =>
                    remove.mutate(page.id, { onError: notify.error }),
                  )
                }
              >
                {t("delete")}
              </Menu.Item>
            </>
          ) : (
            <Menu.Item
              color="red"
              leftSection={<IconUserMinus size={16} aria-hidden="true" />}
              onClick={() =>
                void sure("pageLeave", { name: page.name, owner: page.owner ?? "" }, () =>
                  leave.mutate(page.id, { onError: notify.error }),
                )
              }
            >
              {t("share.leave")}
            </Menu.Item>
          )}
        </Menu.Dropdown>
      </Menu>
      {sharing && <SharePage page={page} onClose={() => setSharing(false)} />}
      {settings && (
        <PageData page={page}>
          <PageSettings page={page} onClose={() => setSettings(false)} />
        </PageData>
      )}
    </li>
  );
}
