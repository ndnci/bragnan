"use client";

import { notifications } from "@mantine/notifications";
import { useQueryClient } from "@tanstack/react-query";
import { useTranslations } from "next-intl";
import { useEffect } from "react";
import { passwordDue, saysNoPassword } from "@bragnan/client";
import { ApiError } from "@bragnan/sdk";
import { unsaid } from "@/lib/errors";

/** The time a screen has to say a refusal itself, under its field or in its own words. */
const ITS_TURN = 400;

/** Without a session the page goes to the sign-in, and the recorded demo says what it cannot do beside its own controls. */
const ELSEWHERE = ["unauthenticated", "demo"];

/**
 * Says every refusal that no part of the screen said: about a field that is not there, or of a button without words for
 * it. An action never fails in silence, whatever its screen forgot.
 *
 * A window opened just after the sign-in has no field for the password. When the server asks for one since, what the window
 * was made from is read again, and the field comes with the refusal under it.
 */
export function Refusals() {
  const qc = useQueryClient();
  const t = useTranslations();
  useEffect(
    () =>
      qc.getMutationCache().subscribe((event) => {
        if (event.type !== "updated" || event.action.type !== "error" || event.mutation.meta?.quiet) return;
        const error: unknown = event.action.error;
        if (error instanceof ApiError && ELSEWHERE.includes(error.code)) return;
        if (passwordDue(error))
          void qc.invalidateQueries({ predicate: (query) => saysNoPassword(query.state.data) });
        setTimeout(() => {
          const message = unsaid(error, t);
          if (message)
            notifications.show({
              message,
              color: "red",
              closeButtonProps: { "aria-label": t("common.close") },
            });
        }, ITS_TURN);
      }),
    [qc, t],
  );
  return null;
}
