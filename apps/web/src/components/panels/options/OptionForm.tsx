"use client";

import { Button, NumberInput, PasswordInput, Switch, Textarea, TextInput } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { useDebouncedValue, useMediaQuery } from "@mantine/hooks";
import { IconExternalLink, IconWorldOff } from "@tabler/icons-react";
import { ApiError } from "@bragnan/sdk";
import { useTranslations } from "next-intl";
import { Fragment, useState, type FormEvent } from "react";
import {
  useInstanceSettings,
  useRemoveInstanceSetting,
  useSaveInstanceSetting,
  type InstanceSetting,
  type InstanceSettingField,
  type InstanceSettings,
} from "@/lib/api";
import { ServiceMark } from "../../BrandLogo";
import { CopyIcon } from "../../Copy";
import { searchBrands } from "@/lib/brands";
import { codeMessage, drawn, errorMessage } from "@/lib/errors";
import { useHour } from "@/lib/hour";
import {
  draftOf,
  isAbout,
  isHour,
  isMissing,
  isService,
  keepsSecret,
  SERVICES,
  valuesOf,
} from "@/lib/instanceOptions";
import { OPTION_EDITORS } from "@/lib/optionEditors";
import { isOutside } from "@/lib/robotCheck";
import { PHONE } from "@/lib/screen";
import { GuideLink, SubmitButton } from "../../Explain";
import { FormActions, FormModal } from "../../FormModal";
import { QrCode } from "../../QrCode";
import { Select } from "../../Select";
import { useNotify } from "../ui";
import { needsTrial, RobotCheckTrial } from "./RobotCheckTrial";

/** What a refusal says under each field; `setting` is about the whole form. */
function useOptionErrors(error: unknown): Record<string, string> {
  const t = useTranslations("options.errors");
  const tc = useTranslations();
  if (!(error instanceof ApiError) || !error.fields.length)
    return error ? { setting: errorMessage(error, tc) } : {};
  return drawn(
    error,
    Object.fromEntries(
      error.fields.map((f) => [
        f.field,
        f.field !== "password" && t.has(f.code) ? t(f.code) : codeMessage(f.code, tc),
      ]),
    ),
  );
}

/** The password, asked for what decides who signs in or what is reached unless the sign-in is recent. */
function usePasswordCheck(setting: InstanceSetting) {
  const t = useTranslations("options");
  const settings = useInstanceSettings().data;
  const [password, setPassword] = useState("");
  const needed = setting.sensitive && (settings?.needs_password ?? false);
  const asks = needed && (settings?.has_password ?? false);
  return {
    password: asks ? password : null,
    missing: asks && !password,
    /** Signed in without a password, too long ago: only a new sign-in proves who it is. */
    signInAgain: needed && !asks,
    field: (error: string | undefined) =>
      asks && (
        <PasswordInput
          label={t("password")}
          description={t("passwordWhy")}
          autoComplete="current-password"
          required
          value={password}
          error={error}
          onChange={(e) => setPassword(e.currentTarget.value)}
        />
      ),
  };
}

