"use client";

import { ActionIcon, Button, Tooltip } from "@mantine/core";
import { chartColorOf } from "@bragnan/client/chart";
import { valueOf } from "@bragnan/client/formula";
import {
  quantitiesAsMessage,
  quantityAfter,
  quantityLimits,
  siteOf,
  type ApiCall,
  type Card as CardData,
  type CardAction,
  type CardsView,
  type Quantity,
} from "@bragnan/client/views";
import { IconCheck, IconExternalLink, IconFile, IconMinus, IconPlus, IconSend } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useContext, useLayoutEffect, useState } from "react";
import { useUi } from "@/lib/store";
import { DisabledReason } from "../../Explain";
import { webPicture } from "../../pictures/Picture";
import { Outside } from "../outside";
import { Came, useSend } from "../useSend";
import { FactList } from "./figures";
import { chartColor, Frame, Line, Prose, Tag, useAnswer, useWrite } from "./parts";

/** Things to choose, buy or compare: with a picture, buttons, and how many of each. */
export function Cards(view: CardsView) {
  const { title, layout, items, total } = view;
  const { set } = useAnswer();
  const counted = items.some((i) => i.quantity);
  const start = () => items.forEach(({ quantity: q }) => q && set(q.name, q.value));
  // Before anything is drawn: formulas have their values from the first picture.
  // eslint-disable-next-line react-hooks/exhaustive-deps -- once, with the values it was written with
  useLayoutEffect(start, []);
  // One with a picture among others without: each keeps the same place for it.
  const pictures = items.some((i) => i.picture || i.image);
  return (
    <Frame title={title} bare>
      <ul className="view-cards" data-layout={layout ?? (counted ? "list" : undefined)}>
        {items.map((item, i) => (
          <Card key={i} at={i} item={item} picture={pictures} />
        ))}
      </ul>
      {(total || counted) && (
        <div className="view-cards-foot">
          {total ? <Total total={total} /> : <span />}
          {counted && <SendChoice view={view} />}
        </div>
      )}
    </Frame>
  );
}

function Card({ at, item, picture }: { at: number; item: CardData; picture: boolean }) {
  const t = useTranslations("views");
  const api = useSend();
  return (
    <li>
      {picture && <Thumbnail item={item} />}
      <div className="view-card-body">
        <div className="flex items-start justify-between gap-2">
          <h5 className="m-0 min-w-0 text-sm font-semibold [overflow-wrap:anywhere]">
            <Line>{item.title}</Line>
          </h5>
          {item.badge && <Tag tone={item.tone}>{item.badge}</Tag>}
        </div>
        {item.text && <Prose muted>{item.text}</Prose>}
        {item.facts && <FactList items={item.facts} />}
        {item.link && (
          <a
            href={item.link}
            target="_blank"
            rel="noopener noreferrer nofollow"
            className="inline-flex items-center gap-1 self-start text-sm"
            aria-label={t("openTitle", { title: item.title })}
          >
            {siteOf(item.link)}
            <IconExternalLink size={14} aria-hidden="true" />
          </a>
        )}
      </div>
      {(item.actions || item.quantity) && (
        <div className="view-card-ends">
          {item.actions?.map((action, i) => (
            <Action
              key={i}
              action={action}
              first={i === 0}
              api={api}
              onSend={(call) => void api.send({ label: action.label, api: call.api, item: at, action: i })}
            />
          ))}
          {item.quantity && <Many of={item.title} quantity={item.quantity} />}
        </div>
      )}
      {api.outcome && (
        <div className="view-card-came">
          <Came outcome={api.outcome} />
        </div>
      )}
    </li>
  );
}

/** Its place is kept from the start, and stays when there is no picture: nothing moves when it comes. */
function Thumbnail({ item }: { item: CardData }) {
  const { id } = useAnswer();
  const outside = useContext(Outside);
  const [gone, setGone] = useState(false);
  const src = outside
    ? null
    : item.picture
      ? `/api/v1/files/${item.picture}/picture`
      : item.image && id && webPicture(id, item.image);
  return (
    <div className="view-card-picture" style={{ color: chartColor(chartColorOf(item.title)) }}>
      {src && !gone ? (
        // eslint-disable-next-line @next/next/no-img-element -- served by the API, not optimizable
        <img src={src} alt="" loading="lazy" decoding="async" onError={() => setGone(true)} />
      ) : (
        <span aria-hidden="true">{[...item.title.replace(/[^\p{L}\p{N}]/gu, "")][0]?.toUpperCase()}</span>
      )}
    </div>
  );
}

