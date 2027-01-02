import {
  IconApi,
  IconApps,
  IconBrain,
  IconBrandGithub,
  IconBulb,
  IconCalculator,
  IconCalendar,
  IconCheck,
  IconChecks,
  IconCode,
  IconCoin,
  IconDatabase,
  IconDeviceDesktop,
  IconFile,
  IconFileText,
  IconHome,
  IconKey,
  IconLayoutDashboard,
  IconListCheck,
  IconListDetails,
  IconMail,
  IconMapPin,
  IconMessage,
  IconPencil,
  IconPhoto,
  IconPhotoSpark,
  IconPuzzle,
  IconRepeat,
  IconScale,
  IconSearch,
  IconShieldQuestion,
  IconSparkles,
  IconTable,
  IconTool,
  IconUser,
  IconUsers,
  IconUsersGroup,
  IconWorld,
  type Icon,
} from "@tabler/icons-react";
import { subjectOf, type Subject } from "@bragnan/client/tools";
import type { ActivityStep } from "@/lib/activityGraph";
import type { PlanIcon } from "@/lib/runSteps";

/** The pictures the assistant chooses from for the steps of its plan. */
export const PLAN_ICONS: Record<PlanIcon, Icon> = {
  search: IconSearch,
  read: IconFileText,
  write: IconPencil,
  think: IconBulb,
  compare: IconScale,
  calculate: IconCalculator,
  calendar: IconCalendar,
  task: IconListCheck,
  mail: IconMail,
  message: IconMessage,
  file: IconFile,
  web: IconWorld,
  code: IconCode,
  person: IconUser,
  place: IconMapPin,
  money: IconCoin,
  image: IconPhoto,
  data: IconDatabase,
  app: IconApps,
  check: IconCheck,
};

/** What an action is about. */
export const SUBJECT_ICONS: Record<Subject, Icon> = {
  general: IconSparkles,
  memory: IconBrain,
  tasks: IconListCheck,
  tables: IconTable,
  pages: IconLayoutDashboard,
  calendar: IconCalendar,
  mail: IconMail,
  files: IconFile,
  web: IconWorld,
  creation: IconPhotoSpark,
  automations: IconRepeat,
  vault: IconKey,
  code: IconCode,
  github: IconBrandGithub,
  computers: IconDeviceDesktop,
  apps: IconApps,
  apis: IconApi,
  workshop: IconTool,
  installed: IconPuzzle,
  helper: IconUsers,
  spaces: IconUsersGroup,
  home: IconHome,
};

/** The colour that goes with each subject: a name of the palette of Mantine. */
const SUBJECT_COLORS: Record<Subject, string> = {
  general: "violet",
  memory: "grape",
  tasks: "teal",
  tables: "green",
  pages: "cyan",
  calendar: "red",
  mail: "blue",
  files: "yellow",
  web: "cyan",
  creation: "pink",
  automations: "orange",
  vault: "yellow",
  code: "indigo",
  github: "gray",
  computers: "blue",
  apps: "lime",
  apis: "green",
  workshop: "orange",
  installed: "indigo",
  helper: "teal",
  spaces: "blue",
  home: "orange",
};

/** What a request does besides its actions. */
const KINDS: Record<string, { icon: Icon; color: string }> = {
  request: { icon: IconUser, color: "blue" },
  interpret: { icon: IconBrain, color: "violet" },
  context: { icon: IconDatabase, color: "grape" },
  plan: { icon: IconListDetails, color: "indigo" },
  approval: { icon: IconShieldQuestion, color: "yellow" },
  delegate: { icon: IconUsers, color: "teal" },
  verify: { icon: IconChecks, color: "green" },
  respond: { icon: IconMessage, color: "violet" },
};

/** The picture of a recorded step and its colour, the same wherever steps are shown. */
export function stepLook(step: Pick<ActivityStep, "kind" | "tool">): { icon: Icon; color: string } {
  const own = KINDS[step.kind];
  if (own) return own;
  const subject = subjectOf({ kind: step.kind, tool: step.tool ?? null });
  return { icon: SUBJECT_ICONS[subject], color: SUBJECT_COLORS[subject] };
}
