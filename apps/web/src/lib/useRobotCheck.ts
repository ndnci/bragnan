"use client";

import { ApiError, unwrap, type Schemas } from "@bragnan/sdk";
import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "./api";
import { isOutside, solve } from "./robotCheck";

type Check = Schemas["SignInRobotCheck"];

/** Whether a refused sign-in was about the check: it is asked for, or its answer was not accepted. */
export const aboutCheck = (err: unknown) =>
  err instanceof ApiError && err.fields.some((f) => f.field === "check");

/**
 * The check against robots of the sign-in page (ADR-0278). An answer works once: another is asked for after each try.
 * Bragnan's own is worked on as soon as it is known to be needed, while the password is typed.
 */
export function useRobotCheck() {
  const [check, setCheck] = useState<Check | null>(null);
  const [answer, setAnswer] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  /** Changes with each new check: the box of a service is shown afresh. */
  const [round, setRound] = useState(0);
  const work = useRef<{ stop: AbortController; done: Promise<string | null> } | null>(null);

  const again = useCallback(async (needed = false): Promise<Check | null> => {
    work.current?.stop.abort();
    work.current = null;
    setAnswer(null);
    setFailed(false);
    // Without an answer, the sign-in goes on and says itself what is missing.
    const now = await unwrap(api.GET("/api/v1/auth/robot-check")).catch(() => null);
    const asked = now && { ...now, needed: now.needed || needed };
    if (asked?.needed && asked.puzzle) {
      const stop = new AbortController();
      work.current = { stop, done: solve(asked.puzzle, stop.signal) };
    }
    setCheck(asked);
    setRound((r) => r + 1);
    return asked;
  }, []);

  useEffect(() => {
    // Asked once the page is there: nothing is drawn differently before it is known.
    const first = setTimeout(() => void again(), 0);
    return () => {
      clearTimeout(first);
      work.current?.stop.abort();
    };
  }, [again]);

  const setBroken = useCallback(() => setFailed(true), []);
  const outside = check?.needed && isOutside(check.service) ? check.service : null;
  return {
    /** The box to show, if any. */
    outside: outside && check?.site_key ? { service: outside, siteKey: check.site_key, round } : null,
    /** Bragnan's own is asked for: nothing to do, only to wait. */
    own: !!check?.needed && check.service === "own",
    /** The person has something to do before signing in. */
    waiting: !!outside && !answer,
    failed,
    setAnswer,
    setBroken,
    again,
    /** What goes with the password; waits for the end of the calculation. */
    take: async (): Promise<string | undefined> => (await work.current?.done) ?? answer ?? undefined,
  };
}
