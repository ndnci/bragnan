import { Component, useMemo, type ComponentType, type ReactNode } from "react";
import { ActivityIndicator } from "react-native";
import { useTranslations } from "use-intl";
import type { Block } from "@bragnan/client";
import { readView, type ViewName, type Views } from "@bragnan/client/views";
import { useTheme } from "../theme";
import { Checklist, Choices, Controls, Form, Quiz } from "./asks";
import { Cards, DocumentOf } from "./Cards";
import { Chart } from "./Chart";
import { Colors, Diagram, Gallery, MapOf } from "./drawn";
import { Facts, ProgressOf, Stats } from "./figures";
import { Frame } from "./parts";
import { Scene } from "./Scene";
import { Table } from "./Table";
import {
  AccordionOf,
  Board,
  CalendarOf,
  Callout,
  Diff,
  ProsCons,
  Sources,
  Steps,
  TabsOf,
  TimelineOf,
  TreeOf,
} from "./texts";

/** The component of each view on the phone; the web has its own (`views/index.tsx`, ADR-0093). */
const components: { [N in ViewName]: ComponentType<Views[N]> } = {
  table: Table,
  chart: Chart,
  stats: Stats,
  progress: ProgressOf,
  steps: Steps,
  timeline: TimelineOf,
  tabs: TabsOf,
  accordion: AccordionOf,
  callout: Callout,
  cards: Cards,
  document: DocumentOf,
  facts: Facts,
  checklist: Checklist,
  proscons: ProsCons,
  tree: TreeOf,
  calendar: CalendarOf,
  board: Board,
  diagram: Diagram,
  map: MapOf,
  diff: Diff,
  gallery: Gallery,
  scene: Scene,
  sources: Sources,
  colors: Colors,
  controls: Controls,
  form: Form,
  choices: Choices,
  quiz: Quiz,
};

/** A view of an answer: drawn, being written, or, when it is not one, the code it was written as. */
export function ViewBlock({
  block,
  instead,
}: {
  block: Extract<Block, { kind: "code" }>;
  instead: ReactNode;
}) {
  const { lang, text, closed } = block;
  // The same text gives the same view: a slider that moves does not read it again.
  const read = useMemo(() => readView({ kind: "code", lang, text, closed }), [lang, text, closed]);
  if (read?.state === "writing") return <Waiting />;
  if (read?.state !== "ready") return instead;
  const View = components[read.view.name] as ComponentType<object>;
  return (
    <Whole instead={instead}>
      <View {...read.view.data} />
    </Whole>
  );
}

function Waiting() {
  const t = useTranslations("views");
  const theme = useTheme();
  return (
    <Frame title={t("drawing")}>
      <ActivityIndicator color={theme.accent} />
    </Frame>
  );
}

/** A view that breaks leaves the rest of the answer alone, and shows what it was written as. */
class Whole extends Component<{ instead: ReactNode; children: ReactNode }, { broken: boolean }> {
  override state = { broken: false };
  static getDerivedStateFromError() {
    return { broken: true };
  }
  override render() {
    return this.state.broken ? this.props.instead : this.props.children;
  }
}
