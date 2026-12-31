"use client";

import { Button } from "@mantine/core";
import { useTranslations } from "next-intl";
import { createContext, Fragment, useContext, useEffect, useState, type ReactNode } from "react";
import { Alert } from "./Alert";
import { Explained } from "./Explain";

const Typed = createContext<(unsaved: boolean) => void>(() => undefined);

/** Said by a form inside a `KeptForm`: whether it holds something that is not saved, nor being saved. */
export function useUnsaved(unsaved: boolean): void {
  const say = useContext(Typed);
  useEffect(() => say(unsaved), [say, unsaved]);
}

/**
 * A form over something that also changes elsewhere, by somebody else, the assistant or another device (ADR-0189).
 * It starts again from what is new, except while something typed in it is not saved: then it stays, and says so.
 */
export function KeptForm<T>({
  value,
  version,
  children,
}: {
  value: T;
  /** Changes with what the form shows. */
  version: string;
  children: (value: T) => ReactNode;
}) {
  const t = useTranslations("common.kept");
  const tips = useTranslations("tips.kept");
  const [held, setHeld] = useState({ value, version });
  const [unsaved, setUnsaved] = useState(false);
  const same = held.version === version;
  if (!same && !unsaved) setHeld({ value, version });
  return (
    <Typed.Provider value={setUnsaved}>
      {!same && unsaved && (
        <Alert
          color="yellow"
          variant="light"
          role="status"
          title={t("title")}
          data-testid="changed-elsewhere"
        >
          <div className="flex flex-col items-start gap-2 text-sm">
            {t("about")}
            <Explained info={tips("take")}>
              <Button size="compact-sm" variant="default" onClick={() => setUnsaved(false)}>
                {t("take")}
              </Button>
            </Explained>
          </div>
        </Alert>
      )}
      <Fragment key={held.version}>{children(same ? value : held.value)}</Fragment>
    </Typed.Provider>
  );
}
