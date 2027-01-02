"use client";

import { ActionIcon, Menu, Tooltip, UnstyledButton } from "@mantine/core";
import { IconArrowLeft, IconArrowRight, IconUserOff, IconX } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import type { TileItem } from "@bragnan/client/pages";
import { isStranger, type PersonLook } from "@bragnan/client/turns";
import { Avatar } from "../Avatar";
import { Explained } from "../Explain";

/**
 * Somebody who takes turns, in the field where they are chosen: their picture and their name, tinted when they have an account,
 * grey with the reason when theirs is closed or out of reach. Pressed, it moves them or takes them off; those of a group do neither.
 */
export function PersonBadge({
  person,
  look,
  onMove,
  onRemove,
}: {
  person: TileItem;
  look?: PersonLook;
  /** One place earlier or later; what cannot be done is not offered. */
  onMove?: { earlier?: () => void; later?: () => void };
  onRemove?: () => void;
}) {
  const t = useTranslations("pages.turns");
  const tint = person.gone
    ? "border-dashed border-line text-muted"
    : isStranger(person)
      ? "border-[var(--mantine-color-error)] text-[var(--mantine-color-error)]"
      : person.user
        ? "border-transparent bg-[color-mix(in_srgb,var(--accent)_14%,transparent)]"
        : "border-line bg-surface";
  const face = (
    <span className="inline-flex min-w-0 items-center gap-1.5">
      {person.gone ? (
        <span className="grid size-[22px] shrink-0 place-items-center rounded-full bg-[color-mix(in_srgb,var(--muted)_18%,transparent)]">
          <IconUserOff size={13} aria-hidden="true" />
        </span>
      ) : (
        <Avatar name={person.text} avatar={look} size={22} />
      )}
      <span className={`truncate text-[13px] font-medium ${person.gone ? "line-through" : ""}`} dir="auto">
        {person.text}
      </span>
    </span>
  );
  const box = `inline-flex h-7 max-w-full select-none items-center gap-0.5 rounded-full border ps-[2px] ${tint}`;
  const why = person.gone ? t("gone", { name: person.text }) : person.group ? t("byGroup") : null;
  if (!onRemove)
    return (
      <Explained info={why}>
        <span className={`${box} pe-2.5`} tabIndex={0} data-testid="person" data-group>
          {face}
        </span>
      </Explained>
    );
  const pressed = (
    <UnstyledButton
      className="inline-flex min-w-0 cursor-grab rounded-full"
      aria-label={t("change", { name: person.text })}
    >
      {face}
    </UnstyledButton>
  );
  return (
    <span className={`${box} pe-1`} data-testid="person" data-gone={person.gone || undefined}>
      <Menu position="bottom-start" withinPortal>
        {why ? (
          <Explained info={why}>
            <Menu.Target>{pressed}</Menu.Target>
          </Explained>
        ) : (
          <Menu.Target>{pressed}</Menu.Target>
        )}
        <Menu.Dropdown>
          {onMove?.earlier && (
            <Menu.Item leftSection={<IconArrowLeft size={15} aria-hidden="true" />} onClick={onMove.earlier}>
              {t("earlier")}
            </Menu.Item>
          )}
          {onMove?.later && (
            <Menu.Item leftSection={<IconArrowRight size={15} aria-hidden="true" />} onClick={onMove.later}>
              {t("later")}
            </Menu.Item>
          )}
          <Menu.Item leftSection={<IconX size={15} aria-hidden="true" />} onClick={onRemove}>
            {t("takeOff")}
          </Menu.Item>
        </Menu.Dropdown>
      </Menu>
      <Tooltip label={t("takeOffWho", { name: person.text })}>
        <ActionIcon
          size={18}
          radius="xl"
          variant="subtle"
          color="gray"
          aria-label={t("takeOffWho", { name: person.text })}
          onClick={onRemove}
        >
          <IconX size={12} aria-hidden="true" />
        </ActionIcon>
      </Tooltip>
    </span>
  );
}
