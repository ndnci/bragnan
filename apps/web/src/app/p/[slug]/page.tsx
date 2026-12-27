import { PublicApp } from "./PublicApp";

/**
 * The static demo is files, and wants the address of each: it has one, which says that the page is gone. On a server
 * there must be no such function at all (see the presence screen).
 */
export const generateStaticParams =
  process.env.NEXT_PUBLIC_BRAGNAN_DEMO === "1" ? () => [{ slug: "demo" }] : undefined;

/** The page of an app on the web (ADR-0202). */
export default function Page() {
  return <PublicApp />;
}
