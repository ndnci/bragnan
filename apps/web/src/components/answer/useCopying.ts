import { useTranslations } from "next-intl";
import { useEffect, useRef, useState } from "react";
import { useNotify } from "../panels/ui";

/** A button that copies: it works, says how it went, and shows for a moment that it is done. */
export function useCopying() {
  const t = useTranslations("answer.copy");
  const notify = useNotify();
  const [state, setState] = useState<"idle" | "working" | "done">("idle");
  const timer = useRef(0);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const run = async (work: () => Promise<"copied" | "saved">) => {
    setState("working");
    try {
      const how = await work();
      setState("done");
      notify.saved(t(how));
    } catch {
      setState("idle");
      notify.warn(t("failed"));
      return;
    }
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setState("idle"), 2000);
  };
  return { state, run };
}
