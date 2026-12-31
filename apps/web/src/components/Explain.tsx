"use client";

import {
  Badge,
  Button,
  Tooltip,
  type BadgeProps,
  type ButtonProps,
  type FloatingPosition,
} from "@mantine/core";
import { IconBook2, type Icon as TablerIcon } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { cloneElement, type ReactElement, type ReactNode } from "react";
import { docsUrl } from "@/lib/docs";

/** The words of a text, for an attribute; nothing for what is drawn. */
const said = (text: ReactNode) => (typeof text === "string" ? text : "");

/**
 * Wraps a control that may be disabled and says why on hover, focus or touch. A disabled control
 * gets no pointer events of its own, so the wrapper takes them, and takes the focus while it is off.
 * Every disabled control whose reason is not obvious uses this.
 */
export function DisabledReason({
  reason,
  info,
  children,
  className,
}: {
  /** Why it is off; null or undefined when it is on. */
  reason: ReactNode | null | undefined;
  /** What it does, said while it is on, when its name alone does not say it (`Explained`). */
  info?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <Tooltip
      label={reason || info}
      disabled={!reason && !info}
      multiline
      w="max-content"
      maw={280}
      // A long name (a setting, an address) wraps instead of leaving the bubble.
      style={{ overflowWrap: "anywhere" }}
      events={{ hover: true, focus: true, touch: true }}
    >
      <span
        className={className ?? "inline-flex"}
        tabIndex={reason ? 0 : undefined}
        // Read by the menu of a right-click too (lib/rightClick.ts).
        data-disabled-reason={reason ? said(reason) : undefined}
        data-info={said(info) || undefined}
      >
        {children}
      </span>
    </Tooltip>
  );
}

/** A button whose name alone does not say what it does, or what it changes: says it on hover, focus or touch. */
export function Explained({
  info,
  quiet,
  position,
  children,
}: {
  info: ReactNode;
  /** Pressed already: what it brought is not covered. */
  quiet?: boolean;
  /** Where what is above it has to stay readable. */
  position?: FloatingPosition;
  children: ReactElement<{ "data-info"?: string }>;
}) {
  return (
    <Tooltip
      label={info}
      disabled={quiet}
      position={position}
      multiline
      w="max-content"
      maw={280}
      events={{ hover: true, focus: true, touch: true }}
    >
      {cloneElement(children, said(info) ? { "data-info": said(info) } : {})}
    </Tooltip>
  );
}

/** A badge can be read with the keyboard, unless it is inside a button, which holds one stop only. */
function focusable(badge: HTMLDivElement | null) {
  if (badge && !badge.closest("button, a, summary")) badge.tabIndex = 0;
}

/** A badge that explains its word ("default", "shared"…) on hover, focus or touch. */
export function InfoBadge({
  info,
  children,
  ...badge
}: BadgeProps & { info: ReactNode; children: ReactNode }) {
  return (
    <Tooltip
      label={info}
      multiline
      w="max-content"
      maw={280}
      events={{ hover: true, focus: true, touch: true }}
    >
      <Badge {...badge} ref={focusable}>
        {children}
      </Badge>
    </Tooltip>
  );
}

/** A number or a date in a line of small print: an icon, and on hover, focus or touch what it counts. */
export function Fact({
  icon: Icon,
  info,
  children,
}: {
  icon: TablerIcon;
  info: string;
  children: ReactNode;
}) {
  return (
    <Tooltip
      label={info}
      multiline
      w="max-content"
      maw={280}
      events={{ hover: true, focus: true, touch: true }}
    >
      <span tabIndex={0} className="inline-flex items-center gap-1 rounded">
        <Icon size={13} stroke={1.7} className="shrink-0" aria-hidden="true" />
        {children}
      </span>
    </Tooltip>
  );
}

/** The page of the documentation that explains what is set outside of the app. */
export function GuideLink({ page }: { page: `docs/${string}` }) {
  const t = useTranslations("options");
  return (
    <Button
      component="a"
      href={docsUrl(page)}
      target="_blank"
      rel="noopener noreferrer"
      size="xs"
      variant="default"
      className="self-start"
      leftSection={<IconBook2 size={14} aria-hidden="true" />}
    >
      {t("guide")}
    </Button>
  );
}

/** A badge that holds a word a person chose (a tag, a label): there is nothing to explain. */
export function WordBadge({ children, ...badge }: BadgeProps & { children: ReactNode }) {
  return <Badge {...badge}>{children}</Badge>;
}

/** A form's submit button: while something is missing it is off, and says so. */
export function SubmitButton({
  disabled,
  reason,
  children,
  ...props
}: Omit<ButtonProps, "type"> & { reason?: string; children: ReactNode }) {
  const t = useTranslations("common");
  return (
    <DisabledReason reason={disabled ? (reason ?? t("fillRequired")) : null}>
      <Button {...props} type="submit" disabled={disabled}>
        {children}
      </Button>
    </DisabledReason>
  );
}
