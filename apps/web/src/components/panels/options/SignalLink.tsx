"use client";

import { Button, Loader } from "@mantine/core";
import { Alert } from "@/components/Alert";
import { IconCircleCheck } from "@tabler/icons-react";
import { useTranslations } from "next-intl";
import { useCallback, useEffect } from "react";
import { useFinishSignalLink, useStartSignalLink, type InstanceSetting } from "@/lib/api";
import { errorMessage } from "@/lib/errors";
import { FormActions, FormModal } from "../../FormModal";
import { QrCode } from "../../QrCode";

/** Links the Signal service of the server to a phone, as one of its devices (ADR-0104). */
export function SignalLink({
  setting,
  opened,
  onClose,
}: {
  setting: InstanceSetting;
  opened: boolean;
  onClose: () => void;
}) {
  const t = useTranslations("options.signalLink");
  return (
    <FormModal opened={opened} onClose={onClose} title={t("title")}>
      {opened && <Linking setting={setting} onClose={onClose} />}
    </FormModal>
  );
}

function Linking({ setting, onClose }: { setting: InstanceSetting; onClose: () => void }) {
  const t = useTranslations("options.signalLink");
  const tc = useTranslations();
  const start = useStartSignalLink();
  const finish = useFinishSignalLink();
  const account = setting.fields.find((f) => f.name === "account")?.value ?? "";
  const { mutate: begin } = start;
  const { mutate: wait, reset } = finish;
  const uri = start.data?.uri;

  const link = useCallback(() => begin(undefined, { onSuccess: (made) => wait(made.uri) }), [begin, wait]);
  useEffect(link, [link]);

  const linked = finish.data;
  const error = start.error ?? finish.error;
  return (
    <div className="flex flex-col gap-3">
      <p className="m-0 text-[13px] text-muted">{t("why")}</p>
      {linked ? (
        <Alert
          variant="light"
          color={linked.matches ? "teal" : "orange"}
          icon={<IconCircleCheck size={16} aria-hidden="true" />}
        >
          {linked.matches
            ? t("linked", { number: linked.number })
            : t("otherNumber", { number: linked.number, account })}
        </Alert>
      ) : error ? (
        <Alert color="red">{errorMessage(error, tc)}</Alert>
      ) : (
        <div className="flex flex-col items-center gap-2">
          <p className="m-0 self-start text-sm">{t("scan")}</p>
          {uri ? (
            <>
              <QrCode value={uri} alt={t("qr")} size={220} />
              <small className="text-xs text-muted">{t("waiting")}</small>
            </>
          ) : (
            <Loader size="sm" />
          )}
        </div>
      )}
      <FormActions onCancel={onClose}>
        {(error || linked) && (
          <Button
            variant={linked ? "default" : "filled"}
            onClick={() => {
              if (linked) return onClose();
              reset();
              link();
            }}
          >
            {linked ? tc("common.done") : t("again")}
          </Button>
        )}
      </FormActions>
    </div>
  );
}
