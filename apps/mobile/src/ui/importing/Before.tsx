/** Before an import: what the archive holds, what comes, and what the assistant reads of it. */
import { useState } from "react";
import { StyleSheet, View } from "react-native";
import { useFormatter, useTranslations } from "use-intl";
import {
  betterOf,
  cardsOfPreview,
  costOf,
  IMPORT_PARTS,
  isPart,
  isPicked,
  pick,
  pickedIds,
  pickOnly,
  priceOf,
  programsOf,
  type Better as Proposal,
  type Picks,
} from "@bragnan/client/imports";
import type { Schemas } from "@bragnan/sdk";
import { Actions, Button, Card, Label, Note, Notice, Row, Title, Toggle } from "../kit";
import { Segments } from "../Segments";
import { useTheme } from "../theme";
import { BetterBefore } from "./Better";
import { ImportCards, Tick } from "./Cards";
import { FolderChoice } from "./FolderChoice";
import { Programs } from "./LookedAt";
import { Text } from "@/ui/Text";

export type Asked = Schemas["RunAgentImport"];
type Part = Schemas["AgentImportPart"];
type Choice = Schemas["AgentImportChoice"];

/** How many of the last conversations are read, unless they say otherwise. */
const RECENT = 20;

export function Before({
  item,
  starting,
  cancelling,
  finishes,
  onStart,
  onCancel,
}: {
  item: Schemas["AgentImport"];
  starting: boolean;
  cancelling: boolean;
  /** What Bragnan is asked once it is done, when the instance lets it. */
  finishes: string | null;
  onStart: (asked: Asked) => void;
  onCancel: () => void;
}) {
  const t = useTranslations("shared.imports");
  const theme = useTheme();
  const format = useFormatter();
  const p = item.preview;
  const cards = cardsOfPreview(p);
  const parts = IMPORT_PARTS.filter((part) => cards.some((c) => c.place === part));
  const [skip, setSkip] = useState<Part[]>([]);
  // Everything comes unless they say otherwise, as on the web.
  const everyKey = () =>
    Object.fromEntries(p.secrets.map((s): [string, Choice] => [s.id, { id: s.id, as_provider: false }]));
  const [keys, setKeys] = useState<Record<string, Choice>>(everyKey);
  const kept = Object.keys(keys).length;
  const comes = (part: Part) => !skip.includes(part);
  const [folder, setFolder] = useState<string | null>(null);
  const [finish, setFinish] = useState(true);
  const [picks, setPicks] = useState<Picks>({});
  const proposals = finishes ? betterOf(item) : [];
  // What is ticked is part of the work Bragnan finishes, as on the web.
  const picked = (x: Proposal) => finish && isPicked(picks, x);
  const tick = (x: Proposal, on: boolean) => {
    setPicks((now) => (finish ? pick(now, x, on) : pickOnly(proposals, x)));
    if (on) setFinish(true);
  };
  const total = p.digest.conversations.length;
  const [documents, setDocuments] = useState(true);
  const [files, setFiles] = useState(false);
  const [last, setLast] = useState<"none" | "recent" | "all">("recent");
  const recent = Math.min(RECENT, total);
  const digest = {
    documents: documents && comes("memory"),
    files: files && comes("files"),
    conversations: !comes("conversations") || last === "none" ? 0 : last === "all" ? total : recent,
  };
  const cost = costOf([
    digest.documents ? p.digest.documents : null,
    digest.files ? p.digest.files : null,
    ...p.digest.conversations.slice(0, digest.conversations),
  ]);
  const price = priceOf(cost, item.price);
  const nothing = kept === 0 && parts.every((part) => !comes(part));

  return (
    <>
      <Title>{t("preview.title", { platform: t(`platforms.${item.platform}`) })}</Title>
      <Note>{t("preview.intro")}</Note>
      {parts.length > 0 && <Note>{t("preview.choose")}</Note>}
      {parts.length > 4 && (
        <Button
          small
          kind="plain"
          label={t(skip.length > 0 ? "preview.all" : "preview.none")}
          onPress={() => setSkip(skip.length > 0 ? [] : [...parts])}
        />
      )}
      <ImportCards
        cards={cards}
        chosen={(place) =>
          isPart(place)
            ? comes(place)
            : place === "vault"
              ? kept === p.secrets.length || (kept > 0 ? "mixed" : false)
              : null
        }
        onChoose={(place, on) => {
          if (place === "vault") setKeys(on ? everyKey() : {});
          else if (isPart(place)) setSkip((s) => (on ? s.filter((x) => x !== place) : [...s, place]));
        }}
      />

      {comes("automations") && <Programs programs={programsOf(p)} about={t("preview.programsIntro")} />}

      <BetterBefore item={item.id} proposals={proposals} ticked={picked} onTick={tick} />

      {p.secrets.length > 0 && (
        <Card>
          <Label>{t("preview.secrets")}</Label>
          <Note>{t("preview.secretsIntro")}</Note>
          {p.secrets.map((s) => {
            const mine = keys[s.id];
            return (
              <View key={s.id}>
                <Row
                  accessibilityLabel={`${s.name} ${s.masked}`}
                  accessibilityRole="checkbox"
                  accessibilityState={{ checked: !!mine }}
                  onPress={() =>
                    setKeys(({ [s.id]: was, ...others }) =>
                      was ? others : { ...others, [s.id]: { id: s.id, as_provider: false } },
                    )
                  }
                >
                  <View style={styles.fill}>
                    <Label>{s.name}</Label>
                    <Note>{s.masked}</Note>
                  </View>
                  <Tick on={!!mine} />
                </Row>
                {s.provider && mine && (
                  <Choose
                    label={t("preview.asProvider", { provider: t(`providers.${s.provider}`) })}
                    value={mine.as_provider ?? false}
                    onChange={(as_provider) =>
                      setKeys((all) => ({ ...all, [s.id]: { id: s.id, as_provider } }))
                    }
                  />
                )}
              </View>
            );
          })}
        </Card>
      )}

      {parts.includes("files") && comes("files") && <FolderChoice value={folder} onChange={setFolder} />}

      <Card>
        <Label>{t("digest.choose")}</Label>
        <Note>{t("digest.chooseIntro")}</Note>
        {comes("memory") && p.digest.documents.pieces > 0 && (
          <Choose
            label={t("digest.documents", { count: p.digest.documents.pieces })}
            value={documents}
            onChange={setDocuments}
          />
        )}
        {comes("files") && p.digest.files.pieces > 0 && (
          <Choose
            label={t("digest.files", { count: p.digest.files.pieces })}
            value={files}
            onChange={setFiles}
          />
        )}
        {comes("conversations") && total > 0 && (
          <View style={{ gap: 6 }}>
            <Label>{t("digest.conversations")}</Label>
            <Segments
              label={t("digest.conversations")}
              options={[
                { value: "none" as const, label: t("digest.none") },
                // The last twenty are all of them when there are no more.
                ...(recent < total
                  ? [{ value: "recent" as const, label: `${t("digest.recent")} (${format.number(recent)})` }]
                  : []),
                { value: "all" as const, label: t("digest.all", { count: total }) },
              ]}
              value={last === "recent" && recent === total ? "all" : last}
              onChange={setLast}
            />
          </View>
        )}
        <Text accessibilityLiveRegion="polite" style={{ color: theme.text, fontSize: 13, lineHeight: 18 }}>
          {cost.pieces === 0
            ? t("digest.nothing")
            : t("digest.estimate", {
                tokens: format.number(cost.tokens_in + cost.tokens_out),
                cost:
                  item.price && price !== null
                    ? format.number(price, { style: "currency", currency: item.price.currency })
                    : "none",
              })}
        </Text>
      </Card>

      {finishes && (
        <Card>
          <Choose label={t("look.finish")} value={finish} onChange={setFinish} />
          <Note>{t("look.finishHint")}</Note>
        </Card>
      )}
      <Note>{t("preview.kept")}</Note>
      {nothing && <Notice tone="warn">{t("preview.nothing")}</Notice>}
      <Actions end>
        <Button
          kind="neutral"
          label={t("preview.cancel")}
          busy={cancelling}
          disabled={starting}
          onPress={onCancel}
        />
        <Button
          label={t("preview.run")}
          busy={starting}
          disabled={nothing || cancelling}
          onPress={() =>
            onStart({
              secrets: Object.values(keys),
              digest,
              skip: skip.filter((s) => parts.some((x) => x === s)),
              folder,
              then: finish ? finishes : null,
              proposals: finish ? pickedIds(proposals, picks) : [],
            })
          }
        />
      </Actions>
    </>
  );
}

function Choose({
  label,
  value,
  onChange,
}: {
  label: string;
  value: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <View style={styles.choose}>
      <View style={styles.fill}>
        <Label>{label}</Label>
      </View>
      <Toggle label={label} value={value} onChange={onChange} />
    </View>
  );
}

const styles = StyleSheet.create({
  fill: { flex: 1, gap: 2 },
  choose: { flexDirection: "row", alignItems: "center", gap: 10, minHeight: 44 },
});
