"use client";

import { useRouter } from "next/navigation";
import { useEffect } from "react";
import { useUi } from "@/lib/store";

/**
 * `/import` (ADR-0055): the link the hosted service may give a new customer. It opens Settings →
 * Import on the home screen, where the archive goes straight to this instance after sign-in.
 */
export default function ImportPage() {
  const router = useRouter();
  useEffect(() => {
    useUi.getState().openSettings("import");
    router.replace("/");
  }, [router]);
  return null;
}
