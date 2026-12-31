"use client";

import { Menu } from "@mantine/core";
import {
  IconArrowLeft,
  IconExternalLink,
  IconEye,
  IconLink,
  IconPalette,
  IconRefresh,
  IconSquareCheck,
  IconSearch,
  IconSettings,
  type Icon,
} from "@tabler/icons-react";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { Fragment, useEffect, useRef, useState } from "react";
import { asWritten, copyText } from "@/lib/copyAnswer";
import { readAgain } from "@/lib/changes";
import { hrefOf } from "@/lib/history";
import { useRightClick } from "@/lib/preferences";
import { browsersOwn, inGroups, placeAt, thingAt, type Act, type Thing } from "@/lib/rightClick";
import { pathOf } from "@/lib/routes";
import { useUi } from "@/lib/store";
import { THEMES, useTheme } from "./Header";
import { MenuChoice } from "./MenuChoice";
import { useNotify } from "./panels/ui";
import { openSearch } from "./Search";

/** More than this in one menu, and the last ones go in a menu of their own. */
const MOST = 8;
/** A finger that stays this long on a button of a thing asks what can be done with it. */
const LONG_MS = 500;
/** Further than this, it scrolls. */
const MOVED = 10;
/** They answer a long press, or a drag, in their own way. */
const HELD = "[data-held], [aria-roledescription], [draggable=true]";

interface Opened {
  x: number;
  y: number;
  thing: Thing | null;
  /** A screen of Bragnan the pointer is on a link to. */
  link: string | null;
  /** Each one is a new menu: it plays its opening where the pointer is now. */
  n: number;
}

/** The menu of a right-click, everywhere in the app (ADR-0275). Mounted once, for who is signed in. */
export function RightClick() {
  const t = useTranslations("rightClick");
  const [on] = useRightClick();
  const [at, setAt] = useState<Opened | null>(null);
  const [shown, setShown] = useState(false);
  const says = useRef({ open: "", close: "" });
  useEffect(() => {
    says.current = { open: t("open"), close: t("close") };
  }, [t]);

  useEffect(() => {
    if (!on) return;
    let n = 0;
    const show = (target: Element, x: number, y: number) => {
      const thing = thingAt(target, says.current);
      const link = target.closest<HTMLAnchorElement>("a[href]")?.href ?? null;
      const [only] = thing?.acts ?? [];
      // A thing whose one button is a menu shows that menu.
      const own = thing?.acts.length === 1 && thing.element.querySelector("[aria-haspopup=menu]");
      if (only && own) return only.run?.();
      n += 1;
      setAt({ x, y, link, n, thing: thing ?? placeAt(target, says.current) });
      setShown(true);
    };
    const onMenu = (e: MouseEvent) => {
      const target = e.target;
      if (e.defaultPrevented || e.shiftKey || !(target instanceof Element)) return;
      if (target.closest("[data-right-click]")) return e.preventDefault();
      // A finger: the press below decides, words stay selectable.
      if ((e as globalThis.PointerEvent).pointerType === "touch") {
        if (held) e.preventDefault();
        return;
      }
      if (browsersOwn(target)) return;
      e.preventDefault();
      const box = target.getBoundingClientRect();
      // From the keyboard: under what has the focus.
      const keyboard = e.clientX === 0 && e.clientY === 0;
      show(target, keyboard ? box.left : e.clientX, keyboard ? box.bottom : e.clientY);
    };

    let wait = 0;
    let held = false;
    let from: { x: number; y: number } | null = null;
    const stop = () => {
      window.clearTimeout(wait);
      from = null;
    };
    const onDown = (e: PointerEvent) => {
      stop();
      held = false;
      const target = e.target;
      if (e.pointerType !== "touch" || !e.isPrimary || !(target instanceof Element)) return;
      const button = target.closest("button, a[href], [role=option]");
      if (!button || target.closest(HELD) || browsersOwn(target) || !thingAt(target, says.current)) return;
      from = { x: e.clientX, y: e.clientY };
      wait = window.setTimeout(() => {
        held = true;
        show(target, e.clientX, e.clientY);
      }, LONG_MS);
    };
    const onMove = (e: PointerEvent) => {
      if (from && Math.hypot(e.clientX - from.x, e.clientY - from.y) > MOVED) stop();
    };
    // Lifting the finger that opened the menu does not press what is under it.
    const onClick = (e: MouseEvent) => {
      if (!held || !e.isTrusted) return;
      held = false;
      e.preventDefault();
      e.stopPropagation();
    };
    document.addEventListener("contextmenu", onMenu);
    document.addEventListener("pointerdown", onDown);
    document.addEventListener("pointermove", onMove);
    document.addEventListener("pointerup", stop);
    document.addEventListener("pointercancel", stop);
    document.addEventListener("click", onClick, true);
    return () => {
      stop();
      document.removeEventListener("contextmenu", onMenu);
      document.removeEventListener("pointerdown", onDown);
      document.removeEventListener("pointermove", onMove);
      document.removeEventListener("pointerup", stop);
      document.removeEventListener("pointercancel", stop);
      document.removeEventListener("click", onClick, true);
    };
  }, [on]);

  if (!at) return null;
  return (
    <Menu
      key={at.n}
      opened={shown}
      onChange={setShown}
      position="bottom-start"
      offset={2}
      withinPortal
      // Over the windows it is asked in, under the questions it leads to.
      zIndex={390}
      width="max-content"
    >
      <Menu.Target>
        <span
          aria-hidden="true"
          className="pointer-events-none fixed h-0 w-0"
          style={{ left: at.x, top: at.y }}
        />
      </Menu.Target>
      <Menu.Dropdown
        data-right-click
        data-testid="right-click"
        maw={300}
        // It scrolls only where it may not fit: a menu of its own opens inside it, and would be cut at its edge.
        className="[@media(max-height:640px)]:max-h-[80dvh] [@media(max-height:640px)]:overflow-y-auto"
      >
        <What at={at} />
      </Menu.Dropdown>
    </Menu>
  );
}

