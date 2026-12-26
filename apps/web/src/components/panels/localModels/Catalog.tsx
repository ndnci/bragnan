"use client";

import { Anchor, Button, Switch, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useDebouncedValue } from "@mantine/hooks";
import { IconExternalLink, IconPlus, IconSearch } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useState } from "react";
import {
  useInstallLocalModel,
  useLocalModelCatalog,
  type CatalogFilter,
  type LocalCatalogModel,
  type LocalModelsStatus,
} from "@/lib/api";
import { errorMessage, fieldErrors } from "@/lib/errors";
import { blocking, LOCAL_USE_ICONS, LOCAL_USES, standing } from "@/lib/localModels";
import { InfoBadge, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { Select } from "../../Select";
import { Card, Empty, ListSkeleton, useNotify } from "../ui";
import { Download, DownloadButton } from "./Download";
import { RatingFace, Uses, useReason, useSizes } from "./Rating";

const SORTS = ["suggested", "smallest", "largest", "name"] as const;

/** Every model that can be downloaded to this server: search, filter, and see what it can run. */
export function Catalog({ status, size }: { status: LocalModelsStatus; size: number }) {
  const t = useTranslations("settings.localModels");
  const tAll = useTranslations();
  const [filter, setFilter] = useState<CatalogFilter>({ use: null, q: "", fits: true, sort: "suggested" });
  const [q] = useDebouncedValue(filter.q, 250);
  const [adding, setAdding] = useState(false);
  const list = useLocalModelCatalog({ ...filter, q });
  const set = (f: Partial<CatalogFilter>) => setFilter((old) => ({ ...old, ...f }));
  const models = list.data?.pages.flatMap((p) => p.models) ?? [];
  const total = list.data?.pages[0]?.total ?? 0;

  return (
    <Card
      id="local-models-catalog"
      title={t("catalog.title")}
      intro={t("catalog.intro", { count: size })}
      actions={
        <Button
          size="xs"
          variant="default"
          leftSection={<IconPlus size={14} aria-hidden="true" />}
          onClick={() => setAdding(true)}
        >
          {t("byAddress.open")}
        </Button>
      }
    >
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <TextInput
          className="sm:col-span-2"
          label={t("catalog.search")}
          placeholder={t("catalog.searchExample")}
          leftSection={<IconSearch size={16} aria-hidden="true" />}
          value={filter.q}
          onChange={(e) => set({ q: e.currentTarget.value })}
        />
        <Select
          label={t("catalog.use")}
          placeholder={t("catalog.anyUse")}
          clearable
          value={filter.use}
          onChange={(v) => set({ use: LOCAL_USES.find((u) => u === v) ?? null })}
          data={LOCAL_USES.map((u) => {
            const Icon = LOCAL_USE_ICONS[u];
            return {
              value: u,
              label: t(`uses.${u}.name`),
              hint: t(`uses.${u}.help`),
              icon: <Icon size={16} stroke={1.8} className="shrink-0" aria-hidden="true" />,
            };
          })}
        />
        <Select
          label={t("catalog.sort")}
          allowDeselect={false}
          value={filter.sort}
          onChange={(v) => set({ sort: SORTS.find((s) => s === v) ?? "suggested" })}
          data={SORTS.map((s) => ({ value: s, label: t(`catalog.sorts.${s}`) }))}
        />
        <Switch
          className="sm:col-span-2"
          label={t("catalog.fits")}
          description={t("catalog.fitsHelp")}
          checked={filter.fits}
          onChange={(e) => set({ fits: e.currentTarget.checked })}
        />
      </div>

      {list.isError ? (
        <Alert color="red">{errorMessage(list.error, tAll)}</Alert>
      ) : list.isPending ? (
        <ListSkeleton rows={5} />
      ) : (
        <>
          <p className="m-0 text-xs text-muted" role="status">
            {t("catalog.found", { count: total })}
          </p>
          {total === 0 && <Empty>{t("catalog.none")}</Empty>}
          <ul
            className="m-0 flex list-none flex-col gap-2 p-0"
            aria-label={t("catalog.title")}
            aria-busy={list.isPlaceholderData}
          >
            {models.map((m) => (
              <CatalogRow key={m.id} model={m} status={status} />
            ))}
          </ul>
          {list.hasNextPage && (
            <Button
              variant="default"
              className="self-center"
              loading={list.isFetchingNextPage}
              onClick={() => void list.fetchNextPage()}
            >
              {t("catalog.more")}
            </Button>
          )}
        </>
      )}
      <FormModal opened={adding} onClose={() => setAdding(false)} title={t("byAddress.title")} size="md">
        <AddByAddress onDone={() => setAdding(false)} />
      </FormModal>
    </Card>
  );
}

function CatalogRow({ model: m, status }: { model: LocalCatalogModel; status: LocalModelsStatus }) {
  const t = useTranslations("settings.localModels");
  const { bytes } = useSizes();
  const say = useReason();
  const here = standing(status, m.id);
  const stops = blocking(m.assessment);
  const facts = [
    bytes(m.size),
    m.params && t("facts.params", { params: m.params }),
    m.quant,
    m.license && t("facts.license", { license: m.license }),
  ].filter(Boolean);
  return (
    <li
      data-testid={`local-model-${m.id}`}
      className="flex flex-col gap-2 rounded-xl border border-line px-3 py-2.5"
    >
      <div className="flex flex-wrap items-start gap-3 sm:flex-nowrap">
        <RatingFace assessment={m.assessment} />
        <div className="flex words flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <b className="text-sm break-all">{m.id}</b>
            {m.noncommercial && (
              <InfoBadge size="xs" variant="light" color="yellow" info={t("noncommercialInfo")}>
                {t("noncommercial")}
              </InfoBadge>
            )}
            {m.unfiltered && (
              <InfoBadge size="xs" variant="light" color="red" info={t("unfilteredInfo")}>
                {t("unfiltered")}
              </InfoBadge>
            )}
          </div>
          {m.about && (
            <p className="m-0 text-xs text-muted" lang="en">
              {m.about}
            </p>
          )}
          <p className="m-0 text-xs text-muted">{facts.join(" · ")}</p>
          {m.heavy && <p className="m-0 text-xs text-muted">{t("heavy")}</p>}
          <Uses uses={m.uses} />
        </div>
        <div className="flex w-full shrink-0 items-center justify-between gap-2 sm:w-auto sm:flex-col sm:items-end">
          {here.state === "installed" ? (
            <InfoBadge size="sm" variant="light" color="green" info={t("installedInfo")}>
              {t("installed")}
            </InfoBadge>
          ) : (
            here.state === "available" && (
              <DownloadButton
                id={m.id}
                size={bytes(m.size)}
                reason={stops.map(say).filter(Boolean).join(" ") || null}
              />
            )
          )}
          {m.page && (
            <Anchor
              href={m.page}
              target="_blank"
              rel="noopener noreferrer"
              size="xs"
              className="inline-flex items-center gap-1"
              aria-label={t("pageOf", { name: m.id })}
            >
              {t("page")}
              <IconExternalLink size={12} aria-hidden="true" />
            </Anchor>
          )}
        </div>
      </div>
      {here.state === "installing" && <Download install={here.install} />}
    </li>
  );
}

/** A model that is not in the catalog, by its address on Hugging Face. */
function AddByAddress({ onDone }: { onDone: () => void }) {
  const t = useTranslations("settings.localModels.byAddress");
  const tAll = useTranslations();
  const install = useInstallLocalModel();
  const notify = useNotify();
  const [address, setAddress] = useState("");
  const errs = fieldErrors(install.error, tAll);
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        install.mutate(
          { address: address.trim() },
          {
            onSuccess: () => {
              notify.saved(t("asked"));
              onDone();
            },
          },
        );
      }}
    >
      <p className="m-0 text-sm">{t("what")}</p>
      <TextInput
        label={t("label")}
        description={t("help")}
        placeholder="owner/model-GGUF"
        value={address}
        onChange={(e) => setAddress(e.currentTarget.value)}
        error={errs.address}
        data-autofocus
        required
      />
      {install.isError && !errs.address && <Alert color="red">{errorMessage(install.error, tAll)}</Alert>}
      <FormActions onCancel={onDone}>
        <SubmitButton loading={install.isPending} disabled={!address.trim()}>
          {t("add")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}