function Action({
  action,
  first,
  api,
  onSend,
}: {
  action: CardAction;
  first: boolean;
  api: ReturnType<typeof useSend>;
  onSend: (call: ApiCall) => void;
}) {
  const t = useTranslations("views");
  const { ask, asking } = useAnswer();
  const openFile = useUi((s) => s.openFile);
  const outside = useContext(Outside);
  const look = { size: "compact-sm", variant: first ? "light" : "subtle", color: "accent" } as const;
  if (action.say) {
    const say = action.say;
    return (
      <DisabledReason reason={ask ? null : t("readOnly")}>
        <Button {...look} disabled={!ask || asking} onClick={() => ask?.(say)}>
          {action.label}
        </Button>
      </DisabledReason>
    );
  }
  if (action.call) {
    const call = action.call;
    const off = api.off;
    return (
      <DisabledReason reason={off && t(off === "readOnly" ? off : `live.${off}`)}>
        <Button {...look} disabled={!!off} loading={api.sending} onClick={() => onSend(call)}>
          {action.label}
        </Button>
      </DisabledReason>
    );
  }
  if (action.url)
    return (
      <Button
        {...look}
        component="a"
        href={action.url}
        target="_blank"
        rel="noopener noreferrer nofollow"
        rightSection={<IconExternalLink size={13} aria-hidden="true" />}
      >
        {action.label}
      </Button>
    );
  const file = action.file!;
  if (outside) return null;
  return (
    <Button {...look} leftSection={<IconFile size={13} aria-hidden="true" />} onClick={() => openFile(file)}>
      {action.label}
    </Button>
  );
}

/** `- 2 +`: every formula of the answer follows, at once and here. */
function Many({ of, quantity }: { of: string; quantity: Quantity }) {
  const t = useTranslations("views");
  const { scope, set } = useAnswer();
  const write = useWrite();
  const { min, max, step } = quantityLimits(quantity);
  const now = scope[quantity.name] ?? quantity.value;
  const say = (n: number) => write(n, quantity);
  // Room for the longest it can say: the buttons stay under the finger.
  const room = Math.max(...[now, quantity.value, max, max - step].map((n) => say(n).length));
  const move = (way: 1 | -1) => set(quantity.name, quantityAfter(quantity, now, way));
  return (
    <div className="view-many" role="group" aria-label={t("howMany", { title: of })}>
      <DisabledReason reason={now <= min ? t("least", { n: say(min) }) : null}>
        <Tooltip label={t("less")}>
          <ActionIcon
            variant="subtle"
            color="gray"
            radius="xl"
            aria-label={t("lessOf", { title: of })}
            data-does={t("less")}
            disabled={now <= min}
            onClick={() => move(-1)}
          >
            <IconMinus size={15} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      </DisabledReason>
      <output style={{ minWidth: `${room}ch` }} data-none={now === 0 || undefined}>
        {say(now)}
      </output>
      <DisabledReason reason={now >= max ? t("most", { n: say(max) }) : null}>
        <Tooltip label={t("more")}>
          <ActionIcon
            variant="subtle"
            color="accent"
            radius="xl"
            aria-label={t("moreOf", { title: of })}
            data-does={t("more")}
            disabled={now >= max}
            onClick={() => move(1)}
          >
            <IconPlus size={15} aria-hidden="true" />
          </ActionIcon>
        </Tooltip>
      </DisabledReason>
    </div>
  );
}

function Total({ total }: { total: NonNullable<CardsView["total"]> }) {
  const t = useTranslations("views");
  const { scope } = useAnswer();
  const write = useWrite();
  const sum = valueOf(total.value, scope);
  return (
    <p className="m-0 flex items-baseline gap-2">
      <span className="text-sm text-muted">{total.label ?? t("total")}</span>
      <output className="text-lg font-semibold tabular-nums">{sum === null ? "–" : write(sum, total)}</output>
    </p>
  );
}

/** What was chosen leaves as the next message; changed since, it can leave again. */
function SendChoice({ view }: { view: CardsView }) {
  const t = useTranslations("views");
  const { ask, asking, scope } = useAnswer();
  const write = useWrite();
  const [sent, setSent] = useState<string | null>(null);
  const message = quantitiesAsMessage(view, scope, write, t("total"));
  const same = message !== null && message === sent;
  const reason = !ask ? t("readOnly") : message === null ? t("chooseMany") : same ? t("sent") : null;
  return (
    <DisabledReason reason={reason}>
      <Button
        size="sm"
        disabled={reason !== null || asking}
        leftSection={
          same ? <IconCheck size={15} aria-hidden="true" /> : <IconSend size={15} aria-hidden="true" />
        }
        onClick={() => {
          if (!message) return;
          setSent(message);
          ask?.(message);
        }}
      >
        {view.send ?? t("sendChoice")}
      </Button>
    </DisabledReason>
  );
}
