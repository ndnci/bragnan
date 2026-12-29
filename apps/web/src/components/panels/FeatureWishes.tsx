"use client";

import { Button } from "@mantine/core";
import { useFormatter, useTranslations } from "next-intl";
import {
  type Proposal,
  useAskedProposals,
  useDeclineProposal,
  useInstanceFeatures,
  useSetInstanceFeature,
} from "@/lib/api";
import { iconOf } from "@/lib/featureIcons";
import { featureOf, useFeatureWords } from "@/lib/features";
import { useUi } from "@/lib/store";
import { Explained } from "../Explain";
import { Card, useNotify } from "./ui";

/** Administration → Features: what people asked for, above the switches, one card for each feature. */
export function FeatureWishes() {
  const t = useTranslations("features.wishes");
  const asked = useAskedProposals(true);
  const wishes = new Map<string, Proposal[]>();
  for (const p of asked.data ?? []) {
    const id = featureOf(p);
    if (id) wishes.set(id, [...(wishes.get(id) ?? []), p]);
  }
  if (wishes.size === 0) return null;
  return (
    <Card id="feature-wishes" title={t("title")} intro={t("intro")}>
      <ul className="m-0 flex list-none flex-col gap-3 p-0" aria-label={t("title")}>
        {[...wishes].map(([id, proposals]) => (
          <Wish key={id} id={id} proposals={proposals} />
        ))}
      </ul>
    </Card>
  );
}

function Wish({ id, proposals }: { id: string; proposals: Proposal[] }) {
  const t = useTranslations("features");
  const w = useTranslations("features.wishes");
  const format = useFormatter();
  const notify = useNotify();
  const { name, about } = useFeatureWords()(id);
  const feature = useInstanceFeatures().data?.find((f) => f.id === id);
  const set = useSetInstanceFeature();
  const decline = useDeclineProposal();
  const openSettings = useUi((s) => s.openSettings);
  const FeatureIcon = iconOf(id);
  // What has no switch is set up on its own screen, where it answers the request once it works.
  const elsewhere = !!feature?.fixed;
  // Saving the switch answers everybody who asked.
  const on = !feature?.on;
  const accept = () =>
    set.mutate(
      { id, on },
      { onSuccess: () => notify.saved(t(on ? "turnedOn" : "turnedOff", { name })), onError: notify.error },
    );
  const refuse = async () => {
    try {
      for (const p of proposals) await decline.mutateAsync(p.id);
      notify.saved(w("declined", { name }));
    } catch (e) {
      notify.error(e as Error);
    }
  };
  return (
    <li className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3" data-wish={id}>
      <div className="flex items-start gap-3">
        <FeatureIcon size={22} stroke={1.6} className="mt-0.5 shrink-0 text-accent" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <h4 className="m-0 text-sm font-semibold">{name}</h4>
          <p className="m-0 text-xs text-muted">{about}</p>
        </div>
      </div>
      <ul className="m-0 flex list-none flex-col gap-2 p-0">
        {proposals.map((p) => (
          <li key={p.id} className="text-sm">
            <b className="font-medium">{p.user_name || w("someone")}</b>{" "}
            <span className="text-xs text-muted">
              {format.dateTime(new Date(p.created_at), { dateStyle: "medium" })}
            </span>
            {p.note && <p className="m-0 mt-0.5 break-words">{p.note}</p>}
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap gap-2">
        {elsewhere ? (
          <Explained info={w("setUpInfo")}>
            <Button size="compact-sm" onClick={() => openSettings(feature.section)}>
              {t("setUp")}
            </Button>
          </Explained>
        ) : (
          <Explained info={w(on ? "acceptInfo" : "acceptOffInfo")}>
            <Button size="compact-sm" loading={set.isPending} disabled={decline.isPending} onClick={accept}>
              {w(on ? "accept" : "acceptOff")}
            </Button>
          </Explained>
        )}
        <Explained info={w("declineInfo")}>
          <Button
            size="compact-sm"
            variant="default"
            loading={decline.isPending}
            onClick={() => void refuse()}
          >
            {w("decline")}
          </Button>
        </Explained>
      </div>
    </li>
  );
}
