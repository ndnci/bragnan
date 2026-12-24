import { useLayoutEffect, useState } from "react";
import { Image, Linking, Pressable, Share, StyleSheet, View } from "react-native";
import { useTranslations } from "use-intl";
import { chartColorOf } from "@bragnan/client/chart";
import { valueOf } from "@bragnan/client/formula";
import { fillIn } from "@bragnan/client/measure";
import {
  quantitiesAsMessage,
  quantityAfter,
  quantityLimits,
  siteOf,
  type ApiCall,
  type Card as CardData,
  type CardAction,
  type CardsView,
  type DocumentView,
  type Quantity,
} from "@bragnan/client/views";
import { useApp } from "@/state";
import { Button } from "../kit";
import { useSource, webPicture } from "../pictures";
import { useTheme } from "../theme";
import { useAnswer, useWrite } from "./context";
import { FactList } from "./figures";
import { Came, useSend } from "./live";
import { Act, Frame, Line, Prose, Small, Tag } from "./parts";
import { Text } from "@/ui/Text";

const open = (url: string) => void Linking.openURL(url).catch(() => undefined);

/** Things to choose, buy or compare: with a picture, buttons, and how many of each. */
export function Cards(view: CardsView) {
  const { title, layout, items, total } = view;
  const t = useTranslations("views");
  const theme = useTheme();
  const { scope, set, ask, asking } = useAnswer();
  const write = useWrite();
  const [sent, setSent] = useState<string | null>(null);
  const counted = items.some((i) => i.quantity);
  const start = () => items.forEach(({ quantity: q }) => q && set(q.name, q.value));
  // Before anything is drawn: formulas have their values from the first picture.
  // eslint-disable-next-line react-hooks/exhaustive-deps -- once, with the values it was written with
  useLayoutEffect(start, []);
  const pictures = items.some((i) => i.picture || i.image);
  const message = counted ? quantitiesAsMessage(view, scope, write, t("total")) : null;
  const sum = total ? valueOf(total.value, scope) : null;
  return (
    <Frame title={title} bare>
      {items.map((item, i) => (
        <Card
          key={i}
          at={i}
          item={item}
          picture={pictures}
          beside={(layout ?? (counted ? "list" : "grid")) === "list"}
        />
      ))}
      {total && (
        <View style={styles.between}>
          <Small>{total.label ?? t("total")}</Small>
          <Text style={[styles.sum, { color: theme.text }]}>{sum === null ? "–" : write(sum, total)}</Text>
        </View>
      )}
      {counted && (
        <Button
          label={message !== null && message === sent ? t("sentShort") : (view.send ?? t("sendChoice"))}
          disabled={message === null || message === sent || asking}
          onPress={() => {
            if (!message) return;
            setSent(message);
            ask(message);
          }}
        />
      )}
    </Frame>
  );
}

function Card({
  at,
  item,
  picture,
  beside,
}: {
  at: number;
  item: CardData;
  picture: boolean;
  beside: boolean;
}) {
  const t = useTranslations("views");
  const api = useSend();
  const theme = useTheme();
  return (
    <View style={[styles.card, { borderColor: theme.line }]}>
      <View style={beside ? styles.row : styles.column}>
        {picture && <Thumbnail item={item} small={beside} />}
        <View style={[styles.words, beside && styles.grow]}>
          <View style={styles.wrap}>
            <Line style={styles.title}>{item.title}</Line>
            {item.badge && <Tag tone={item.tone}>{item.badge}</Tag>}
          </View>
          {item.text && <Prose muted>{item.text}</Prose>}
        </View>
        {item.quantity && <Many of={item.title} quantity={item.quantity} />}
      </View>
      {item.facts && <FactList items={item.facts} />}
      {item.link && (
        <Text
          accessibilityRole="link"
          accessibilityLabel={t("openTitle", { title: item.title })}
          onPress={() => open(item.link!)}
          style={[styles.link, { color: theme.accent }]}
        >
          {siteOf(item.link)}
        </Text>
      )}
      {item.actions && (
        <View style={styles.wrap}>
          {item.actions.map((action, i) => (
            <Action
              key={i}
              action={action}
              // The demo has nobody to send to.
              off={api.off}
              busy={api.sending}
              onSend={(call) => void api.send({ label: action.label, api: call.api, item: at, action: i })}
            />
          ))}
        </View>
      )}
      <Came outcome={api.outcome} />
    </View>
  );
}

