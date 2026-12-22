"use client";

import { Button, TextInput } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { IconSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { useSearchRequests } from "@/lib/requests";
import { useUi } from "@/lib/store";
import { Empty, ListSkeleton } from "../ui";
import { FoundRow } from "./FoundRow";

/** The requests that hold every word that is typed, in the question, the answer or the topic. */
export function SearchRequests() {
  const t = useTranslations("allRequests");
  const open = useUi((s) => s.openRequest);
  const [q, setQ] = useState("");
  const [words] = useDebouncedValue(q.trim(), 250);
  const found = useSearchRequests(words);
  const list = found.data?.pages.flat() ?? [];
  return (
    <div className="flex flex-col gap-4">
      <TextInput
        data-autofocus
        label={t("searchLabel")}
        description={t("searchAbout")}
        leftSection={<IconSearch size={16} aria-hidden="true" />}
        maxLength={200}
        value={q}
        onChange={(e) => setQ(e.currentTarget.value)}
      />
      {!words ? null : found.isLoading ? (
        <ListSkeleton />
      ) : found.isError ? (
        <Empty>{t("failed")}</Empty>
      ) : list.length === 0 ? (
        <Empty>{t("noneFound")}</Empty>
      ) : (
        <ul className="m-0 flex list-none flex-col gap-2 p-0" aria-label={t("found")}>
          {list.map((r) => (
            <FoundRow
              key={r.run_id}
              title={r.question}
              topic={r.title}
              state={r.state}
              at={r.created_at}
              onOpen={() => open({ id: r.run_id, question: r.question, conversationId: r.conversation_id })}
            >
              {r.excerpt}
            </FoundRow>
          ))}
        </ul>
      )}
      {words && found.hasNextPage && (
        <Button
          size="xs"
          variant="default"
          className="self-center"
          loading={found.isFetchingNextPage}
          onClick={() => void found.fetchNextPage()}
        >
          {t("moreFound")}
        </Button>
      )}
    </div>
  );
}
