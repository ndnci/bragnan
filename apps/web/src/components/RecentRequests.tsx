"use client";

import { ActionIcon, Loader, TextInput, Tooltip } from "@mantine/core";
import { Popover } from "@/components/Popover";
import { useDebouncedValue } from "@mantine/hooks";
import { IconHistory, IconSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { type RecentRequest, useRecentRequests } from "@/lib/api";
import { useRelativeTime } from "@/lib/time";

/**
 * The person's recent requests, from the composer: reopen one to see its result again and carry
 * on in that conversation, without a chat log on the main screen.
 */
export function RecentRequests({ onOpen }: { onOpen: (r: RecentRequest) => void }) {
  const t = useTranslations("composer.recent");
  const ago = useRelativeTime();
  const [opened, setOpened] = useState(false);
  const [query, setQuery] = useState("");
  const [q] = useDebouncedValue(query.trim(), 250);
  const recent = useRecentRequests(q, opened);
  const list = recent.data ?? [];
  return (
    <Popover
      opened={opened}
      onChange={setOpened}
      position="top-start"
      width={360}
      shadow="md"
      radius="lg"
      trapFocus
      returnFocus
    >
      <Popover.Target>
        <Tooltip label={t("open")} disabled={opened}>
          <ActionIcon
            variant={opened ? "light" : "subtle"}
            color={opened ? "accent" : "gray"}
            size={35}
            aria-label={t("open")}
            data-testid="recent-requests"
            aria-expanded={opened}
            onClick={() => setOpened((o) => !o)}
          >
            <IconHistory size={20} stroke={1.6} />
          </ActionIcon>
        </Tooltip>
      </Popover.Target>
      {/* Named here: the target sits in a tooltip, which drops the id Mantine labels the dialog by. */}
      <Popover.Dropdown p="xs" aria-label={t("title")} aria-labelledby={undefined}>
        <div className="flex flex-col gap-2">
          <TextInput
            size="xs"
            aria-label={t("search")}
            placeholder={t("search")}
            leftSection={<IconSearch size={14} aria-hidden="true" />}
            rightSection={recent.isFetching ? <Loader size={12} color="accent" /> : null}
            value={query}
            onChange={(e) => setQuery(e.currentTarget.value)}
          />
          {recent.isError ? (
            <p className="m-0 px-1 py-2 text-xs text-muted">{t("error")}</p>
          ) : list.length === 0 && !recent.isLoading ? (
            <p className="m-0 px-1 py-2 text-xs text-muted">{q ? t("noMatch") : t("empty")}</p>
          ) : (
            <ul
              className="m-0 flex max-h-[320px] list-none flex-col overflow-y-auto p-0"
              aria-label={t("title")}
            >
              {list.map((r) => (
                <li key={r.run_id}>
                  <button
                    type="button"
                    className="flex w-full flex-col gap-0.5 rounded-lg px-2 py-1.5 text-start hover:bg-surface-2 focus-visible:bg-surface-2"
                    onClick={() => {
                      setOpened(false);
                      setQuery("");
                      onOpen(r);
                    }}
                  >
                    <span className="line-clamp-2 text-[13px]">{r.question}</span>
                    <span className="text-[11px] text-muted">
                      {ago(r.created_at)}
                      {r.context_title && ` · ${t("topic", { title: r.context_title })}`}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      </Popover.Dropdown>
    </Popover>
  );
}
