"use client";

import { Button, Collapse } from "@mantine/core";
import { IconChevronDown, IconDownload } from "@tabler/icons-react";
import { useLocale, useTranslations } from "next-intl";
import { useId, useState } from "react";
import { voiceShelf } from "@bragnan/client/voice";
import { GuideLink } from "@/components/Explain";
import { Notice } from "@/components/Notice";
import { useLocalVoice, useServer, type LocalVoice, type ServerAction } from "@/lib/api";
import { useUi } from "@/lib/store";
import { OptionCard, OptionRows } from "../OptionsSettings";
import { SeeJob } from "../server/RunningJob";
import { ServerActionModal } from "../server/ServerActionModal";
import { Card, ListSkeleton } from "../ui";
import { InstallVoice, type LocalModel } from "./InstallVoice";
import { VoiceModelRow } from "./VoiceModelRow";
import { useSizes } from "./words";

/**
 * Administration → Voice: by what it is for. What writes down what people say, what reads aloud, what tells voices
 * apart, and the phrase that wakes the assistant.
 */
export function InstanceVoice() {
  const t = useTranslations("voice.local");
  const { data } = useLocalVoice();
  const [asked, setAsked] = useState<string | null>(null);
  if (!data) return <ListSkeleton rows={3} />;
  const models = (data.reachable && data.status?.models) || null;
  const list = (kind: "stt" | "tts") =>
    models && <Models kind={kind} data={data} models={models} onInstall={setAsked} />;
  const who = models?.filter((m) => m.kind === "who") ?? [];
  return (
    <div className="flex flex-col gap-4">
      <Card id="voice-listen" title={t("sttTitle")} intro={t("sttIntro")}>
        <OptionRows id="dictation" title={t("sttTitle")} />
        {data.configured ? (
          <>
            <h4 className="m-0 text-sm font-semibold">{t("sttModels")}</h4>
            {models ? (
              <>
                <p className="m-0 text-xs text-muted">{t("oneIsEnough")}</p>
                {list("stt")}
                <Machine data={data} />
              </>
            ) : (
              <Notice tone="warn">{t("unreachable")}</Notice>
            )}
          </>
        ) : (
          <Absent />
        )}
      </Card>
      {models && (
        <Card id="voice-speak" title={t("ttsTitle")} intro={t("ttsIntro")}>
          {list("tts")}
        </Card>
      )}
      {who.length > 0 && (
        <Card id="voice-who" title={t("whoTitle")} intro={t("whoIntro")}>
          <Rows data={data} models={who} onInstall={setAsked} />
        </Card>
      )}
      <OptionCard id="wake" />
      <InstallVoice model={models?.find((m) => m.id === asked) ?? null} onClose={() => setAsked(null)} />
    </div>
  );
}

interface ListOf {
  data: LocalVoice;
  models: LocalModel[];
  onInstall: (id: string) => void;
}

function Rows({ data, models, advised, onInstall }: ListOf & { advised?: string }) {
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0">
      {models.map((m) => (
        <VoiceModelRow
          key={m.id}
          model={m}
          advised={m.id === advised}
          canManage={data.can_manage}
          installing={data.installing.includes(m.id)}
          failed={data.failed.find((f) => f.model === m.id)?.error}
          onInstall={() => onInstall(m.id)}
        />
      ))}
    </ul>
  );
}

/** What is installed or advised, and the others behind one button. */
function Models({ kind, data, models, onInstall }: ListOf & { kind: "stt" | "tts" }) {
  const t = useTranslations("voice.local");
  const locale = useLocale();
  const id = useId();
  const [all, setAll] = useState(false);
  const under = (m: LocalModel) => data.installing.includes(m.id) || Boolean(m.receiving);
  const { shown, others, advised } = voiceShelf(models, kind, locale, under);
  return (
    <>
      {shown.length > 0 && <Rows data={data} models={shown} advised={advised?.id} onInstall={onInstall} />}
      {others.length > 0 && (
        <>
          <Button
            size="compact-sm"
            variant="subtle"
            className="self-start"
            aria-expanded={all}
            aria-controls={id}
            rightSection={
              <IconChevronDown size={14} className={all ? "rotate-180" : undefined} aria-hidden="true" />
            }
            onClick={() => setAll(!all)}
          >
            {t(kind === "stt" ? "otherModels" : "otherVoices", { count: others.length })}
          </Button>
          <Collapse expanded={all} id={id}>
            <Rows data={data} models={others} onInstall={onInstall} />
          </Collapse>
        </>
      )}
    </>
  );
}

/** What the server has for it: said once, under what it is for. */
function Machine({ data }: { data: LocalVoice }) {
  const t = useTranslations("voice.local");
  const { gb } = useSizes();
  const hw = data.status?.hardware;
  if (!hw) return null;
  return (
    <p className="m-0 text-xs text-muted" data-testid="voice-hardware">
      {t("hardware", {
        cores: hw.cores,
        arch: hw.arch,
        memory: gb(hw.memory_mb),
        disk: hw.disk_free_mb == null ? "?" : gb(hw.disk_free_mb),
      })}
      {hw.gpu ? ` ${t("gpuUnused")}` : ""}
    </p>
  );
}

/** The voice service is not there: what it would bring, and how to have it, from here when that can be. */
function Absent() {
  const t = useTranslations("voice.local");
  const ts = useTranslations("server");
  const server = useServer();
  const openSettings = useUi((s) => s.openSettings);
  const [action, setAction] = useState<ServerAction | null>(null);
  const status = server.data?.manager ? server.data.status : undefined;
  const part = status?.components.find((c) => c.component === "voice");
  const busy = status?.job?.state === "running";
  return (
    <div className="flex flex-col gap-3 rounded-xl border border-dashed border-line p-3">
      <p className="m-0 text-sm">{t("absent")}</p>
      <div className="flex flex-wrap items-center gap-2">
        <SeeJob size="xs" />
        {!busy && (
          <Button
            size="xs"
            leftSection={<IconDownload size={14} aria-hidden="true" />}
            onClick={() =>
              part && !part.installed
                ? setAction({ kind: "install", component: "voice" })
                : openSettings("server")
            }
          >
            {part && !part.installed ? t("installService") : ts("open")}
          </Button>
        )}
        <GuideLink page="docs/operations/voice#turn-it-on-docker-compose" />
      </div>
      <ServerActionModal action={action} onChange={setAction} onClose={() => setAction(null)} />
    </div>
  );
}
