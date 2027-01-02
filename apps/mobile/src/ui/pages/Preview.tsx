/** A widget as it would be, before it is on a page (ADR-0298): the widget itself, with made-up content, as on the web. */
import { useState, type ReactNode } from "react";
import { Image, Modal, StyleSheet, View, type ImageSourcePropType } from "react-native";
import { SafeAreaProvider, SafeAreaView } from "react-native-safe-area-context";
import { QueryClient, QueryClientProvider, useQueryClient, type QueryKey } from "@tanstack/react-query";
import { useTranslations } from "use-intl";
import { readyPath } from "@bragnan/client/pagePicture";
import type { TileKind } from "@bragnan/client/pages";
import { SAMPLE, SAMPLE_PHOTOS, samplesOf, type Samples } from "@bragnan/client/tileSamples";
import { deviceZone } from "@bragnan/client/timeZone";
import type { Page, PageTile } from "@/pages";
import { useApp } from "@/state";
import { InCard } from "../answer/parts";
import { Scene } from "../answer/Scene";
import { Icon } from "../icons";
import { Actions, Badge, Button, Note, Screen } from "../kit";
import { mix, useTheme } from "../theme";
import { Text } from "../Text";
import { PageData } from "./data";
import { iconOf, useTileName } from "./looks";
import { PHOTOS } from "./photos";
import { InSpace } from "./SpaceTile";
import { TileBody } from "./Tile";
import { BARE } from "./Waiting";

/** Those that are tried out: nothing in them leads away from the example. */
const TRIED: readonly TileKind[] = ["values", "currencies", "map", "scene"];

const PAGE: Page = {
  id: SAMPLE,
  name: "",
  access: "own",
  on_the_web: false,
  shared: false,
  spaces: [],
  tiles: [],
  updated_at: "",
};

/** What each question to the server is answered in an example, by the beginning of its key without the instance. */
const ANSWERS: readonly [QueryKey, (s: Samples, rest: QueryKey) => unknown][] = [
  [["values", "page"], (s) => s.values],
  [["tables", SAMPLE, "rows"], (s) => s.rows],
  [["tables", SAMPLE, "summary"], (s) => s.summary],
  [["tables", SAMPLE], (s) => s.table],
  [["calendar", "accounts"], (s) => s.calendars],
  [["calendar", "events"], (s) => s.events],
  [["tasks", "labels"], () => []],
  [["tasks"], (s) => s.tasks],
  [["inbox", "count"], (s) => s.inbox],
  [["inbox", "subjects"], (s) => s.subjects],
  [["inbox", "reminders"], (s) => s.reminders],
  [["automations", "brief"], (s) => s.brief],
  [["automations", "kept"], (s) => s.kept],
  [["automations"], (s) => s.automations],
  [["recent"], (s) => s.requests],
  [["mail", "unread"], (s) => s.mail],
  [["memory", "birthdays"], (s) => s.birthdays],
  [["goals"], (s) => s.goals],
  [["billing", "usage"], (s) => s.usage],
  [["billing", "budgets"], (s) => s.budgets],
  [["health", "overview"], (s) => s.health],
  [["health", "days"], (s) => s.healthDays],
  [["bank"], (s) => s.bank],
  [["server", "use"], (s) => s.server],
  [["health-checks"], (s) => s.checks],
  [["currency-rates"], (s) => s.rates],
  [["news"], (s) => s.news],
  [["home"], (s) => s.home],
  [["threads", "list", SAMPLE], (s) => s.threads],
  [["weather"], (s) => s.weather],
  [["files", "folders"], (s) => s.folders],
  [["files", "one"], (s, [id]) => s.files.find((f) => f.id === id)],
  [["files", "recent"], (s) => ({ ...s.listing, folders: [] })],
  [["files"], (s) => s.listing],
  [["pages", "habits"], (s) => s.habits],
];