/** Asked with this phone's access; its place is kept from the start, picture or not. */
function Thumbnail({ item, small }: { item: CardData; small: boolean }) {
  const theme = useTheme();
  const { id } = useAnswer();
  const { source, refused } = useSource(
    item.picture
      ? `files/${item.picture}/picture`
      : item.image && id
        ? webPicture(id, item.image)
        : undefined,
  );
  const [gone, setGone] = useState(false);
  const ink = theme.chart[chartColorOf(item.title)]!;
  return (
    <View style={[small ? styles.small : styles.large, { backgroundColor: `${ink}26` }]}>
      {source && !refused && !gone ? (
        <Image
          accessible={false}
          source={source}
          resizeMode="cover"
          style={styles.whole}
          onError={() => setGone(true)}
        />
      ) : (
        <Text accessible={false} style={[styles.letter, { color: ink }]}>
          {[...item.title.replace(/[^\p{L}\p{N}]/gu, "")][0]?.toUpperCase()}
        </Text>
      )}
    </View>
  );
}

function Action({
  action,
  off,
  busy,
  onSend,
}: {
  action: CardAction;
  off: boolean;
  busy: boolean;
  onSend: (call: ApiCall) => void;
}) {
  const { ask, asking } = useAnswer();
  const { session, demo } = useApp();
  const { call } = action;
  if (call)
    return (
      <Button
        kind="plain"
        small
        label={action.label}
        busy={busy}
        disabled={off}
        onPress={() => onSend(call)}
      />
    );
  // The demo has no Files to open.
  if (demo && !action.say && !action.url) return null;
  const press = () => {
    if (action.say) {
      if (!asking) ask(action.say);
    } else if (action.url) open(action.url);
    // The phone has no Files of its own: the app opens there.
    else if (session) open(`${session.instance.url}/files/${action.file}`);
  };
  return <Act label={action.label} onPress={press} />;
}

/** `- 2 +`: every formula of the answer follows, at once and here. */
function Many({ of, quantity }: { of: string; quantity: Quantity }) {
  const t = useTranslations("views");
  const theme = useTheme();
  const { scope, set } = useAnswer();
  const write = useWrite();
  const { min, max } = quantityLimits(quantity);
  const now = scope[quantity.name] ?? quantity.value;
  const button = (way: 1 | -1, off: boolean) => (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={t(way === 1 ? "moreOf" : "lessOf", { title: of })}
      accessibilityState={{ disabled: off }}
      disabled={off}
      hitSlop={6}
      onPress={() => set(quantity.name, quantityAfter(quantity, now, way))}
      style={[styles.press, off && styles.off]}
    >
      <Text style={[styles.sign, { color: theme.accent }]}>{way === 1 ? "+" : "−"}</Text>
    </Pressable>
  );
  return (
    <View style={[styles.many, { borderColor: theme.line }]}>
      {button(-1, now <= min)}
      <Text accessibilityLiveRegion="polite" style={[styles.count, { color: theme.text }]}>
        {write(now, quantity)}
      </Text>
      {button(1, now >= max)}
    </View>
  );
}

/** A page to keep, which follows the values of the answer; shared as text from the phone. */
export function DocumentOf({ title, text }: DocumentView) {
  const t = useTranslations("views");
  const { scope } = useAnswer();
  const write = useWrite();
  const share = () =>
    void Share.share({ title, message: `${title}\n\n${fillIn(text, scope, write)}` }).catch(() => undefined);
  return (
    <Frame title={title} actions={<Act label={t("share")} onPress={share} />}>
      <Prose>{text}</Prose>
    </Frame>
  );
}

const styles = StyleSheet.create({
  card: { borderWidth: StyleSheet.hairlineWidth, borderRadius: 14, padding: 10, gap: 8 },
  row: { flexDirection: "row", alignItems: "center", gap: 10 },
  column: { gap: 8 },
  words: { gap: 2 },
  grow: { flex: 1 },
  wrap: { flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: 8 },
  between: { flexDirection: "row", alignItems: "baseline", justifyContent: "space-between", gap: 8 },
  title: { fontSize: 15, fontWeight: "600", flexShrink: 1 },
  link: { fontSize: 15, lineHeight: 22 },
  small: {
    width: 52,
    height: 52,
    borderRadius: 10,
    overflow: "hidden",
    alignItems: "center",
    justifyContent: "center",
  },
  large: {
    width: "100%",
    aspectRatio: 16 / 9,
    borderRadius: 10,
    overflow: "hidden",
    alignItems: "center",
    justifyContent: "center",
  },
  whole: { width: "100%", height: "100%" },
  letter: { fontSize: 22, fontWeight: "700" },
  many: {
    flexDirection: "row",
    alignItems: "center",
    borderWidth: StyleSheet.hairlineWidth,
    borderRadius: 99,
  },
  press: { width: 36, height: 36, alignItems: "center", justifyContent: "center" },
  off: { opacity: 0.35 },
  sign: { fontSize: 20, lineHeight: 24, fontWeight: "600" },
  count: {
    minWidth: 30,
    textAlign: "center",
    fontSize: 15,
    fontWeight: "600",
    fontVariant: ["tabular-nums"],
  },
  sum: { fontSize: 18, fontWeight: "700", fontVariant: ["tabular-nums"] },
});