/** Changes a setting. A service comes with the steps to register Bragnan there. */
export function OptionForm({
  setting,
  proposed,
  onSaved,
  onClose,
}: {
  setting: InstanceSetting | null;
  /** Values the assistant proposes, by field (ADR-0140): filled in, for the person to check. */
  proposed?: Record<string, string>;
  onSaved?: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("options");
  // Kept while its window closes.
  const [last, setLast] = useState(setting);
  if (setting && setting !== last) setLast(setting);
  const Own = last && OPTION_EDITORS[last.id];
  if (Own) return <Own setting={last} opened={!!setting} onSaved={onSaved} onClose={onClose} />;
  return (
    <FormModal opened={!!setting} onClose={onClose} title={setting ? t(`units.${setting.id}.name`) : ""}>
      {setting && <Fields setting={setting} proposed={proposed} onSaved={onSaved} onClose={onClose} />}
    </FormModal>
  );
}

function Fields({
  setting,
  proposed,
  onSaved,
  onClose,
}: {
  setting: InstanceSetting;
  proposed?: Record<string, string>;
  onSaved?: () => void;
  onClose: () => void;
}) {
  const t = useTranslations("options");
  const save = useSaveInstanceSetting();
  const notify = useNotify();
  const check = usePasswordCheck(setting);
  const errors = useOptionErrors(save.error);
  const [draft, setDraft] = useState(() => draftOf(setting, proposed));
  const [removed, setRemoved] = useState<ReadonlySet<string>>(new Set());
  // The check against robots works here once with these keys before it is on for everyone.
  const trial = needsTrial(setting, draft);
  const [typed] = useDebouncedValue(draft, 600);
  const keys = JSON.stringify([typed.service, typed.site_key, typed.secret]);
  const [passed, setPassed] = useState<string | null>(null);
  const untried = trial && (typed !== draft || passed !== keys);
  const set = (name: string, value: string) => setDraft((d) => ({ ...d, [name]: value }));

  if (check.signInAgain) return <SignInAgain onClose={onClose} />;
  const submit = (e: FormEvent) => {
    e.preventDefault();
    save.mutate(
      { unit: setting.id, values: valuesOf(setting, draft, removed), password: check.password },
      {
        onSuccess: () => {
          notify.saved();
          onSaved?.();
          onClose();
        },
      },
    );
  };
  return (
    <form className="flex flex-col gap-4" onSubmit={submit}>
      {isService(setting) ? (
        <Steps setting={setting} />
      ) : (
        <p className="m-0 text-[13px] text-muted">{t(`units.${setting.id}.about`)}</p>
      )}
      <div className="flex flex-col gap-3">
        {setting.fields
          .filter((f) => isAbout(f, draft))
          .map((f) => (
            <Field
              key={f.name}
              setting={setting}
              field={f}
              value={draft[f.name] ?? ""}
              kept={keepsSecret(setting, f, draft) && !removed.has(f.name)}
              error={errors[f.name]}
              onChange={(v) => set(f.name, v)}
              onRemove={() => setRemoved((r) => new Set(r).add(f.name))}
            />
          ))}
        {trial && isOutside(typed.service) && (
          <RobotCheckTrial
            key={keys}
            service={typed.service}
            siteKey={typed.site_key?.trim() ?? ""}
            values={valuesOf(setting, typed, removed)}
            ready={!isMissing(setting, typed)}
            onPassed={() => setPassed(keys)}
          />
        )}
        {check.field(errors.password)}
      </div>
      {errors.setting && <Alert color="red">{errors.setting}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton
          disabled={isMissing(setting, draft) || check.missing || untried}
          reason={untried && !isMissing(setting, draft) ? t("tryFirst") : undefined}
          loading={save.isPending}
        >
          {t("save")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

/** Takes a setting away: its default applies again, or the service is no longer offered. */
export function OptionRemoval({
  setting,
  onClose,
}: {
  setting: InstanceSetting | null;
  onClose: () => void;
}) {
  const t = useTranslations("options");
  return (
    <FormModal opened={!!setting} onClose={onClose} title={setting ? t(`units.${setting.id}.name`) : ""}>
      {setting && <Removal setting={setting} onClose={onClose} />}
    </FormModal>
  );
}

function Removal({ setting, onClose }: { setting: InstanceSetting; onClose: () => void }) {
  const t = useTranslations("options");
  const remove = useRemoveInstanceSetting();
  const notify = useNotify();
  const check = usePasswordCheck(setting);
  const errors = useOptionErrors(remove.error);
  const service = isService(setting);
  if (check.signInAgain) return <SignInAgain onClose={onClose} />;
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        remove.mutate(
          { unit: setting.id, password: check.password },
          {
            onSuccess: () => {
              notify.saved();
              onClose();
            },
          },
        );
      }}
    >
      <p className="m-0 text-sm">
        {t(service ? "removeConfirm" : "resetConfirm", { name: t(`units.${setting.id}.name`) })}
      </p>
      {check.field(errors.password)}
      {errors.setting && <Alert color="red">{errors.setting}</Alert>}
      <FormActions onCancel={onClose}>
        <SubmitButton
          color={service ? "red" : undefined}
          disabled={check.missing}
          loading={remove.isPending}
          data-autofocus
        >
          {t(service ? "remove" : "reset")}
        </SubmitButton>
      </FormActions>
    </form>
  );
}

function SignInAgain({ onClose }: { onClose: () => void }) {
  const t = useTranslations("options");
  return (
    <div className="flex flex-col gap-4">
      <p className="m-0 text-sm">{t("signInAgain")}</p>
      <FormActions onCancel={onClose}>{null}</FormActions>
    </div>
  );
}

/** The addresses a service needs to come back to Bragnan, each with the text that names it. */
function callbacksOf(id: string, s: InstanceSettings): { name: string; address: string }[] {
  const one = (address: string | undefined) => (address ? [{ name: "callback", address }] : []);
  if (id === "google" || id === "microsoft" || id === "dropbox") return one(s.oauth_callback);
  if (id === "oidc") return one(s.oidc_callback);
  if (id === "saml")
    return [
      { name: "callback", address: s.saml_metadata },
      { name: "answers", address: s.saml_answers },
    ];
  return one(s.chat_webhooks[id]);
}

/** What to do at the service before filling the form in. */
function Steps({ setting: { id } }: { setting: InstanceSetting }) {
  const t = useTranslations("options");
  const settings = useInstanceSettings().data;
  const tc = useTranslations("chats");
  const phone = useMediaQuery(PHONE);
  const { console, guide, onPhone } = SERVICES[id]!;
  const callbacks = settings ? callbacksOf(id, settings) : [];
  const steps = t.has(`units.${id}.steps`) ? (t.raw(`units.${id}.steps`) as string[]) : [];
  return (
    <div className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-3">
      {steps.length > 0 ? (
        <ol className="m-0 flex list-decimal flex-col gap-1 ps-5 text-[13px]">
          {steps.map((step) => (
            <li key={step}>{step}</li>
          ))}
        </ol>
      ) : (
        <p className="m-0 text-[13px]">{t(`units.${id}.about`)}</p>
      )}
      {callbacks.length > 0 && (
        <div className="flex flex-col gap-1">
          {callbacks.map(({ name, address }) => (
            <Fragment key={name}>
              <b className="text-[13px] font-medium">
                {t.has(`units.${id}.${name}`) ? t(`units.${id}.${name}`) : t("services.callback")}
              </b>
              <div className="flex items-center gap-2 rounded-lg border border-line bg-bg px-2 py-1">
                <code className="min-w-0 flex-1 text-xs [overflow-wrap:anywhere]">{address}</code>
                <CopyIcon value={address} />
              </div>
            </Fragment>
          ))}
          {!(settings && id in settings.chat_webhooks) && (
            <p className="m-0 text-xs text-muted">{t("services.callbackInfo")}</p>
          )}
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        {console && (
          <Button
            component="a"
            href={console}
            target="_blank"
            rel="noopener noreferrer"
            size="xs"
            variant="default"
            leftSection={<IconExternalLink size={14} aria-hidden="true" />}
          >
            {t("console", { name: t(`units.${id}.open`) })}
          </Button>
        )}
        <GuideLink page={guide} />
      </div>
      {onPhone && console && !phone && (
        <div className="flex flex-wrap items-center gap-3">
          <QrCode value={console} alt={tc("qr", { channel: onPhone })} size={112} />
          <p className="m-0 words text-xs text-muted">{tc("scan", { channel: onPhone })}</p>
        </div>
      )}
    </div>
  );
}

/** The logo of a service among the choices. */
function choiceIcon(unit: string, choice: string, name: string) {
  if (unit !== "web_search") return undefined;
  return choice in searchBrands ? (
    <ServiceMark brand={searchBrands[choice]} name={name} />
  ) : (
    <IconWorldOff size={18} stroke={1.6} className="shrink-0" aria-hidden="true" />
  );
}

function Field({
  setting: { id },
  field: f,
  value,
  kept,
  error,
  onChange,
  onRemove,
}: {
  setting: InstanceSetting;
  field: InstanceSettingField;
  value: string;
  /** A secret is saved and stays unless another one is typed. */
  kept: boolean;
  error?: string;
  onChange: (value: string) => void;
  onRemove: () => void;
}) {
  const t = useTranslations("options");
  const text = (key: string) => (t.has(`units.${id}.${key}`) ? t(`units.${id}.${key}`) : undefined);
  // A setting of one value has the name of the setting; a field called "name" has its own word.
  const alone = f.name === "value";
  const hourOf = useHour();
  const label = (alone ? text("name") : f.name === "name" ? text("name_") : text(f.name)) ?? f.name;
  const hint = text(`${f.name}Hint`);
  const common = { label, required: f.required && !kept, error };
  const said = (...parts: (string | false | null | undefined)[]) =>
    parts.filter(Boolean).join(" ") || undefined;
  switch (f.kind) {
    case "secret":
      return (
        <div className="flex flex-col gap-1">
          <PasswordInput
            {...common}
            description={said(hint, kept && t("keepSecret"))}
            placeholder={f.required || kept ? undefined : t("optional")}
            autoComplete="new-password"
            value={value}
            onChange={(e) => onChange(e.currentTarget.value)}
          />
          {kept && !f.required && (
            <Button size="compact-xs" variant="subtle" color="red" className="self-start" onClick={onRemove}>
              {t("remove")}
            </Button>
          )}
        </div>
      );
    case "toggle":
      return (
        <Switch
          label={label}
          description={hint}
          error={error}
          checked={value === "true"}
          onChange={(e) => onChange(String(e.currentTarget.checked))}
        />
      );
    case "choice":
      return (
        <Select
          {...common}
          description={hint}
          allowDeselect={false}
          data={f.choices.map((c) => ({
            value: c,
            label: text(`${f.name}_${c}`) ?? c,
            hint: text(`${f.name}_${c}Hint`),
            icon: choiceIcon(id, c, text(`${f.name}_${c}`) ?? c),
          }))}
          value={value}
          onChange={(v) => v && onChange(v)}
        />
      );
    case "number":
      if (isHour(id, f.name))
        return (
          <Select
            {...common}
            description={hint}
            allowDeselect={false}
            data={Array.from({ length: 24 }, (_, h) => ({
              value: String(h),
              label: hourOf(h),
              hint: String(h) === f.default ? t("recommended") : undefined,
            }))}
            value={value}
            onChange={(v) => v && onChange(v)}
          />
        );
      return (
        <div className="flex flex-col gap-2">
          <NumberInput
            {...common}
            description={said(
              hint,
              f.recommended != null && t("suits", { value: f.recommended }),
              f.min != null && f.max != null && t("range", { min: f.min, max: f.max }),
              f.zero && t("noLimit"),
              f.default && t("default", { value: f.default }),
            )}
            allowDecimal={false}
            allowNegative={false}
            thousandSeparator=" "
            value={value === "" ? "" : Number(value)}
            onChange={(v) => onChange(String(v))}
            data-autofocus
          />
          {f.recommended != null && Number(value) > f.recommended && (
            <Alert color="yellow" variant="light">
              {t("overSuits", { value: f.recommended })}
            </Alert>
          )}
        </div>
      );
    case "list":
    case "long":
      return (
        <Textarea
          {...common}
          description={said(hint, f.kind === "list" && t("listHint"))}
          placeholder={f.kind === "list" ? text("example") : t("optional")}
          autosize
          minRows={3}
          maxRows={10}
          spellCheck={false}
          styles={{ input: { fontFamily: "var(--font-mono, monospace)", fontSize: 13 } }}
          value={value}
          onChange={(e) => onChange(e.currentTarget.value)}
          data-autofocus
        />
      );
    default:
      return (
        <TextInput
          {...common}
          description={said(hint, f.default && t("default", { value: f.default }))}
          placeholder={f.required ? undefined : (f.default ?? t("optional"))}
          spellCheck={false}
          value={value}
          onChange={(e) => onChange(e.currentTarget.value)}
        />
      );
  }
}
