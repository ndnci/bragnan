import { Brand } from "./BrandMark";
import { GuestLanguage } from "./LanguageSelect";

/** Calm, centered frame shared by setup and sign-in screens. */
export function AuthShell({
  title,
  subtitle,
  children,
}: {
  title: string;
  subtitle: string;
  children: React.ReactNode;
}) {
  return (
    <main className="relative isolate grid min-h-dvh place-items-center px-4 py-10">
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 -z-10"
        style={{
          background: "radial-gradient(ellipse at 50% 30%, var(--orb-glow), transparent 50%), var(--sky)",
        }}
      />
      <div className="w-full max-w-[440px] rounded-3xl border border-line bg-surface p-7 shadow-[var(--shadow)] max-sm:p-5">
        <div className="flex items-center justify-between gap-3">
          <Brand />
          <GuestLanguage />
        </div>
        <h1 className="mb-1 mt-6 text-2xl font-medium tracking-[-0.8px]">{title}</h1>
        <p className="mb-5 text-sm text-muted">{subtitle}</p>
        {children}
      </div>
    </main>
  );
}
