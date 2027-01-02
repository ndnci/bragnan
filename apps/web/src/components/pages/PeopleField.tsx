"use client";

import { Combobox, Loader, Textarea, useCombobox } from "@mantine/core";
import { useDebouncedValue } from "@mantine/hooks";
import { useFormatter, useTranslations } from "next-intl";
import { useRef, useState } from "react";
import { ITEM_WORDS, type TileConfig } from "@bragnan/client/pages";
import {
  mentionAt,
  MOST_PEOPLE,
  peopleIn,
  strangers,
  WHOLE_PAGE,
  writtenPeople,
  type PagePerson,
} from "@bragnan/client/turns";
import { usePagePeople } from "@/lib/pages";
import { MultiSelect } from "../Select";

/** How long a search waits for the rest of what is typed. */
const TYPING_MS = 250;

/**
 * Who takes turns (ADR-0308): everyone of the page or of a space, and names, one per line. An `@` opens the list of those who have
 * an account, by page and by space; whoever it is written for has no account to need.
 */
export function PeopleField({
  page,
  config,
  was,
  errors,
  onChange,
}: {
  page: string;
  config: TileConfig;
  /** As it was when the form was opened. */
  was: TileConfig;
  errors: Record<string, string>;
  onChange: (config: TileConfig) => void;
}) {
  const t = useTranslations("pages.turns");
  const tl = useTranslations("pages.lines");
  const format = useFormatter();
  const offered = usePagePeople(page);
  const [text, setText] = useState(() => writtenPeople(was.items ?? []));
  const [picked, setPicked] = useState<PagePerson[]>([]);
  const [at, setAt] = useState<number | null>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const list = useCombobox({ onDropdownClose: () => list.resetSelectedOption() });
  const mention = at === null ? null : mentionAt(text, at);
  const said = mention?.said ?? "";
  const [asked] = useDebouncedValue(said, TYPING_MS);
  const found = usePagePeople(page, asked, mention !== null);
  const searching = mention !== null && (asked !== said || found.isFetching);

  const groups = config.with ?? [];
  const people = config.items ?? [];
  const change = (now: string, chosen = picked, whole = groups) =>
    onChange({
      ...config,
      with: whole.length ? whole : undefined,
      items: peopleIn(now, was.items ?? [], chosen, whole, offered.data),
    });
  const write = (now: string, cursor: number, chosen = picked) => {
    setText(now);
    setAt(cursor);
    change(now, chosen);
    if (mentionAt(now, cursor)) {
      list.openDropdown();
      list.updateSelectedOptionIndex("active");
    } else list.closeDropdown();
  };
  const sections = [
    { id: WHOLE_PAGE, name: t("ofPage"), people: found.data?.page ?? [] },
    ...(found.data?.spaces ?? []),
  ].filter((s) => s.people.length > 0);
  const pick = (value: string) => {
    const user = value.slice(value.indexOf(":") + 1);
    const who = sections.flatMap((s) => s.people).find((p) => p.user === user);
    if (!who || !mention) return;
    // The line says their name, and the cursor is on the one after.
    const before = `${text.slice(0, mention.from)}@${who.name}\n`;
    const chosen = [...picked, who];
    setPicked(chosen);
    write(before + text.slice(mention.to).replace(/^\n/, ""), before.length, chosen);
    list.closeDropdown();
    requestAnimationFrame(() => {
      field.current?.focus();
      field.current?.setSelectionRange(before.length, before.length);
    });
  };
  const brought = people.filter((p) => p.group).map((p) => p.text);
  const unknown = strangers(people)[0];
  const wrong =
    people.length > MOST_PEOPLE
      ? tl("many", { max: MOST_PEOPLE })
      : people.some((p) => p.text.length > ITEM_WORDS)
        ? tl("long", { max: ITEM_WORDS })
        : unknown && !mention
          ? t("nobody", { name: unknown.text })
          : errors.items;
  return (
    <>
      <MultiSelect
        label={t("groups")}
        description={t("groupsAbout")}
        placeholder={groups.length ? undefined : t("noGroup")}
        disabled={offered.isPending}
        value={groups}
        error={errors.with}
        data={[
          { value: WHOLE_PAGE, label: t("everyonePage") },
          ...(offered.data?.spaces ?? []).map((s) => ({
            value: s.id,
            label: t("everyoneSpace", { space: s.name }),
          })),
        ]}
        onChange={(whole) => change(text, picked, whole)}
      />
      {brought.length > 0 && (
        <p className="-mt-2 mb-0 text-xs text-muted" data-testid="brought">
          {t("brought", { names: format.list(brought, { type: "conjunction" }) })}
        </p>
      )}
      <Combobox store={list} onOptionSubmit={pick} position="bottom-start" withinPortal>
        <Combobox.Target withKeyboardNavigation={list.dropdownOpened} withExpandedAttribute>
          <Textarea
            ref={field}
            label={t("people")}
            description={t("peopleAbout")}
            autosize
            minRows={3}
            maxRows={12}
            value={text}
            error={wrong}
            onChange={(e) => write(e.currentTarget.value, e.currentTarget.selectionStart)}
            onClick={(e) => setAt(e.currentTarget.selectionStart)}
            onKeyUp={(e) => setAt(e.currentTarget.selectionStart)}
            onBlur={() => {
              list.closeDropdown();
              setAt(null);
            }}
          />
        </Combobox.Target>
        <Combobox.Dropdown hidden={!mention}>
          <Combobox.Options mah={260} className="overflow-y-auto" aria-label={t("choose")}>
            {sections.map((s) => (
              <Combobox.Group key={s.id} label={s.name}>
                {s.people.map((p) => (
                  <Combobox.Option key={p.user} value={`${s.id}:${p.user}`}>
                    <span dir="auto">{p.name}</span>
                  </Combobox.Option>
                ))}
              </Combobox.Group>
            ))}
            {sections.length === 0 && (
              <Combobox.Empty>
                {searching ? <Loader size="xs" aria-label={t("searching")} /> : t("noneFound")}
              </Combobox.Empty>
            )}
          </Combobox.Options>
        </Combobox.Dropdown>
      </Combobox>
    </>
  );
}
