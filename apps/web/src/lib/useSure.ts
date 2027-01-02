import { useTranslations } from "next-intl";
import { confirmAction } from "./confirm";

/**
 * What is asked before an action that one click does not undo (AGENTS.md, Confirmations). The words are in the
 * catalogs, `confirms`: the question, what happens then, the button. `true`: something is lost, the button is red.
 */
export const ASKED = {
  answerLink: true,
  apiToken: true,
  appVersion: true,
  appRequests: true,
  appSecret: true,
  skill: true,
  signIn: true,
  browserSite: true,
  download: true,
  fileVersion: false,
  fileLink: true,
  vaultKeys: false,
  importing: true,
  memory: true,
  document: true,
  topic: true,
  correction: true,
  planSignIn: true,
  modelService: true,
  pushDevice: true,
  passkey: true,
  invitationHere: true,
  invitationToMe: true,
  leaving: true,
  member: true,
  invitation: true,
  permission: true,
  session: true,
  signOn: true,
  taskList: true,
  taskLabel: true,
  taskDependency: true,
  taskLink: true,
  taskReminder: true,
  training: true,
  platform: true,
  virtualCard: true,
  secretShare: true,
  purchaseRule: true,
  budget: true,
  price: true,
  kit: false,
  localModel: false,
  sandboxOn: false,
  sandboxOff: true,
  modelsPartOn: false,
  modelsPartOff: true,
  ownAddress: true,
  lateWork: true,
  idleAccess: true,
  publicApp: true,
  healthData: true,
  healthOnline: false,
  leaveCall: false,
  attendedCall: true,
  fileComment: true,
  schedules: false,
  homeLayout: true,
  page: true,
  pageTile: true,
  pageValue: true,
  pageShare: true,
  pageLeave: true,
  publicPage: true,
  domainPages: false,
  serverTerminal: true,
  spaceThread: true,
  spaceAutomation: false,
  deviceUnlock: false,
  deviceOpen: false,
  home: true,
  homeSystem: true,
  homeShare: true,
  homeLeave: true,
} as const satisfies Record<string, boolean>;

/** `sure("memory", {}, () => forget.mutate(id))`: asks, and acts only when the person says yes. */
export function useSure() {
  const t = useTranslations("confirms");
  return async (what: keyof typeof ASKED, values: Record<string, string | number>, act: () => void) => {
    const yes = await confirmAction({
      title: t(`${what}.title`, values),
      message: t(`${what}.what`, values),
      confirmLabel: t(`${what}.do`),
      danger: ASKED[what],
    });
    if (yes) act();
  };
}
