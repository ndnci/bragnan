import { expect, it } from "vitest";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import contract from "../../../contracts/features.json";
import { wordsOf } from "./features";
import { locales } from "./index";
import { withLimits } from "./limits";

const messages = join(__dirname, "..", "messages");
const file = join(messages, "shared", "mobile.json");
const demoFile = join(messages, "shared", "mobile-demo.json");

type Texts = Record<string, unknown>;

interface Web {
  common: {
    copy: string;
    cancel: string;
    save: string;
    saved: string;
    done: string;
    currencies: { common: string };
    showMore: string;
  };
  apps: { public: Texts };
  tools: { names: Record<string, string>; groups: Record<string, string> };
  run: Texts & {
    approval: Texts;
    question: Texts & { problem: Texts };
    screen: Texts;
    phone: { want: Texts };
    atLimit: Texts;
    stage: Texts;
    say: Texts;
    trap: Texts;
    work: Texts;
  };
  composer: Texts & { attachments: Texts; voice: Texts; recent: Texts };
  commands: Texts;
  usual: Texts;
  guidance: Texts & Record<"wordsAbout" | "example" | "none", { topic: string; space: string }>;
  requestLimits: Texts;
  private: { send: Texts };
  proposals: Texts;
  options: Texts;
  modelChoice: Texts & { workspace: Texts; admin: Texts };
  people: Texts;
  modelTrouble: Texts;
  voice: Texts & { modes: Texts };
  computers: Texts & { state: Texts };
  presence: Texts & { state: Record<string, string>; speech: { approvals: string } };
  hologram: { label: string };
  cards: Texts;
  answer: Texts & { copy: Texts; app: Texts };
  activity: Texts & { sources: Texts };
  wake: Texts & { state: Texts };
  demo: Texts;
  errors: { demo: string; fields: Record<string, string> };
  memberBackups: Texts;
  blocks: Texts;
  waysOut: Texts;
  work: { use: Texts };
  serverTerminal: Texts;
  healthData: Texts & { days: Texts };
  files: Texts & { linked: Texts; comments: Texts; explorer: Texts; choose: Texts };
  menu: { items: { tables: { label: string }; home: { label: string }; spaces: { label: string } } };
  homes: Texts;
  spaces: Texts;
  automations: Texts;
  lanes: { moveOne: string };
  pages: Texts & { tile: Texts; ask: Texts; pin: Texts };
  tips: { pages: Texts; goal: Record<string, string>; spaces: Texts; guidance: { space: string } };
  workspaces: { symbols: Texts; personal: string };
  copies: Texts & { waits: Texts; reasons: Texts; steps: Texts };
  tables: Texts & { phone: Texts; looks: Texts; empty: string; none: { about: string } };
  corrections: { proposals: Texts };
  inbox: Texts & { kinds: Texts; subjects: Texts & { delivery: Texts }; reminders: Texts };
  drives: { more: string };
  tasks: Texts & { alone: { states: Texts } };
  memory: { statuses: Texts; people: { turns: string } };
  goals: Texts;
  brief: Texts;
  settings: {
    timezone: string;
    accent: Texts;
    deviceZone: Texts;
    tabs: { permissions: string; notifications: string; import: string; offered: string };
    layout: Texts & { phone: Texts; sphere: { label: string }; preview: { label: string }; make: Texts };
  };
  offered: Texts;
  features: Texts & { groups: Texts };
  thinking: Texts;
  urgent: Texts;
  advice: Texts;
  selfCheck: Texts;
  asGoal: Texts;
  acceptAll: Texts;
  fast: Texts;
  marks: Texts;
  dislike: Texts;
  together: Texts;
  thread: Texts;
  message: Texts;
  interpreter: Texts;
  confirms: {
    page: Texts;
    pageTile: Texts;
    importing: Texts;
    healthData: { title: string; do: string };
    homeLayout: Texts;
    fileComment: Texts;
    schedules: Texts;
    serverTerminal: Texts;
    spaceThread: Texts;
    leaving: Texts;
    member: Texts;
    invitation: Texts;
    invitationHere: Texts;
    invitationToMe: Texts;
    spaceAutomation: Texts;
  };
  agentImports: Texts &
    Record<"preview" | "folder" | "report" | "digest" | "steps", Texts> & { report: { left: Texts } };
  guide: Record<"next" | "back" | "done" | "leave" | "progress", string> & {
    tour: Record<"sphere" | "inbox" | "composer", { title: string; body: string }>;
  };
}

/** These keys of a part of the catalog. */
const only = (texts: Texts, keys: string) => Object.fromEntries(keys.split(" ").map((k) => [k, texts[k]]));

