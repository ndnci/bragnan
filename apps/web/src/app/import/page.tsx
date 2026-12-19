"use client";

import { useRouter, useSearchParams } from "next/navigation";
import { Suspense, useEffect } from "react";
import { pathOf } from "@/lib/routes";

/**
 * `/import` (ADR-0055): the link the hosted service may give a new customer. It opens My Bragnan →
 * Import on the home screen, where the archive goes straight to this instance after sign-in.
 * `?method=ssh` opens it on the SSH tab, where this instance fetches the folder itself (ADR-0057).
 */
export default function ImportPage() {
  return (
    <Suspense fallback={null}>
      <OpenImport />
    </Suspense>
  );
}

function OpenImport() {
  const router = useRouter();
  const view = useSearchParams().get("method") === "ssh" ? "ssh" : undefined;
  useEffect(() => {
    router.replace(pathOf({ panel: "account", section: "import", view }));
  }, [router, view]);
  return null;
}
