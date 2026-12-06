import { HydrationBoundary } from "@tanstack/react-query";
import { redirect } from "next/navigation";
import { Presence } from "@/components/Presence";
import { loadHome } from "@/lib/server";

// Per visitor: never cached.
export const dynamic = "force-dynamic";

export default async function Home() {
  const initial = await loadHome();
  if (initial.kind === "signedOut") redirect(initial.to);
  return (
    <HydrationBoundary state={initial.kind === "signedIn" ? initial.state : undefined}>
      <Presence />
    </HydrationBoundary>
  );
}
