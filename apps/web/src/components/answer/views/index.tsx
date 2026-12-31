"use client";

import "./views.css";
import { Skeleton } from "@mantine/core";
import type { ViewName, Views } from "@bragnan/client/views";
import { useTranslations } from "next-intl";
import dynamic from "next/dynamic";
import { Component, type ComponentType, type ReactNode } from "react";
import { Advice } from "./Advice";
import { Checklist, Choices, Controls, Form, Quiz } from "./asks";
import { Cards } from "./Cards";
import { DocumentOf } from "./DocumentOf";
import { Colors, Diagram, Gallery } from "./drawn";
import { MapOf } from "./Map";
import { Facts, ProgressOf, Stats } from "./figures";
import { Media } from "./Media";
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

export function Waiting() {
  const t = useTranslations("views");
  return (
    <div className="view view-framed" role="status">
      <span className="sr-only">{t("drawing")}</span>
      <Skeleton height={12} width="35%" radius="xl" />
      <Skeleton height={12} mt={14} radius="xl" />
      <Skeleton height={12} mt={10} width="80%" radius="xl" />
    </div>
  );
}

/**
 * The component of each view (ADR-0093). Showing them with another library is changing what is
 * named here, never what answers are written in.
 */
const components: { [N in ViewName]: ComponentType<Views[N]> } = {
  table: Table,
  // With the library it is drawn with, loaded by the first answer that has one.
  chart: dynamic(() => import("./Chart").then((m) => m.Chart), { ssr: false, loading: Waiting }),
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
  media: Media,
  scene: Scene,
  sources: Sources,
  colors: Colors,
  controls: Controls,
  form: Form,
  choices: Choices,
  quiz: Quiz,
  advice: Advice,
};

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

export function Shown<N extends ViewName>({
  name,
  data,
  instead,
}: {
  name: N;
  data: Views[N];
  instead: ReactNode;
}) {
  const View = components[name] as ComponentType<Views[N]>;
  return (
    <Whole instead={instead}>
      <View {...(data as Views[N] & object)} />
    </Whole>
  );
}
