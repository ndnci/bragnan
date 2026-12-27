import { Tooltip } from "@mantine/core";

/**
 * The number of a file among those of a message, from two files on: people write “file 2”, and the assistant is told
 * the same numbers (crates/agent/src/attachments.rs).
 */
export function FileNumber({
  n,
  hint,
  over = false,
}: {
  n: number;
  hint: string;
  /** On a picture. */ over?: boolean;
}) {
  return (
    // Under the file: above it, the hint would hide the very file it is about.
    <Tooltip label={hint} position="bottom" multiline maw={260}>
      <span
        data-file-number={n}
        className={`inline-flex h-[18px] min-w-[18px] shrink-0 cursor-default items-center justify-center rounded-full border border-line px-1 text-[11px] font-semibold leading-none text-ink tabular-nums ${
          over ? "bg-surface/85 backdrop-blur-sm" : "bg-surface"
        }`}
      >
        <span aria-hidden="true">{n}</span>
        <span className="sr-only">{hint}</span>
      </span>
    </Tooltip>
  );
}
