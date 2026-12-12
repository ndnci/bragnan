import { HydrationBoundary } from "@tanstack/react-query";
import { redirect } from "next/navigation";
import { Presence } from "@/components/Presence";
import { loadHome } from "@/lib/server";

// Per visitor: reading the visitor's cookies (loadHome) makes the page dynamic, never cached. The
// static demo (ADR-0047) has no server: it renders the signed-out shell and loads on the client.
export default async function Home() {
  const initial = await loadHome();
  if (initial.kind === "signedOut") redirect(initial.to);
  return (
    <HydrationBoundary state={initial.kind === "signedIn" ? initial.state : undefined}>
      <Presence />
    </HydrationBoundary>
  );
}
