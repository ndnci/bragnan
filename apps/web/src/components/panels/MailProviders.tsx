"use client";

import { Anchor, Select } from "@mantine/core";
import { IconExternalLink, IconMail } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useMe, useOAuthProviders } from "@/lib/api";
import { OTHER, findProvider, mailProviders, matchesProvider, type MailProvider } from "@/lib/mailProviders";

/** A provider's mark in a 20 px tile, its first letter when there is no mark, an envelope for another server. */
export function ProviderLogo({ provider, size = 20 }: { provider?: MailProvider; size?: number }) {
  if (provider?.logo)
    return (
      // eslint-disable-next-line @next/next/no-img-element -- a 20 px SVG: nothing to optimize
      <img
        src={`/mail-providers/${provider.logo}.svg`}
        alt=""
        aria-hidden="true"
        width={size}
        height={size}
        className="shrink-0 rounded-[5px]"
      />
    );
  return (
    <span
      aria-hidden="true"
      style={{ width: size, height: size, fontSize: Math.round(size * 0.55) }}
      className="inline-grid shrink-0 place-items-center rounded-[5px] border border-line bg-surface-2 font-semibold leading-none text-muted"
    >
      {provider ? provider.name.charAt(0).toUpperCase() : <IconMail size={Math.round(size * 0.7)} />}
    </span>
  );
}

/**
 * Why sign-in with Google or Microsoft cannot be used here, or null when it can. Administrators
 * also read where it is set up.
 */
export function useOAuthOff() {
  const t = useTranslations("mail.oauth");
  const providers = useOAuthProviders();
  const admin = useMe().data?.user.is_instance_admin ?? false;
  return (p: "google" | "microsoft"): string | null => {
    if (providers.data?.[p]) return null;
    if (providers.isLoading) return t("checking");
    return admin ? `${t(`notConfigured.${p}`)} ${t(`adminHint.${p}`)}` : t(`notConfigured.${p}`);
  };
}

/** The addresses a provider serves, to tell it apart in the list. */
const domains = (p: MailProvider) =>
  p.keywords
    .filter((k) => /^[a-z0-9-]+(\.[a-z0-9-]+)+$/.test(k))
    .slice(0, 3)
    .join(", ");

/** The searchable list of providers, with their marks; those Bragnan cannot use say why. */
export function ProviderSelect({ value, onChange }: { value: string; onChange: (id: string) => void }) {
  const t = useTranslations("mail");
  const oauthOff = useOAuthOff();
  const off = (p: MailProvider) =>
    p.kind === "unsupported" ? t(`unsupported.${p.id}`) : p.kind === "oauth" ? oauthOff(p.oauth) : null;
  const data = [
    ...mailProviders.map((p) => ({ value: p.id, label: p.name, disabled: off(p) !== null })),
    { value: OTHER, label: t("otherProvider") },
  ];
  return (
    <Select
      label={t("provider")}
      description={t("providerHint")}
      placeholder={t("providerSearch")}
      searchable
      allowDeselect={false}
      value={value || null}
      data={data}
      maxDropdownHeight={320}
      // Below the field, even on a phone: above it, the list would hide what is being typed.
      comboboxProps={{ middlewares: { flip: false, shift: false } }}
      // An entry that is off stays readable: its reason is the point of showing it.
      styles={{ option: { opacity: 1 } }}
      leftSection={<ProviderLogo provider={findProvider(value)} />}
      filter={({ options, search }) =>
        options.filter((o) => {
          if (!("value" in o) || o.value === OTHER) return true;
          const p = findProvider(o.value);
          return p ? matchesProvider(p, search) : false;
        })
      }
      renderOption={({ option }) => {
        const p = findProvider(option.value);
        const said = p ? (off(p) ?? domains(p)) : t("otherProviderHint");
        return (
          <div className="flex min-w-0 items-start gap-2.5 py-0.5">
            <ProviderLogo provider={p} />
            <div className="min-w-0">
              <div className={`text-[13px] leading-5 ${option.disabled ? "text-muted" : ""}`}>
                {option.label}
              </div>
              {said && <div className="text-[11px] leading-4 text-muted">{said}</div>}
            </div>
          </div>
        );
      }}
      onChange={(v) => v && onChange(v)}
    />
  );
}

/** What a provider asks before Bragnan can use it, with a link to its own help page. */
export function ProviderAdvice({ provider }: { provider: MailProvider }) {
  const t = useTranslations("mail");
  const lines: string[] = [];
  let link = provider.docs;
  if (provider.kind === "password") {
    lines.push(...provider.needs.map((n) => t(`needs.${n}`)));
    if (provider.note) lines.push(t(`providerNotes.${provider.id}`));
    link = provider.help ?? provider.docs;
  } else if (provider.kind === "bridge") {
    lines.push(t("bridge"));
  } else if (provider.kind === "oauth") {
    lines.push(t("oauth.only"));
  }
  if (!lines.length) return null;
  return (
    <div className="flex flex-col gap-1 rounded-xl border border-line bg-surface-2 px-3 py-2 text-xs">
      {lines.map((l) => (
        <p key={l} className="m-0">
          {l}
        </p>
      ))}
      <Anchor href={link} target="_blank" rel="noopener noreferrer" size="xs" className="self-start">
        <span className="inline-flex items-center gap-1">
          {t("providerHelp", { provider: provider.name })}
          <IconExternalLink size={12} aria-hidden="true" />
        </span>
      </Anchor>
    </div>
  );
}
