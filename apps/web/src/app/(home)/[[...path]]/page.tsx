import { notFound } from "next/navigation";
import { PATHS, routeOf } from "@/lib/routes";

/**
 * The static demo is files: one per address that does not depend on what the account holds. On a
 * server there must be no such function at all: with one, even returning nothing, Next.js takes the
 * page for a static one, and reading the visitor's cookies fails.
 */
export const generateStaticParams =
  process.env.NEXT_PUBLIC_BRAGNAN_DEMO === "1"
    ? () => PATHS.filter((p) => !p.includes("{")).map((p) => ({ path: p.split("/").filter(Boolean) }))
    : undefined;

/** Nothing of its own: the presence screen of the layout reads the address. Others do not exist. */
export default async function Place({ params }: { params: Promise<{ path?: string[] }> }) {
  const { path = [] } = await params;
  if (!routeOf(`/${path.join("/")}`)) notFound();
  return null;
}