/** The text at a path from the root of a catalog. */
const at = (texts: unknown, path: string) =>
  path.split(".").reduce<unknown>((o, key) => (o as Texts | undefined)?.[key], texts);

/**
 * The texts of the web app that the phone app says too: the names of the tools and of their subjects,
 * why an action asks, what the sphere is doing, the steps of a request, everything a message can be sent
 * with, what it proposes to decide once, the check of an answer and what is not liked in one, how an answer is read and copied, an app made of an answer, the
 * person's own backups, and the steps of the guide that are the same.
 * Their catalogs are too big for a phone, and a second translation could say something else.
 */
function shared() {
  return Object.fromEntries(
    locales.map((locale) => {
      const web = JSON.parse(readFileSync(join(messages, `${locale}.json`), "utf8")) as Web;
      const { next, back, done, leave, progress, tour } = web.guide;
      return [
        locale,
        withLimits(
          {
            tools: web.tools.names,
            subjects: web.tools.groups,
            approval: only(
              web.run.approval,
              "title titleSeveral approve deny oneByOne together risk everyTime from everyRun everyRunAbout everyAutomation everyAutomationAbout longer outsideContent unknownAddress why named fields inWords inWordsAbout",
            ),
            question: web.run.question,
            screen: only(web.run.screen, "elsewhere openElsewhere"),
            presence: {
              ...only(web.presence, "greeting start startAsk fromAnother"),
              state: web.presence.state,
              approvals: web.presence.speech.approvals,
            },
            hologram: web.hologram.label,
            tasks: {
              ...only(
                web.tasks,
                "place places search showDone noResults empty overdue priorities blocked blockedInfo subtasksDone byAgent hasReminder assignedToAgent",
              ),
              states: web.tasks.alone.states,
            },
            inbox: {
              ...only(web.inbox, "delete openRequest"),
              ...only(web.inbox.subjects, "markRead alert themes"),
              hour: web.inbox.subjects.delivery.hour,
              reminders: only(web.inbox.reminders, "coming none delete deleteNamed deleteConfirm repeats"),
            },
            files: {
              waysOf: web.drives.more,
              ...only(
                web.files,
                "search noMatch emptyFavorites emptyTrash byAgent deletedOn newFolder folderName create favoriteNamed unfavoriteNamed trashNamed trashed restoreNamed views scan scanInfo path",
              ),
              explorer: only(
                web.files.explorer,
                "moveTo copyTo moveTitle copyTitle moveHere copyHere moved copied notCopied noRecent taken holds up space unfit",
              ),
              choose: {
                ...only(web.files.choose, "title do first clear remove full gone yours"),
                personal: web.workspaces.personal,
              },
            },
            memory: web.memory.statuses,
            habits: {
              ...web.corrections.proposals,
              kinds: web.inbox.kinds,
              places: only(web.settings.tabs, "permissions notifications"),
            },
            reading: {
              ...only(web.cards, "first previous next last noPrevious noNext position"),
              ...only(web.answer.copy, "text asked picture save more copied failed"),
              copy: web.common.copy,
              none: web.answer.none,
              full: web.answer.fullScreen,
            },
            sources: only(web.activity.sources, "title opened all"),
            thread: only(web.thread, "reading notRead again"),
            message: web.message,
            interpreter: web.interpreter,
            layout: {
              ...only(web.settings.layout, "label current choose change looks"),
              ...only(web.settings.layout.phone, "names hints sameAs follow"),
              sphere: web.settings.layout.sphere.label,
              preview: web.settings.layout.preview.label,
              make: only(
                web.settings.layout.make,
                "title titleChange about yours ownHint ofAdministrators change copy delete name namePlaceholder groups settings values wholeInThread moments same useIt unchanged nameFirst save saveInfo sample",
              ),
              sure: web.confirms.homeLayout,
            },
            accent: web.settings.accent,
            zone: {
              label: web.settings.timezone,
              ...only(web.settings.deviceZone, "ask use keep here same take"),
              sure: web.confirms.schedules,
            },
            steered: web.run.steered,
            saidInstead: web.run.saidInstead,
            makeApp: {
              ...only(web.answer.app, "title intro keeps keys private name nameHint make"),
              gone: web.errors.fields.api_gone,
            },
            demo: { ...only(web.demo, "notice tryAsking"), refused: web.errors.demo },
            run: {
              ...only(
                web.run,
                "fileNumber pause resume resumeNow paused pauseRequested givesWay givesWayUnnamed waitsFor waitsForUnnamed stopping thinking success goOn goOnLabel",
              ),
              ...only(web.run.say, "queued held doing answering concluding done"),
              trap: web.run.trap,
              work: { ...web.run.work, seconds: web.activity.seconds },
              stage: only(web.run.stage, "label understand understandAbout answer answerAbout helper state"),
            },
            atLimit: only(web.run.atLimit, "why more change conclude hint hintOwn hintCost wentOn"),
            composer: {
              ...only(
                web.composer,
                "attach more remove stopping steer steerPlaceholder instead insteadPlaceholder uploading stopReading tooLong model modelOffInstance modelOffHere modelLoading research researchHint researchOff budget sendMore sendApart",
              ),
              attachments: only(
                web.composer.attachments,
                "list numberHint viewNamed remove removeTitle removeBody insert insertNamed insertTooLong pastedText see characters cut tooMany",
              ),
              recent: only(web.composer.recent, "open title search empty noMatch error topic"),
              voice: only(
                web.composer.voice,
                "label starting transcribing finish cancel elapsed nothing waits keptDevice leave leaveWords",
              ),
            },
            guidance: {
              ...only(
                web.guidance,
                "title editWho words tooLong model modelUsual modelOff files tools toolsAbout save chipOn chipOff facts write edit",
              ),
              wordsAbout: web.guidance.wordsAbout.topic,
              example: web.guidance.example.topic,
              wordsAboutSpace: web.guidance.wordsAbout.space,
              exampleSpace: web.guidance.example.space,
              noneSpace: web.guidance.none.space,
              spaceInfo: web.tips.guidance.space,
            },
            usual: only(
              web.usual,
              "keep keepHint keepResearchHint keepAcceptHint keepNone keepNoneHint kept",
            ),
            commands: only(web.commands, "label new topic plain budget model attach stop help"),
            privately: web.private.send,
            limits: only(
              web.requestLimits,
              "title help amount amountIn amountHelp noBudget invalidAmount time timeHelp noTime save chip",
            ),
            features: {
              ...only(
                web.offered,
                "title intro on off hidden asked askedOff hide show ask askInfo askOff askOffInfo why whyOff whyHelp send sent sentOff turnOn turnOnInfo",
              ),
              tab: web.settings.tabs.offered,
              ...only(web.features, "search none groups"),
              names: Object.fromEntries(
                contract.features.map(({ id }) => {
                  const { name, about } = wordsOf(id);
                  return [id, { name: at(web, name), about: at(web, about) }];
                }),
              ),
            },
            thinking: web.thinking,
            urgent: only(web.urgent, "title hint remove mark unmark"),
            advice: only(web.advice, "title think compare research check automate goal urgent"),
            selfCheck: web.selfCheck,
            // Under an answer that was a turn of a goal: the list of them is on the web.
            goals: {
              ...only(web.goals, "one turn last states why pause resume more stop stopConfirm"),
              lastInfo: web.tips.goal.last,
              resumeInfo: web.tips.goal.resume,
              moreInfo: web.tips.goal.more,
              cancel: web.common.cancel,
            },
            acceptAll: only(web.acceptAll, "title hint chip about remove offAbout shared still conversation"),
            fast: web.fast,
            marks: web.marks,
            asGoal: {
              ...web.asGoal,
              refused: only(
                web.errors.fields,
                "goal_under_way goals_full goal_private goal_in_a_space contains_secret",
              ),
            },
            dislike: only(
              web.dislike,
              "label title intro reason words wordsHint redo redoChecked redoCheckedAbout said aboutAnswer again",
            ),
            together: only(web.together, "handedBy handedByUnnamed"),
            blocks: only(web.blocks, "kinds buttons wait waited raise room noRoom ask"),
            proposals: { ...web.proposals, ...only(web.options, "password passwordWhy signInAgain") },
            models: only(
              web.modelChoice,
              "title intro introFailover none currentInfo pickFirst forNext forAll useSettings chip readsPictures textOnly ends ended",
            ),
            modelTrouble: { ...web.modelTrouble, choose: web.run.chooseModel },
            wake: {
              ...only(
                web.wake,
                "title intro quoted choose another forget forgetConfirm onDevice privacy notAllowed settings pause resume tryAgain sensitivity setup",
              ),
              state: only(web.wake.state, "starting watching resting paused trouble"),
            },
            voice: {
              ...only(web.voice, "conversation conversationHint conversationNeeds provider"),
              ...only(web.voice.modes, "localHint providerHint providerMissing"),
              listen: only(web.voice.listen as Texts, "title instance now"),
              speak: only(web.voice.speak as Texts, "title hints"),
            },
            phoneWant: web.run.phone.want,
            computers: {
              ...only(
                web.computers,
                "title unnamed nothingAllowed allows allowsAgents allowsScreen allowsHands allowsSites chosenThere disconnect disconnectAsk",
              ),
              state: only(web.computers.state, "there paused away"),
            },
            imports: {
              tab: web.settings.tabs.import,
              ...only(
                web.agentImports,
                "title intro sources choose uploading reading history platforms providers status cards check undo look better",
              ),
              preview: only(
                web.agentImports.preview,
                "title intro choose all none nothing secrets secretsIntro asProvider kept run cancel programs programsIntro programOff",
              ),
              folder: {
                ...only(web.agentImports.folder, "label hint usual"),
              },
              cancelling: web.confirms.importing,
              report: only(web.agentImports.report, "title failed paused byHand left filesKnown programs"),
              digest: only(
                web.agentImports.digest,
                "choose chooseIntro documents files conversations none recent all nothing estimate title progress count status",
              ),
              steps: only(
                web.agentImports.steps,
                "title titleFailed names checkHint nothing of stoppedHere closable failed progress",
              ),
            },
            health: {
              ...only(web.healthData, "title off delete measures workouts"),
              ...only(web.healthData.days, "hours beats minutes"),
              sureTitle: web.confirms.healthData.title,
              sureDo: web.confirms.healthData.do,
            },
            fileNotes: {
              ...only(web.files, "deletedOn gone"),
              linked: only(web.files.linked, "title from fromNone names namesNone missing"),
              comments: only(
                web.files.comments,
                "title empty showSettled hideSettled yours send yourAnswer answer settle reopen settled someone byAssistant edited delete",
              ),
              sureTitle: web.confirms.fileComment.title,
              sureWhat: web.confirms.fileComment.what,
              sureDo: web.confirms.fileComment.do,
            },
            serverTerminal: {
              ...only(
                web.serverTerminal,
                "title intro off no_manager silent rootless allow code codeAbout wrong wait waitLater tooMany open opening trusted goodFor press rules screen close notSent keys ended",
              ),
              files: only(
                web.serverTerminal.files as Texts,
                "send sending where here home apart failed tooLarge no_room no_folder cut",
              ),
              sure: only(web.confirms.serverTerminal, "title what"),
            },
            waysOut: {
              // The empty screen, the notes for administrators and the marks explained by a pointer are the web's.
              ...Object.fromEntries(
                Object.entries(web.waysOut).filter(
                  ([key]) =>
                    !/^(shared.*|empty|others|.*Info|own|vpns|tunnelsInstall|guideOf|editOf|checkOf|again)$/.test(
                      key,
                    ),
                ),
              ),
              fields: only(
                web.errors.fields,
                "required invalid length too_many wireguard_file wireguard_route wireguard_endpoint again",
              ),
            },
            pages: {
              menu: (web.options.units as Record<string, Texts>).feature_pages!.name,
              ...only(
                web.pages,
                "title intro open all new search noneFound full fullPage holds more delete arrange done empty list form starts wish first kinds agenda inbox automations phone files file mail birthdays goals month weather rates countdown timer image spending health bank server terminal share public behind emptySeen settings data history map timeline chart media lines checklist poll buttons album site html groups preview samples when whenNone rework steps habits turns memories news brief space devices written",
              ),
              // What the page of an app on the web says too.
              web: only(
                web.apps.public,
                "put address facts see outdated locked lockedHint password passwordHint newPassword newPasswordHint same needsPassword remove",
              ),
              saved: web.common.saved,
              save: web.common.save,
              tile: web.pages.tile,
              use: only(web.work.use, "processor processors memory disk of"),
              showMore: web.common.showMore,
              nextBrief: only(web.brief, "next pausedHint"),
              ask: only(web.pages.ask, "label"),
              pin: web.pages.pin,
              arrangeInfo: web.tips.pages.arrange,
              turnInfo: {
                done: web.tips.pages.turnDone,
                skip: web.tips.pages.turnSkip,
                swap: web.tips.pages.turnSwap,
                undo: web.tips.pages.turnUndo,
                quiet: web.tips.pages.turnQuiet,
                tell: web.tips.pages.turnTell,
              },
              writtenInfo: {
                again: web.tips.pages.writeAgain,
                why: (web.automations.history as Texts).errors,
                days: web.automations.weekdays,
              },
              measures: only(web.tables.looks, "measureOf"),
              currencies: web.common.currencies.common,
              refused: only(
                web.errors.fields,
                "required invalid length too_many out_of_range value_circle value_unknown value_computed value_needed no_feed",
              ),
              cancel: web.common.cancel,
              age: web.memory.people.turns,
              goal: only(web.goals, "turn states"),
              symbols: web.workspaces.symbols,
              sure: only(
                web.confirms,
                "page pageTile pageShare pageLeave pageValue publicPage deviceUnlock deviceOpen home homeSystem homeShare homeLeave",
              ),
            },
            // The homes people connect (ADR-0309).
            homes: { title: web.menu.items.home.label, ...web.homes },
            // Who is in a shared space, and what is set for everybody there (ADR-0302).
            people: {
              ...only(
                web.people,
                "forMe invitedYou thisInstance accept decline roleOf leave removeWho roles rolesInfo role email createLink linkHelp sent expires revoke sendEmail sendEmailHelp sendInvitation emailSent emailNotSent linkToo inviteTo inviteShort inviteBy byAccount byEmail person personAbout personNone nobodyToFind alreadyInvited toldHere settings membersShort onlyManagers shareLink",
              ),
              done: web.common.done,
              cancel: web.common.cancel,
              models: {
                ...only(web.modelChoice.workspace, "title info edit editWho summary"),
                ...only(web.modelChoice.admin, "mode modes models modelsRequired save"),
              },
              sureLeave: web.confirms.leaving,
              sureRemove: web.confirms.member,
              sureRevoke: web.confirms.invitation,
              sureRevokeHere: web.confirms.invitationHere,
              sureDecline: web.confirms.invitationToMe,
            },
            // The conversations of a shared space (ADR-0271).
            spaces: {
              title: web.menu.items.spaces.label,
              ...only(
                web.spaces,
                "intro unread conversations none empty onlyRead new you older rename delete name nameAbout told state audience automations views",
              ),
              paused: web.automations.paused,
              nextRun: web.automations.nextRun,
              sure: web.confirms.spaceThread,
              surePause: web.confirms.spaceAutomation,
              toldInfo: web.tips.spaces.toldAutomatic,
              briefInfo: web.tips.spaces.inBrief,
              save: web.common.save,
              cancel: web.common.cancel,
            },
            tables: {
              title: web.menu.items.tables.label,
              none: web.tables.none.about,
              noRowYet: web.tables.empty,
              ...only(
                web.tables,
                "rows search yes no gone without untitled addRow noRow missing deleteRow add rowAdded readOnly archivedInfo",
              ),
              moveOne: web.lanes.moveOne,
              ...web.tables.phone,
              looks: {
                ...only(
                  web.tables.looks,
                  "by measure count measureOf chartOf chartOfSplit others shape shapes splitBy noSplit across up period periods nothingToDraw noCard someOnly",
                ),
                lacks: only(web.tables.looks.lacks as Texts, "part numbers"),
              },
            },
            copies: only(
              web.copies,
              "running stuck stopped done progress progressOf starting background waits steps reasons said safe resume ask askRequest openApis stop stopConfirm skipped emptied forget open",
            ),
            guide: {
              next,
              back,
              done,
              leave,
              progress,
              sphereTitle: tour.sphere.title,
              composerTitle: tour.composer.title,
              inboxTitle: tour.inbox.title,
              inbox: tour.inbox.body,
            },
            backups: {
              ...only(
                web.memberBackups,
                "title intro byItself now full empty making failed reasons counts nothing size held restore delete deleteConfirm ask going left",
              ),
              why: only(
                web.errors.fields,
                "incorrect going_back import_under_way request_under_way backup_under_way too_many_backups backup_in_use backup_not_ready damaged_backup backup_too_new",
              ),
            },
          },
          locale,
        ),
      ];
    }),
  );
}

/** What the demo says in each language, loaded by the phone app when somebody opens it (ADR-0129). */
function sharedDemo() {
  return Object.fromEntries(
    locales.map((locale) => {
      const web = JSON.parse(readFileSync(join(messages, `${locale}.json`), "utf8")) as Web;
      return [locale, only(web.demo, "requests plan budget orbits plants offlineReply unknownReply")];
    }),
  );
}

// After a change to one of these texts: pnpm --filter @bragnan/i18n shared:write
it("the phone app has the same texts as the web app", () => {
  for (const [path, now] of [
    [file, shared()],
    [demoFile, sharedDemo()],
  ] as const) {
    if (process.env.WRITE_SHARED) {
      mkdirSync(join(messages, "shared"), { recursive: true });
      writeFileSync(path, `${JSON.stringify(now, null, 2)}\n`);
    }
    expect(JSON.parse(readFileSync(path, "utf8"))).toEqual(now);
  }
});