/** Answers what the widgets ask with the examples, and never the server: nothing of an example is read from it, nor sent to it. */
function sampleClient(samples: Samples, instance: string | undefined, around: QueryClient): QueryClient {
  const client = new QueryClient();
  const usual = client.defaultQueryOptions.bind(client) as (options: { queryKey: QueryKey }) => object;
  const answer = (whole: QueryKey) => {
    const key = whole.filter((part) => part !== instance);
    const found = ANSWERS.find(([begins]) => begins.every((part, i) => key[i] === part));
    return found?.[1](samples, key.slice(found[0].length));
  };
  client.defaultQueryOptions = ((options: { queryKey: QueryKey }) => ({
    ...usual(options),
    queryFn: () => new Promise(() => {}),
    initialData: answer(options.queryKey) ?? around.getQueryData(options.queryKey),
    staleTime: Infinity,
    refetchInterval: false,
    retry: false,
  })) as unknown as typeof client.defaultQueryOptions;
  // Never done: what is tried in an example stays as it was typed.
  client.defaultMutationOptions = ((options: object) => ({
    ...options,
    mutationFn: () => new Promise(() => {}),
  })) as typeof client.defaultMutationOptions;
  return client;
}

export function Preview({
  kind,
  onAdd,
  onClose,
}: {
  kind: TileKind;
  onAdd: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("shared.pages");
  const theme = useTheme();
  return (
    <Modal visible animationType="slide" onRequestClose={onClose}>
      <SafeAreaProvider>
        <SafeAreaView edges={["top"]} style={[own.whole, { backgroundColor: theme.bg }]}>
          <Screen>
            <View style={own.top}>
              <Text accessibilityRole="header" style={[own.title, { color: theme.text }]}>
                {t(`kinds.${kind}.name`)}
              </Text>
              <Badge tone="muted">{t("preview.example")}</Badge>
            </View>
            <Note>{t("preview.about")}</Note>
            <Sampled kind={kind} />
            <Actions end>
              <Button kind="neutral" label={t("cancel")} onPress={onClose} />
              <Button icon="plus" label={t("tile.add")} onPress={onAdd} />
            </Actions>
          </Screen>
        </SafeAreaView>
      </SafeAreaProvider>
    </Modal>
  );
}

function Sampled({ kind }: { kind: TileKind }) {
  const t = useTranslations("shared.pages.samples");
  const { instance } = useApp();
  const around = useQueryClient();
  const [samples] = useState(() => samplesOf(t, new Date(), deviceZone() ?? "UTC"));
  const [client] = useState(() => sampleClient(samples, instance?.id, around));
  const { title, config, marks = [] } = samples.tiles[kind];
  const tile: PageTile = {
    id: SAMPLE,
    kind,
    title,
    marks,
    config: config as unknown as PageTile["config"],
    x: 0,
    y: 0,
    w: 1,
    h: 1,
  };
  return (
    <QueryClientProvider client={client}>
      <PageData page={PAGE}>
        <Shown tile={tile} kind={kind} samples={samples} />
      </PageData>
    </QueryClientProvider>
  );
}

function Shown({ tile, kind, samples }: { tile: PageTile; kind: TileKind; samples: Samples }) {
  const theme = useTheme();
  const name = useTileName()(tile);
  return (
    <View
      pointerEvents={TRIED.includes(kind) ? "auto" : "none"}
      style={[own.tile, { backgroundColor: theme.surface, borderColor: theme.line }]}
    >
      {(tile.title || !BARE.includes(kind)) && (
        <View style={own.head}>
          <Icon name={iconOf(kind)} color={theme.accent} size={18} />
          <Text numberOfLines={1} style={[own.name, { color: theme.text }]}>
            {name}
          </Text>
        </View>
      )}
      <Drawn kind={kind} samples={samples}>
        <TileBody page={PAGE} tile={tile} tone={theme.accent} />
      </Drawn>
    </View>
  );
}

/** Those whose widget shows a file or another site have a drawing: an example has none of them. */
function Drawn({ kind, samples, children }: { kind: TileKind; samples: Samples; children: ReactNode }) {
  const t = useTranslations("shared.pages.samples");
  const theme = useTheme();
  const photo = (id: string) => PHOTOS[readyPath(id)];
  switch (kind) {
    case "image":
      return <Image source={photo(SAMPLE_PHOTOS[0])} style={own.picture} />;
    case "album":
      return (
        <View style={own.album}>
          {SAMPLE_PHOTOS.map((id) => (
            <View key={id} style={own.third}>
              <Image source={photo(id)} style={own.small} />
            </View>
          ))}
        </View>
      );
    case "space":
      return <InSpace space={SAMPLE} writes />;
    case "memories":
      return <Once photo={photo} />;
    case "media":
      return (
        <View style={own.middle}>
          <View style={[own.mark, { backgroundColor: mix(theme.accent, theme.surface, 0.14) }]}>
            <Icon name="play" color={theme.accent} size={30} />
          </View>
          <Text style={[own.name, own.centred, { color: theme.text }]}>{samples.files[2]!.name}</Text>
        </View>
      );
    case "scene":
      return (
        <InCard value>
          <Scene {...samples.scene} />
        </InCard>
      );
    case "site":
      return (
        <View style={own.field}>
          <Image source={photo("coffee")} style={own.picture} />
          <Text style={[own.title, { color: theme.text }]}>{t("siteTitle")}</Text>
          <Note>{t("siteText")}</Note>
        </View>
      );
    case "html":
      return (
        <View style={own.middle}>
          <View style={[own.circle, { backgroundColor: mix(theme.accent, theme.surface, 0.22) }]}>
            <Text style={[own.centred, { color: theme.text }]}>{t("breathe")}</Text>
          </View>
        </View>
      );
    default:
      return children;
  }
}

/** What was photographed on this day, two years of it. */
function Once({ photo }: { photo: (id: string) => ImageSourcePropType | undefined }) {
  const t = useTranslations("shared.pages.memories");
  const theme = useTheme();
  const year = new Date().getFullYear();
  return (
    <View style={own.years}>
      {SAMPLE_PHOTOS.slice(0, 2).map((id, i) => (
        <View key={id} style={own.field}>
          <View style={own.year}>
            <Text style={[own.name, { color: theme.text }]}>{t("ago", { years: 2 * i + 1 })}</Text>
            <Note>{String(year - 2 * i - 1)}</Note>
          </View>
          <Image source={photo(id)} style={own.wide} />
        </View>
      ))}
    </View>
  );
}

const own = StyleSheet.create({
  whole: { flex: 1 },
  top: { flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: 10 },
  title: { fontSize: 19, lineHeight: 26, fontWeight: "600" },
  tile: { borderWidth: 1, borderRadius: 18, padding: 14, gap: 8 },
  head: { flexDirection: "row", alignItems: "center", gap: 8 },
  name: { flexShrink: 1, fontSize: 15, lineHeight: 21, fontWeight: "500" },
  picture: { width: "100%", height: 210, borderRadius: 12 },
  album: { flexDirection: "row", flexWrap: "wrap", margin: -3 },
  third: { width: "33.33%", padding: 3 },
  small: { width: "100%", height: 92, borderRadius: 10 },
  middle: { alignItems: "center", gap: 12, paddingVertical: 14 },
  mark: { width: 64, height: 64, borderRadius: 18, alignItems: "center", justifyContent: "center" },
  circle: {
    width: 140,
    height: 140,
    borderRadius: 70,
    padding: 14,
    alignItems: "center",
    justifyContent: "center",
  },
  centred: { textAlign: "center" },
  field: { gap: 8 },
  years: { gap: 14 },
  year: { flexDirection: "row", alignItems: "baseline", gap: 8 },
  wide: { width: "100%", height: 130, borderRadius: 10 },
});
