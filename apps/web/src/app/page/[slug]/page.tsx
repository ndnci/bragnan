import type { Metadata } from "next";
import { publicPageHead } from "@/lib/server";
import { VisitedPage } from "./VisitedPage";

const demo = process.env.NEXT_PUBLIC_BRAGNAN_DEMO === "1";

/** The static demo is files: see the page of an app (`/p/[slug]`). */
export const generateStaticParams = demo ? () => [{ slug: "demo" }] : undefined;

/** What the preview of a link says, and whether search engines may list the page: only when its owner said so. */
export const generateMetadata = demo
  ? undefined
  : async ({ params }: { params: Promise<{ slug: string }> }): Promise<Metadata> => {
      const head = await publicPageHead((await params).slug);
      return {
        ...(head?.name && { title: head.name }),
        ...(head?.listed && { robots: { index: true, follow: true } }),
      };
    };

/** A page somebody put on the web (ADR-0270). */
export default function Page() {
  return <VisitedPage />;
}
