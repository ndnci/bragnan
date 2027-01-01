"use client";

import { Button, Textarea } from "@mantine/core";
import { IconSparkles } from "@tabler/icons-react";
import { useState } from "react";
import { useCan } from "@/lib/access";
import { useUi } from "@/lib/store";
import { SubmitButton } from "./Explain";

/** Where something is made by hand, the other way: it is said in one's own words, and the request is ready to be sent. */
export function AskToMake({
  label,
  about,
  example,
  ideas,
  send,
  request,
}: {
  label: string;
  about: string;
  example: string;
  /** Wishes to start from. */
  ideas?: readonly string[];
  send: string;
  /** The whole request for these words. */
  request: (wish: string) => string;
}) {
  const draftRequest = useUi((s) => s.draftRequest);
  const asks = useCan("ask");
  const [wish, setWish] = useState("");
  if (!asks) return null;
  return (
    <form
      className="flex flex-col gap-2 rounded-2xl border border-line bg-surface p-4"
      aria-label={label}
      onSubmit={(e) => {
        e.preventDefault();
        if (wish.trim()) draftRequest(request(wish.trim()));
      }}
    >
      <Textarea
        label={label}
        description={about}
        placeholder={example}
        autosize
        minRows={2}
        maxRows={6}
        maxLength={2000}
        value={wish}
        onChange={(e) => setWish(e.currentTarget.value)}
      />
      <div className="flex flex-wrap items-center gap-2">
        {ideas?.map((idea) => (
          <Button
            key={idea}
            size="compact-sm"
            variant="default"
            radius="xl"
            className="h-auto! min-h-[26px] max-w-full py-1! font-normal!"
            // The label of a button cuts the foot of a letter: these are sentences.
            classNames={{ label: "whitespace-normal text-start leading-snug! overflow-visible!" }}
            onClick={() => setWish(idea)}
          >
            {idea}
          </Button>
        ))}
        <div className="ms-auto">
          <SubmitButton
            variant="light"
            disabled={!wish.trim()}
            leftSection={<IconSparkles size={15} aria-hidden="true" />}
          >
            {send}
          </SubmitButton>
        </div>
      </div>
    </form>
  );
}