function What({ at: { thing, link } }: { at: Opened }) {
  const t = useTranslations("rightClick");
  // What opens a thing is most often its whole row, and a box to tick is not a drawing.
  const acts = thing?.acts.map((a) => {
    const Sign = a.label === t("open") ? IconEye : a.on === undefined ? null : IconSquareCheck;
    return Sign && !a.icon && !a.sign ? { ...a, sign: <Sign size={16} stroke={1.7} /> } : a;
  });
  const groups = acts ? inGroups(acts, [t("open"), t("close")]) : [];
  // A thing with little to offer leaves room for what the screen can do.
  const screen =
    !thing || thing.acts.length < 2 || thing.element.matches(":not(li, tr, article, [data-thing])");
  return (
    <>
      {thing?.name && <Menu.Label className="truncate">{thing.name}</Menu.Label>}
      {groups.map((group, i) => (
        <Group key={i} acts={group} first={i === 0} />
      ))}
      {link && <OfLink href={link} />}
      {screen && (
        <>
          {(groups.length > 0 || link) && <Menu.Divider />}
          <OfScreen />
        </>
      )}
    </>
  );
}

function Group({ acts, first }: { acts: Act[]; first: boolean }) {
  const t = useTranslations("rightClick");
  // Laid out by its own screen, with its lines: all of it is shown.
  const laidOut = acts.some((a) => a.line);
  const shown = acts.length > MOST && !laidOut ? acts.slice(0, MOST - 1) : acts;
  const others = acts.slice(shown.length);
  return (
    <>
      {!first && <Menu.Divider />}
      <Lines acts={shown} />
      {others.length > 0 && (
        <Menu.Sub>
          <Menu.Sub.Target>
            <Menu.Sub.Item>{t("more")}</Menu.Sub.Item>
          </Menu.Sub.Target>
          <Menu.Sub.Dropdown data-right-click>
            <Lines acts={others} />
          </Menu.Sub.Dropdown>
        </Menu.Sub>
      )}
    </>
  );
}

function Lines({ acts }: { acts: Act[] }) {
  return acts.map((a, i) => (
    <Fragment key={a.id}>
      {a.line && i > 0 && <Menu.Divider />}
      <OneAct act={a} />
    </Fragment>
  ));
}

