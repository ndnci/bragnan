import { HydrationBoundary } from "@tanstack/react-query";
import { headers } from "next/headers";
import { notFound, redirect } from "next/navigation";
import { Presence } from "@/components/Presence";
import { oldLink } from "@/lib/oldLinks";
import { routeOf, signInPath } from "@/lib/routes";
import { SHELL_HEADER } from "@/lib/offline/shell";
import { loadHome } from "@/lib/server";

const demo = process.env.NEXT_PUBLIC_BRAGNAN_DEMO === "1";

// The presence screen, under every address of the app (ADR-0081): a layout, so that it stays in
// place while the address changes. Per visitor: reading the visitor's cookies (loadHome) makes it
// dynamic, never cached. The static demo (ADR-0047) has no server: it renders the signed-out shell
// and loads on the client.
export default async function HomeLayout({ children }: { children: React.ReactNode }) {
  const asked = demo ? "/" : ((await headers()).get("x-bragnan-path") ?? "/");
  // Relative, so here rather than in the proxy, which would need this server's public address.
  const old = oldLink(asked);
  if (old) redirect(old);
  // Before asking the API anything: the robots that try every address cost nothing.
  const route = routeOf(asked);
  if (!route) notFound();
  // The page a device keeps to open by itself (ADR-0245) is the same for everybody: it reads who is there.
  const initial =
    !demo && (await headers()).has(SHELL_HEADER) ? { kind: "unknown" as const } : await loadHome();
  if (initial.kind === "signedOut") redirect(initial.to === "/login" ? signInPath(asked) : initial.to);
  return (
    <HydrationBoundary state={initial.kind === "signedIn" ? initial.state : undefined}>
      <Presence opening={route.panel === null ? route.request : undefined} />
      {children}
    </HydrationBoundary>
  );
}
