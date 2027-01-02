/** The words and the drawing of a step: the agent's own for its plan, those of the web for the rest. */
import { useTranslations } from "use-intl";
import type { RunStep } from "@bragnan/client";
import type { PlanIcon, Stage } from "@bragnan/client/stages";
import type { Subject } from "@bragnan/client/tools";
import type { IconName } from "../icons";
import { useToolName } from "../toolName";

const PLAN: Record<PlanIcon, IconName> = {
  search: "search",
  read: "read",
  write: "write",
  think: "think",
  compare: "compare",
  calculate: "calculate",
  calendar: "calendar",
  task: "tasks",
  mail: "mail",
  message: "message",
  file: "file",
  web: "web",
  code: "code",
  person: "person",
  place: "place",
  money: "money",
  image: "photo",
  data: "data",
  app: "apps",
  check: "check",
};

export const SUBJECTS: Record<Subject, IconName> = {
  general: "spark",
  memory: "memory",
  tasks: "tasks",
  tables: "table",
  pages: "pages",
  calendar: "calendar",
  mail: "mail",
  files: "file",
  web: "web",
  creation: "create",
  automations: "repeat",
  vault: "key",
  code: "code",
  github: "github",
  computers: "computer",
  apps: "apps",
  apis: "api",
  workshop: "tool",
  installed: "puzzle",
  helper: "people",
  spaces: "people",
  home: "home",
};

export type PhoneStage<A extends Titled = RunStep> = Stage<A, Subject>;
type Titled = Pick<RunStep, "id" | "kind" | "tool" | "status" | "title">;

export interface StageWords {
  title: string;
  about: string | null;
  icon: IconName;
}

export function useStageWords(): (stage: PhoneStage<Titled>) => StageWords {
  const t = useTranslations("shared.run.stage");
  const checks = useTranslations("shared.selfCheck.stage");
  const subjects = useTranslations("shared.subjects");
  const toolName = useToolName();
  return ({ from }) => {
    switch (from.kind) {
      case "understand":
        return { title: t("understand"), about: t("understandAbout"), icon: "memory" };
      case "answer":
        return { title: t("answer"), about: t("answerAbout"), icon: "message" };
      case "check":
        return { title: checks("title"), about: checks(from.check.state), icon: "checked" };
      case "plan":
        return { title: from.title, about: from.about, icon: from.icon ? PLAN[from.icon] : "spark" };
      case "actions": {
        const { group, steps } = from;
        const names = [...new Set(steps.map((s) => toolName(s.tool, s.title)))];
        return {
          title: group === "helper" ? t("helper") : names.length === 1 ? names[0]! : subjects(group),
          about: names.length > 1 ? names.join(", ") : null,
          icon: SUBJECTS[group],
        };
      }
    }
  };
}