function OneAct({ act }: { act: Act }) {
  if (act.acts && act.off === undefined)
    return (
      <Menu.Sub>
        <Menu.Sub.Target>
          <Menu.Sub.Item leftSection={<Drawn act={act} />}>{act.label}</Menu.Sub.Item>
        </Menu.Sub.Target>
        <Menu.Sub.Dropdown data-right-click maw={280}>
          <Lines acts={act.acts} />
        </Menu.Sub.Dropdown>
      </Menu.Sub>
    );
  const under = act.off ?? act.hint;
  const said = (
    <>
      {act.label}
      {under && <small className="block whitespace-normal text-[11px] text-muted">{under}</small>}
    </>
  );
  // Once this menu is away: what the button opens takes the focus.
  const run = () => act.run && window.setTimeout(act.run);
  if (act.on !== undefined)
    return (
      <MenuChoice
        on={act.on}
        disabled={act.off !== undefined}
        data-reason-shown
        leftSection={<Drawn act={act} />}
        onClick={run}
      >
        {said}
      </MenuChoice>
    );
  return (
    <Menu.Item
      color={act.danger ? "red" : undefined}
      disabled={act.off !== undefined}
      data-reason-shown
      leftSection={<Drawn act={act} />}
      rightSection={
        act.keys ? <kbd className="ps-3 font-sans text-[11px] text-muted">{act.keys}</kbd> : undefined
      }
      onClick={run}
    >
      {said}
    </Menu.Item>
  );
}

/** The drawing of the button, copied; its room is kept without one, so that names line up. */
function Drawn({ act: { icon, sign } }: { act: Act }) {
  if (sign)
    return (
      <span aria-hidden="true" className="inline-grid h-4 w-4 place-items-center">
        {sign}
      </span>
    );
  return (
    <span
      aria-hidden="true"
      className="inline-grid h-4 w-4 place-items-center [&_svg]:h-4 [&_svg]:w-4"
      ref={(room) => {
        if (room && icon) room.replaceChildren(icon.cloneNode(true));
      }}
    />
  );
}

function useCopyLink() {
  const t = useTranslations("rightClick");
  const notify = useNotify();
  return (href: string) =>
    copyText(Promise.resolve(asWritten(href))).then(
      () => notify.saved(t("linkCopied")),
      () => notify.warn(t("linkNotCopied", { link: href })),
    );
}

function OfLink({ href }: { href: string }) {
  const t = useTranslations("rightClick");
  const copy = useCopyLink();
  return (
    <>
      <Menu.Divider />
      <Row icon={IconExternalLink} label={t("newTab")} run={() => window.open(href, "_blank", "noopener")} />
      <Row icon={IconLink} label={t("copyLink")} run={() => void copy(href)} />
    </>
  );
}

function Row({ icon: Sign, label, run }: { icon: Icon; label: string; run: () => void }) {
  return (
    <Menu.Item leftSection={<Sign size={16} stroke={1.7} aria-hidden="true" />} onClick={run}>
      {label}
    </Menu.Item>
  );
}

/** What every screen can do, on an empty place. */
function OfScreen() {
  const t = useTranslations("rightClick");
  const ts = useTranslations("settings");
  const qc = useQueryClient();
  const copy = useCopyLink();
  const route = useUi((s) => s.route);
  const inPanel = useUi((s) => s.panel !== null);
  const [theme, setTheme] = useTheme();
  const { closePanel, goBack, openSettings, trail } = useUi.getState();
  return (
    <>
      {inPanel && <Row icon={IconArrowLeft} label={t("back")} run={trail ? goBack : closePanel} />}
      <Row icon={IconRefresh} label={t("reload")} run={() => readAgain(qc)} />
      <Row
        icon={IconLink}
        label={t("copyScreen")}
        run={() => void copy(new URL(hrefOf(pathOf(route)), window.location.origin).href)}
      />
      <Row icon={IconSearch} label={t("search")} run={() => window.setTimeout(openSearch)} />
      <Menu.Divider />
      <Menu.Sub>
        <Menu.Sub.Target>
          <Menu.Sub.Item leftSection={<IconPalette size={16} stroke={1.7} aria-hidden="true" />}>
            {ts("theme")}
          </Menu.Sub.Item>
        </Menu.Sub.Target>
        <Menu.Sub.Dropdown data-right-click>
          {THEMES.map(({ value, icon: Sign }) => (
            <MenuChoice
              key={value}
              one
              on={theme === value}
              leftSection={<Sign size={16} stroke={1.7} aria-hidden="true" />}
              onClick={() => setTheme(value)}
            >
              {ts(`themes.${value}`)}
            </MenuChoice>
          ))}
        </Menu.Sub.Dropdown>
      </Menu.Sub>
      <Row icon={IconSettings} label={t("settings")} run={() => openSettings("general")} />
    </>
  );
}
