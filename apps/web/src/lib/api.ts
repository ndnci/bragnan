"use client";

import { accentOf } from "@bragnan/client/accents";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { ApiError, createBragnanClient, createPasskey, unwrap, type Schemas } from "@bragnan/sdk";
import {
  keepPreviousData,
  type QueryClient,
  queryOptions,
  useInfiniteQuery,
  useMutation,
  useQueries,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { unsubscribe as unsubscribePush } from "./push";
import { notifications } from "@mantine/notifications";
import { layoutOf, phoneLayoutOf } from "./layouts";
import { HOME } from "./routes";
import { usePhone } from "./screen";
import { forgetDrafts } from "./fileDrafts";
import { forgetOver } from "./runsOver";
import { forgetPositions } from "./scrollMemory";
import { forgetPlaces } from "./threadPlace";
import { CLOSED, useUi } from "./store";
import { useRouter } from "next/navigation";
import { useTranslations } from "next-intl";
import { inboxKeys, keys, providerKeys } from "./queryKeys";
import { appPlace } from "@bragnan/client/answerApp";
import { underWay } from "@bragnan/client/backups";
import { providerName } from "@bragnan/client/providers";
import type { Thinking } from "@bragnan/client/thinking";
import { copies, forgetHere } from "./offline/device";
import { readAgain } from "./readAgain";
import { finished } from "./testDelivery";
import { pollEvery } from "./embeddingModels";
import { pollLocalModels, type LocalModelUse } from "./localModels";
import { modelsFor, thinks } from "./modelUses";
import type { Private } from "./requestLimits";

export { inboxKeys, keys, providerKeys };

/**
 * Same-origin client: the web app is served behind the same origin as the API. Without a connection, what this
 * device kept answers (ADR-0245).
 */
export const api = createBragnanClient({ fetch: (input, init) => copies.fetch(new Request(input, init)) });

const setupQuery = queryOptions({
  queryKey: keys.setup,
  queryFn: () => unwrap(api.GET("/api/v1/setup/status")),
  staleTime: 30_000,
});
export const meQuery = queryOptions({
  queryKey: keys.me,
  queryFn: () => unwrap(api.GET("/api/v1/me")),
  retry: (count, err) => !(err instanceof ApiError && err.status === 401) && count < 2,
});

export const useSetupStatus = () => useQuery(setupQuery);
export const useMe = () => useQuery(meQuery);

/** The colour of the interface, once something on the page has read who is there: it asks nothing itself. */
export function useKnownAccent(): string | undefined {
  const phone = usePhone();
  const me = useQuery({ ...meQuery, enabled: false }).data;
  const setup = useQuery({ ...setupQuery, enabled: false }).data;
  if (me) {
    const { accent, layout, layout_phone: small } = me.user.preferences;
    // The arrangement on screen may have a colour of its own (ADR-0259).
    const wide = layoutOf(layout, me.home_layout, me.layouts);
    const own = (phone ? phoneLayoutOf(small, wide, me.layouts) : wide).made?.colour;
    return accentOf(own === undefined || own === "mine" ? accent : own, me.accent).id;
  }
  // Before signing in: the one of the instance.
  return setup?.accent;
}

export type MeUpdate = {
  first_name?: string;
  last_name?: string;
  locale?: string;
  theme?: string;
  timezone?: string;
  onboarding_done?: boolean;
  preferences?: { timezone_kept?: string };
};

export function useUpdateMe() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: MeUpdate) => unwrap(api.PATCH("/api/v1/me", { body })),
    onSuccess: (me) => qc.setQueryData(keys.me, me),
  });
}

/** Changes the password, or chooses the first one of an account made by the sign-in provider. */
export function useSetPassword() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { current_password?: string; new_password: string }) =>
      unwrap(api.PUT("/api/v1/me/password", { body })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: keys.me });
      void qc.invalidateQueries({ queryKey: keys.sessions });
    },
  });
}

export function useSessions() {
  return useQuery({
    queryKey: keys.sessions,
    queryFn: () => unwrap(api.GET("/api/v1/auth/sessions")),
  });
}

export function useRevokeSession() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/auth/sessions/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: keys.sessions }),
  });
}

export function useLogout() {
  const qc = useQueryClient();
  const router = useRouter();
  return useMutation({
    mutationFn: async () => {
      // This browser must not keep receiving the signed-out person's notifications.
      const endpoint = await unsubscribePush().catch(() => null);
      if (endpoint)
        await unwrap(api.POST("/api/v1/notifications/devices/forget", { body: { endpoint } })).catch(
          () => undefined,
        );
      return unwrap(api.POST("/api/v1/auth/logout"));
    },
    onSettled: () => {
      qc.clear();
      notifications.clean();
      forgetPositions();
      forgetOver();
      forgetPlaces();
      forgetDrafts();
      void forgetHere();
      // The next person to sign in starts from a closed screen, not the previous one's panel: its
      // address goes too, or it would be where signing in leads.
      useUi.getState().go(HOME, { replace: true });
      useUi.setState({ ...CLOSED, menuOpen: false });
      // Here rather than in the caller: closing the panel unmounts the button that started it.
      router.replace("/login");
    },
  });
}

// ── Model providers ──────────────────────────────────────────────────────────

export function useProviderCatalog() {
  return useQuery({
    queryKey: providerKeys.catalog,
    queryFn: () => unwrap(api.GET("/api/v1/providers/catalog")),
    staleTime: 5 * 60_000,
  });
}

export function useProviders() {
  return useQuery({ queryKey: providerKeys.list, queryFn: () => unwrap(api.GET("/api/v1/providers")) });
}

/** Names a provider with its kind, for every place that lists providers. */
export function useProviderName() {
  const catalog = useProviderCatalog();
  const t = useTranslations("settings.localModels");
  return (p: { label: string; kind: string }) => providerName(p, catalog.data, t("provider"));
}

export type NewProvider = {
  kind: string;
  label?: string;
  api_key?: string;
  base_url?: string;
  shared?: boolean;
  allow_private?: boolean;
  /** Save without reaching it first (a server of one's own only): it may be switched off. */
  skip_test?: boolean;
  names_app?: boolean;
};

/** Connecting, changing or removing a provider may also change what creates images and sounds. */
async function providersChanged(qc: QueryClient) {
  await Promise.all([
    qc.invalidateQueries({ queryKey: providerKeys.list }),
    qc.invalidateQueries({ queryKey: billingKeys.uses }),
  ]);
}

export function useCreateProvider() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: NewProvider) => unwrap(api.POST("/api/v1/providers", { body })),
    onSuccess: () => providersChanged(qc),
  });
}

export type ProviderPatch = {
  label?: string;
  api_key?: string;
  default_model?: string | null;
  enabled?: boolean;
  is_default?: boolean;
  shared?: boolean;
  mask_personal?: boolean;
  names_app?: boolean;
};

/** Who else uses a provider, as counts, and why it must stay shared if so (administrators only). */
export function useProviderSharing(id: string, enabled: boolean) {
  return useQuery({
    queryKey: providerKeys.sharing(id),
    queryFn: () => unwrap(api.GET("/api/v1/providers/{id}/sharing", { params: { path: { id } } })),
    // Other people's choices change without this page knowing.
    staleTime: 0,
    enabled,
  });
}

export function useUpdateProvider() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, body }: { id: string; body: ProviderPatch }) =>
      unwrap(api.PATCH("/api/v1/providers/{id}", { params: { path: { id } }, body })),
    onSuccess: () => providersChanged(qc),
  });
}

/** What a service says is left. Asked when its card is shown, and again a minute later at the earliest. */
export function useProviderLeft(id: string) {
  return useQuery({
    queryKey: [...providerKeys.list, id, "left"],
    queryFn: () => unwrap(api.GET("/api/v1/providers/{id}/left", { params: { path: { id } } })),
    staleTime: 60_000,
    retry: false,
  });
}

/** The order of one's own providers, or of those lent to everyone. */
export function useOrderProviders() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (ids: string[]) => unwrap(api.PUT("/api/v1/providers/order", { body: { ids } })),
    onSettled: () => providersChanged(qc),
  });
}

export function useDeleteProvider() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/providers/{id}", { params: { path: { id } } })),
    onSuccess: () => providersChanged(qc),
  });
}

/** The voices a provider reads with; none when it has no list of them. */
export function useProviderVoices(id: string | null) {
  return useQuery({
    queryKey: ["providers", id, "voices"],
    enabled: id !== null,
    retry: false,
    staleTime: 10 * 60_000,
    queryFn: () => unwrap(api.GET("/api/v1/providers/{id}/voices", { params: { path: { id: id! } } })),
  });
}

export function useRefreshModels() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/providers/{id}/models", { params: { path: { id } } })),
    onSuccess: () => providersChanged(qc),
  });
}

/** Subscriptions you already pay for (ChatGPT plan, OpenRouter): what can be used here (ADR-0070). */
export function useSubscriptions(enabled = true) {
  return useQuery({
    queryKey: providerKeys.subscriptions,
    queryFn: () => unwrap(api.GET("/api/v1/providers/subscriptions")),
    enabled,
  });
}

/** Starts "Continue with ChatGPT": the URL of OpenAI's sign-in page. */
export function useStartChatgptSignIn() {
  return useMutation({
    mutationFn: (accountId: string | null) =>
      unwrap(api.POST("/api/v1/providers/chatgpt/sign-in", { body: { account_id: accountId } })),
  });
}

/** Starts connecting OpenRouter: where to send the person, and how the code comes back. */
export function useStartOpenRouter() {
  return useMutation({
    mutationFn: (body: { label?: string; shared?: boolean }) =>
      unwrap(api.POST("/api/v1/providers/openrouter/connect", { body: { shared: false, ...body } })),
  });
}

/** Finishes connecting OpenRouter with the code its page showed. */
export function useFinishOpenRouter() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { state: string; code: string }) =>
      unwrap(api.POST("/api/v1/providers/openrouter/finish", { body })),
    onSuccess: () => providersChanged(qc),
  });
}

/**
 * Whether a request can be sent: an enabled provider with a model that answers, or the offline model that the
 * server provides in test/demo mode (listed in the catalog only in those modes).
 */
export function useAgentReady() {
  const providers = useProviders();
  const catalog = useProviderCatalog();
  const usable = (providers.data ?? []).some(
    (p) =>
      p.enabled && thinks(catalog.data?.find((c) => c.kind === p.kind)) && modelsFor(p, "chat").length > 0,
  );
  const offline = (catalog.data ?? []).some((c) => c.kind === "fake");
  return { ready: usable || offline, loading: providers.isLoading || catalog.isLoading };
}

// ── Runs ─────────────────────────────────────────────────────────────────────

export function useStartRun() {
  return useMutation({
    mutationFn: (body: {
      text: string;
      new_topic?: boolean;
      near_context_id?: string;
      conversation_id?: string;
      /** The topic to go on with; without it the agent files the message itself. */
      context_id?: string;
      attachments?: string[];
      /** A model chosen for this message only (ADR-0076). */
      model?: { provider_id: string; model: string };
      /** The space open in the app, whose setting says whether a model may be chosen. */
      workspace_id?: string;
      /** Deep research from the start (ADR-0098). */
      research?: boolean;
      /** How much it thinks before it answers (ADR-0170). */
      thinking?: Thinking;
      /** The person's other requests let it go first (ADR-0172). */
      urgent?: boolean;
      /** It checks its answer before it gives it (ADR-0237). */
      check?: boolean;
      /** What is done in its conversation is accepted beforehand, or not any more (ADR-0283). */
      accept_all?: boolean;
      fast?: boolean;
      /** It is a goal: other turns follow by themselves until it is reached (ADR-0193). */
      goal?: boolean;
      /** What this request may spend, in micro-units of the instance's currency. */
      budget_micros?: number;
      /** The minutes it may work. */
      time_limit_min?: number;
      /** A private request, in a conversation of its own (ADR-0118). */
      private?: Private;
      /** A conversation of a shared space, which all its members read (ADR-0271); `shared`: a new one of `workspace_id`. */
      thread_id?: string;
      shared?: boolean;
      /** The first conversation: the assistant gets to know the person. */
      introduction?: boolean;
      /** The request whose message this one asks again in other words (ADR-0199). */
      edits?: string;
      // The agent may show where things are, over these screens (`show_in_app`).
    }) => unwrap(api.POST("/api/v1/runs", { body: { ...body, shows_guides: true } })),
  });
}

const privateKey = ["runs", "private"] as const;

/** The private conversations that are still there, and how long they stay (ADR-0118). */
export function usePrivateRequests(enabled = true) {
  return useQuery({
    queryKey: privateKey,
    enabled,
    staleTime: 0,
    queryFn: () => unwrap(api.GET("/api/v1/private-requests")),
  });
}

/** Deletes a private conversation now, or all of them without an id. */
export function useDeletePrivate() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string | null) =>
      id === null
        ? unwrap(api.DELETE("/api/v1/private-requests"))
        : unwrap(
            api.DELETE("/api/v1/private-requests/{conversation_id}", {
              params: { path: { conversation_id: id } },
            }),
          ),
    onSuccess: () => {
      // Nothing of them stays on this page either.
      forgetOver();
      return qc.invalidateQueries({ queryKey: ["runs"] });
    },
  });
}

export type RecentRequest = Schemas["RecentRequest"];

/** The person's latest requests, for the composer's history (refreshed when it opens). */
export function useRecentRequests(q: string, enabled: boolean) {
  return useQuery({
    queryKey: ["runs", "recent", q],
    enabled,
    staleTime: 0,
    queryFn: () =>
      unwrap(api.GET("/api/v1/runs/recent", { params: { query: { q: q || undefined, limit: 20 } } })),
  });
}

/** A request and what was asked, to show one opened by its address. */
export const requestQuery = (id: string) => ({
  queryKey: ["runs", "request", id],
  retry: false,
  staleTime: Infinity,
  queryFn: () => unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id } } })),
});

export function useRequest(id: string | undefined) {
  return useQuery({ ...requestQuery(id ?? ""), enabled: !!id });
}

/** A list of requests cuts the longest questions there. */
const QUESTION_CUT = 300;

/** Whether a list may have kept only the start of what was asked. */
export const isCut = (question: string) => [...question].length >= QUESTION_CUT;

/** What was asked, whole: a request opened from a list only came with the start of it. */
export function useWholeQuestion(id: string, question: string, needed: boolean): string {
  return useRequest(needed && isCut(question) ? id : undefined).data?.question ?? question;
}

/** The same, to copy it: read at once, and only when it is cut. */
export async function wholeQuestion(id: string, question: string): Promise<string> {
  if (!isCut(question)) return question;
  const whole = await unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id } } }));
  return whole.question ?? question;
}

/** Moves an exchange to another topic, or to a new one (corrects an automatic attachment). */
export function useMoveRunToTopic() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, ...body }: { id: string; context_id?: string; title?: string }) =>
      unwrap(api.POST("/api/v1/runs/{id}/topic", { params: { path: { id } }, body })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: memoryKeys.all });
      for (const list of ["recent", "board", "topic", "topics"])
        void qc.invalidateQueries({ queryKey: ["runs", list] });
    },
  });
}

export function useCancelRun() {
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/runs/{id}/cancel", { params: { path: { id } } })),
  });
}

export function usePauseRun() {
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/runs/{id}/pause", { params: { path: { id } } })),
  });
}

export function useResumeRun() {
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/runs/{id}/resume", { params: { path: { id } } })),
  });
}

/** Marks a request in progress as urgent, or not any more (ADR-0172). */
export function useSetUrgent() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, urgent }: { id: string; urgent: boolean }) =>
      unwrap(api.PUT("/api/v1/runs/{id}/urgent", { params: { path: { id } }, body: { urgent } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["runs"] }),
  });
}

/** Accepts beforehand what is done in the conversation of a request, or not any more (ADR-0283). What waited there may go on. */
export function useSetAcceptAll() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, accept_all }: { id: string; accept_all: boolean }) =>
      unwrap(api.PUT("/api/v1/runs/{id}/accept-all", { params: { path: { id } }, body: { accept_all } })),
    onSuccess: (run) => {
      const { queryKey } = requestQuery(run.id);
      qc.setQueryData<typeof run>(queryKey, (was) => was && { ...was, accept_all: run.accept_all });
      return Promise.all([
        qc.invalidateQueries({ queryKey: ["runs"] }),
        qc.invalidateQueries({ queryKey: inboxKeys.all }),
      ]);
    },
  });
}

/** Takes up again a request that failed, with what it had already found: its conversation has it once. */
export function useRetryRun() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, ...body }: { id: string } & Schemas["RetryRequest"]) =>
      unwrap(api.POST("/api/v1/runs/{id}/retry", { params: { path: { id } }, body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["runs"] }),
  });
}

/** A request as the server has it now: what it spent, and what it was given (ADR-0098). */
export function useRunLimits(id: string, live: boolean, enabled = true) {
  return useQuery({
    enabled,
    queryKey: ["runs", "limits", id],
    staleTime: 0,
    refetchInterval: live ? 15_000 : false,
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}", { params: { path: { id } } })),
  });
}

export type LimitsChange = {
  /** Null takes the request's own budget away. */
  budget_micros?: number | null;
  time_limit_min?: number | null;
  research?: boolean;
  /** A quick answer from now on (ADR-0286), or not any more. */
  fast?: boolean;
  /** The instance's limits once again, for a request that waits at one. */
  more?: boolean;
};

/** Changes what a request may spend, how long it may work, or its deep research. */
export function useSetRunLimits() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, change }: { id: string; change: LimitsChange }) =>
      unwrap(api.PATCH("/api/v1/runs/{id}/limits", { params: { path: { id } }, body: change })),
    onSuccess: (run, { id }) => {
      const { queryKey } = requestQuery(id);
      qc.setQueryData<typeof run>(
        queryKey,
        (was) => was && { ...was, fast: run.fast, research: run.research },
      );
      return qc.invalidateQueries({ queryKey: ["runs", "limits", id] });
    },
  });
}

/** The person asks for what the request found so far: it writes its conclusion. */
export function useConcludeRun() {
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/runs/{id}/conclude", { params: { path: { id } } })),
  });
}

export function useSteerRun() {
  return useMutation({
    mutationFn: ({ id, text }: { id: string; text: string }) =>
      unwrap(api.POST("/api/v1/runs/{id}/steer", { params: { path: { id } }, body: { text } })),
  });
}

// ── Activity (W-007) ─────────────────────────────────────────────────────────

export type ActivityFilter = Schemas["ActivityFilter"];

export const activityKeys = {
  all: ["activity"] as const,
  runs: (filter: ActivityFilter | null, q: string) => ["activity", "runs", filter, q] as const,
  graph: (id: string) => ["activity", "graph", id] as const,
};

const ACTIVITY_PAGE = 40;
const liveStatuses = new Set(["queued", "running", "waiting_user", "paused"]);

/** The person's runs, newest first, a page at a time; refreshed while one is still going. */
export function useActivityRuns(filter: ActivityFilter | null, q: string) {
  return useInfiniteQuery({
    queryKey: activityKeys.runs(filter, q),
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/v1/activity/runs", {
          params: {
            query: {
              filter: filter ?? undefined,
              q: q || undefined,
              before: pageParam,
              limit: ACTIVITY_PAGE,
            },
          },
        }),
      ),
    getNextPageParam: (last) => (last.length === ACTIVITY_PAGE ? last.at(-1)?.id : undefined),
    refetchInterval: (query) =>
      query.state.data?.pages.some((p) => p.some((r) => liveStatuses.has(r.status))) ? 4000 : false,
  });
}

export function useActivityGraph(id: string | null) {
  return useQuery({
    queryKey: activityKeys.graph(id ?? ""),
    enabled: id !== null,
    queryFn: () => unwrap(api.GET("/api/v1/activity/runs/{id}", { params: { path: { id: id ?? "" } } })),
    // Helpers report on their own streams: poll gently as well while the run is going.
    refetchInterval: (query) =>
      query.state.data && liveStatuses.has(query.state.data.run.status) ? 5000 : false,
  });
}

/** The helpers of a request (ADR-0123): what each does, and what they used together. */
export type RequestHelper = Schemas["RequestHelper"];
export type RequestHelpers = Schemas["RequestHelpers"];
export type HelperState = Schemas["HelperState"];
export interface HelpersAsked {
  state?: HelperState | null;
  q?: string;
  sort?: string;
  offset?: number;
  limit?: number;
}

/** Read again while the request works (`busy`): its helpers do not report on its stream. */
export function useHelpers(id: string, { state, q, sort, offset, limit }: HelpersAsked, busy: boolean) {
  return useQuery({
    queryKey: ["runs", "helpers", id, state ?? null, q ?? "", sort ?? "", offset ?? 0, limit ?? 0],
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/runs/{id}/helpers", {
          params: {
            path: { id },
            query: { state: state ?? undefined, q: q || undefined, sort, offset, limit },
          },
        }),
      ),
    placeholderData: (before, query) => (query?.queryKey[2] === id ? before : undefined),
    refetchInterval: busy ? 2000 : false,
  });
}

// ── Vault (W-009) ─────────────────────────────────────────────────────────────

export type VaultItem = Schemas["VaultItem"];
export type VaultKind = "login" | "api_key" | "note" | "totp" | "card";

export const vaultKeys = {
  all: ["vault"] as const,
  list: (q: object) => ["vault", "list", q] as const,
  item: (id: string) => ["vault", "item", id] as const,
};

export function useVaultItems(q: { kind?: string; q?: string; tag?: string }) {
  return useQuery({
    queryKey: vaultKeys.list(q),
    queryFn: () => unwrap(api.GET("/api/v1/vault/items", { params: { query: q } })),
  });
}

export function useVaultItem(id: string | null) {
  return useQuery({
    queryKey: vaultKeys.item(id ?? ""),
    enabled: id !== null,
    queryFn: () => unwrap(api.GET("/api/v1/vault/items/{id}", { params: { path: { id: id ?? "" } } })),
  });
}

function useVaultMutation<TVars, TOut>(fn: (v: TVars) => Promise<TOut>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    // Not awaited: the caller's own success handler runs at once.
    onSuccess: () => void qc.invalidateQueries({ queryKey: vaultKeys.all }),
  });
}

export function useCreateVaultItem() {
  return useVaultMutation((body: Schemas["CreateVaultItem"]) =>
    unwrap(api.POST("/api/v1/vault/items", { body })),
  );
}

export function useUpdateVaultItem() {
  return useVaultMutation(({ id, body }: { id: string; body: Schemas["UpdateVaultItem"] }) =>
    unwrap(api.PATCH("/api/v1/vault/items/{id}", { params: { path: { id } }, body })),
  );
}

export function useDeleteVaultItem() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/vault/items/{id}", { params: { path: { id } } })),
    onSuccess: (_, id) => {
      // The item is gone: drop it rather than refetch a 404.
      qc.removeQueries({ queryKey: vaultKeys.item(id) });
      void qc.invalidateQueries({ queryKey: ["vault", "list"] });
    },
  });
}

export function useShareVaultItem() {
  return useVaultMutation(({ id, user_id }: { id: string; user_id: string }) =>
    unwrap(api.POST("/api/v1/vault/items/{id}/shares", { params: { path: { id } }, body: { user_id } })),
  );
}

export function useUnshareVaultItem() {
  return useVaultMutation(({ id, user_id }: { id: string; user_id: string }) =>
    unwrap(api.DELETE("/api/v1/vault/items/{id}/shares/{user_id}", { params: { path: { id, user_id } } })),
  );
}

/** Decrypts an item (audited). Refreshes the item so its history shows the access. */
export function useRevealVaultItem() {
  return useVaultMutation(({ id, purpose }: { id: string; purpose: "reveal" | "copy" }) =>
    unwrap(api.POST("/api/v1/vault/items/{id}/reveal", { params: { path: { id } }, body: { purpose } })),
  );
}

export function useVaultCode() {
  return useVaultMutation((id: string) =>
    unwrap(api.POST("/api/v1/vault/items/{id}/code", { params: { path: { id } } })),
  );
}

export type VaultImportPreview = Schemas["VaultImportPreview"];
export type VaultImportItem = Schemas["VaultImportItem"];
export type VaultExportFormat = Schemas["VaultExportRequest"]["format"];

/** Reads an export file in the vault's format list and lists what it holds; nothing is saved. */
export function usePreviewVaultImport() {
  return useMutation({
    mutationFn: (body: Schemas["VaultImportFile"]) =>
      unwrap(api.POST("/api/v1/vault/import/preview", { body })),
  });
}

export function useImportVault() {
  return useVaultMutation((body: Schemas["VaultImportRequest"]) =>
    unwrap(api.POST("/api/v1/vault/import", { body })),
  );
}

/** Private-network addresses the administrator allows live imports to read. */
export function useVaultLiveSources() {
  return useQuery({
    queryKey: ["vault", "live-sources"],
    queryFn: () => unwrap(api.GET("/api/v1/vault/import/live")),
    staleTime: 5 * 60_000,
  });
}

/** Reads a running password manager (1Password Connect, `bw serve`) and lists what it holds. */
export function usePreviewVaultLiveImport() {
  return useMutation({
    mutationFn: (body: Schemas["VaultLiveSource"]) =>
      unwrap(api.POST("/api/v1/vault/import/live/preview", { body })),
  });
}

export function useImportVaultLive() {
  return useVaultMutation((body: Schemas["VaultLiveImportRequest"]) =>
    unwrap(api.POST("/api/v1/vault/import/live", { body })),
  );
}

// ── Purchase rules and purchases (ADR-0054) ─────────────────────────────────

export type PurchaseRule = Schemas["PurchaseRule"];
export type PurchaseAttempt = Schemas["PurchaseAttempt"];

export function usePurchaseRules() {
  return useQuery({
    queryKey: ["vault", "purchase-rules"],
    queryFn: () => unwrap(api.GET("/api/v1/vault/purchase-rules")),
  });
}

export function useCreatePurchaseRule() {
  return useVaultMutation((body: Schemas["NewPurchaseRule"]) =>
    unwrap(api.POST("/api/v1/vault/purchase-rules", { body })),
  );
}

export function useDeletePurchaseRule() {
  return useVaultMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/vault/purchase-rules/{id}", { params: { path: { id } } })),
  );
}

export type CardLimits = Schemas["CardLimits"];
export type CardLimitsInput = Schemas["CardLimitsInput"];

/** The spending limits of the caller's cards that have some. */
export function useCardLimits() {
  return useQuery({
    queryKey: ["vault", "card-limits"],
    queryFn: () => unwrap(api.GET("/api/v1/vault/card-limits")),
  });
}

/** Replaces a card's limits; no amount at all removes them. */
export function useSetCardLimits() {
  return useVaultMutation(({ id, body }: { id: string; body: CardLimitsInput }) =>
    unwrap(api.PUT("/api/v1/vault/cards/{id}/limits", { params: { path: { id } }, body })),
  );
}

/** The payments the assistant tried, newest first. */
export function usePurchases() {
  return useQuery({
    queryKey: ["vault", "purchases"],
    queryFn: () => unwrap(api.GET("/api/v1/vault/purchases", { params: { query: { limit: 100 } } })),
  });
}

// ── Card issuers and virtual cards (ADR-0079) ───────────────────────────────

export type CardIssuer = Schemas["CardIssuer"];
export type CardIssuerEntry = Schemas["CardIssuerEntry"];
export type IssuedCard = Schemas["IssuedCard"];

/** The issuers Bragnan can make cards at: fixed with the version. */
export function useCardIssuerCatalog() {
  return useQuery({
    queryKey: ["vault", "card-issuers", "catalog"],
    queryFn: () => unwrap(api.GET("/api/v1/card-issuers/catalog")),
    staleTime: Infinity,
  });
}

export function useCardIssuers() {
  return useQuery({
    queryKey: ["vault", "card-issuers"],
    queryFn: () => unwrap(api.GET("/api/v1/card-issuers")),
  });
}

export function useConnectCardIssuer() {
  return useVaultMutation((body: Schemas["ConnectCardIssuer"]) =>
    unwrap(api.POST("/api/v1/card-issuers", { body })),
  );
}

export function useUpdateCardIssuer() {
  return useVaultMutation(({ id, body }: { id: string; body: Schemas["UpdateCardIssuer"] }) =>
    unwrap(api.PUT("/api/v1/card-issuers/{id}", { params: { path: { id } }, body })),
  );
}

export function useCheckCardIssuer() {
  return useVaultMutation((id: string) =>
    unwrap(api.POST("/api/v1/card-issuers/{id}/check", { params: { path: { id } } })),
  );
}

export function useDefaultCardIssuer() {
  return useVaultMutation((id: string) =>
    unwrap(api.POST("/api/v1/card-issuers/{id}/default", { params: { path: { id } } })),
  );
}

/** Where to send the browser to allow Bragnan at the issuer (OAuth). */
export function useSignInCardIssuer() {
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/card-issuers/{id}/sign-in", { params: { path: { id } } })),
  });
}

/** The billing details kept on a connection, to edit them. */
export function useCardIssuerBilling(id: string | null) {
  return useQuery({
    queryKey: ["vault", "card-issuers", id, "billing"],
    queryFn: () =>
      unwrap(api.GET("/api/v1/card-issuers/{id}/billing", { params: { path: { id: id ?? "" } } })),
    enabled: id !== null,
  });
}

export function useDisconnectCardIssuer() {
  return useVaultMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/card-issuers/{id}", { params: { path: { id } } })),
  );
}

export function useIssuedCards() {
  return useQuery({
    queryKey: ["vault", "issued-cards"],
    queryFn: () => unwrap(api.GET("/api/v1/issued-cards")),
  });
}

export function useCloseIssuedCard() {
  return useVaultMutation((id: string) =>
    unwrap(api.POST("/api/v1/issued-cards/{id}/close", { params: { path: { id } } })),
  );
}

// ── Connected password managers (ADR-0048) ──────────────────────────────────

export type VaultSource = Schemas["VaultSource"];

export function useVaultSources() {
  return useQuery({
    queryKey: ["vault", "sources"],
    queryFn: () => unwrap(api.GET("/api/v1/vault/sources")),
  });
}

/** The vaults a 1Password Connect token reads, to choose the ones Bragnan reads. */
export function useVaultSourceVaults() {
  return useMutation({
    mutationFn: (body: Schemas["VaultSourceAccess"]) =>
      unwrap(api.POST("/api/v1/vault/sources/vaults", { body })),
  });
}

export function useConnectVaultSource() {
  return useVaultMutation((body: Schemas["ConnectVaultSource"]) =>
    unwrap(api.POST("/api/v1/vault/sources", { body })),
  );
}

export function useSyncVaultSource() {
  return useVaultMutation((id: string) =>
    unwrap(api.POST("/api/v1/vault/sources/{id}/sync", { params: { path: { id } } })),
  );
}

export function useDisconnectVaultSource() {
  return useVaultMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/vault/sources/{id}", { params: { path: { id } } })),
  );
}

/** Downloads the person's own items as a plain (unencrypted) file. */
export function useExportVault() {
  return useMutation({
    mutationFn: (body: Schemas["VaultExportRequest"]) =>
      unwrap(api.POST("/api/v1/vault/export", { body, parseAs: "text" })) as Promise<string>,
  });
}

// ── Device pairing (B-013) ───────────────────────────────────────────────────

export type NewDevicePairing = Schemas["NewDevicePairing"];

export function useCreatePairing() {
  return useMutation({
    mutationFn: (body: Schemas["CreatePairing"]) => unwrap(api.POST("/api/v1/me/pairings", { body })),
  });
}

/** Polls a pairing until a device has used it (or it expires). */
export function usePairing(id: string | null) {
  const qc = useQueryClient();
  return useQuery({
    queryKey: ["pairing", id],
    enabled: id !== null,
    queryFn: async () => {
      const p = await unwrap(api.GET("/api/v1/me/pairings/{id}", { params: { path: { id: id ?? "" } } }));
      if (p.consumed_at) {
        void qc.invalidateQueries({ queryKey: keys.sessions });
        void qc.invalidateQueries({ queryKey: ["computers"] });
      }
      return p;
    },
    refetchInterval: (q) =>
      q.state.data?.consumed_at || (q.state.data && new Date(q.state.data.expires_at) < new Date())
        ? false
        : 3000,
  });
}

export function useCancelPairing() {
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/me/pairings/{id}", { params: { path: { id } } })),
    // Sent by closing a window, also after the device used the code: nobody asked for anything.
    meta: { quiet: true },
  });
}

// ── The person's own computers (ADR-0144) ────────────────────────────────────

export type Computer = Schemas["Computer"];
export type ComputerOrder = Schemas["ComputerOrder"];

export const computerKeys = {
  all: ["computers"] as const,
  list: ["computers", "list"] as const,
  orders: (id: string) => ["computers", "orders", id] as const,
};

/** Read again while it is on the screen: a computer comes and goes by itself. */
export function useComputers() {
  return useQuery({
    queryKey: computerKeys.list,
    queryFn: () => unwrap(api.GET("/api/v1/computers")),
    // One that falls asleep says nothing: that it is not there any more is only seen by asking.
    refetchInterval: (q) => (q.state.data?.some((c) => c.there) ? 30_000 : LIVE_REREAD_MS),
  });
}

/** What was asked of a computer in the last 90 days, the last first. */
export function useComputerOrders(id: string) {
  return useQuery({
    queryKey: computerKeys.orders(id),
    queryFn: () => unwrap(api.GET("/api/v1/computers/{id}/orders", { params: { path: { id } } })),
    refetchInterval: LIVE_REREAD_MS,
  });
}

/** Ends the session of a computer: it can neither receive an order nor answer one any more. */
export function useDisconnectComputer() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/auth/sessions/{id}", { params: { path: { id } } })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: computerKeys.all });
      void qc.invalidateQueries({ queryKey: keys.sessions });
    },
  });
}

// ── People: shared workspaces and invitations (B-012) ─────────────────────────

export const peopleKeys = {
  sent: ["invitations", "sent"] as const,
  mine: ["invitations", "mine"] as const,
  everyMember: ["workspace-members"] as const,
  members: (workspace: string) => ["workspace-members", workspace] as const,
  everyFound: ["workspace-findable"] as const,
  found: (workspace: string, q: string) => ["workspace-findable", workspace, q] as const,
};

export type Invitation = Schemas["Invitation"];
export type NewInvitation = Schemas["NewInvitation"];
export type FoundPerson = Schemas["FoundPerson"];
export type WorkspaceMember = Schemas["WorkspaceMember"];

export function useCreateWorkspace() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["CreateWorkspaceRequest"]) => unwrap(api.POST("/api/v1/workspaces", { body })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: keys.me }),
  });
}

/** A raw file as the body of a request, typed as the SDK expects it. */
const rawBody = (file: Blob) => ({
  body: file as unknown as number[],
  bodySerializer: (b: unknown) => b as BodyInit,
  headers: { "content-type": file.type || "application/octet-stream" },
});

/** Shows a drawn avatar, or the initials (`null`), for the signed-in person. */
export function useSetAvatar() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (drawn: string | null) => unwrap(api.PUT("/api/v1/me/avatar", { body: { drawn } })),
    onSuccess: (me) => {
      qc.setQueryData(keys.me, me);
      void qc.invalidateQueries({ queryKey: ["workspace-members"] });
    },
  });
}

/** Shows the signed-in person's own picture (checked and re-encoded by the server). */
export function useSetMyPicture() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (file: Blob) => unwrap(api.PUT("/api/v1/me/picture", rawBody(file))),
    onSuccess: (me) => {
      qc.setQueryData(keys.me, me);
      void qc.invalidateQueries({ queryKey: ["workspace-members"] });
    },
  });
}

/**
 * Renames a workspace, chooses its symbol and colour, or gives it a picture (owners and
 * administrators): each part is sent only when given.
 */
export function useUpdateWorkspace(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (change: {
      name?: string;
      icon?: { symbol: string | null; color: string | null };
      picture?: Blob;
    }) => {
      const path = { params: { path: { id } } };
      if (change.name !== undefined)
        await unwrap(api.PATCH("/api/v1/workspaces/{id}", { ...path, body: { name: change.name } }));
      if (change.icon) await unwrap(api.PUT("/api/v1/workspaces/{id}/icon", { ...path, body: change.icon }));
      if (change.picture)
        await unwrap(api.PUT("/api/v1/workspaces/{id}/picture", { ...path, ...rawBody(change.picture) }));
    },
    onSettled: () => void qc.invalidateQueries({ queryKey: keys.me }),
  });
}

export function useWorkspaceMembers(workspace: string) {
  return useQuery({
    queryKey: peopleKeys.members(workspace),
    enabled: !!workspace,
    // People join from their own browsers: keep the list current while it is open.
    refetchInterval: LIVE_REREAD_MS,
    staleTime: 0,
    queryFn: () =>
      unwrap(api.GET("/api/v1/workspaces/{id}/members", { params: { path: { id: workspace } } })),
  });
}

export function useSetMemberRole(workspace: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ user, role }: { user: string; role: string }) =>
      unwrap(
        api.PATCH("/api/v1/workspaces/{id}/members/{user_id}", {
          params: { path: { id: workspace, user_id: user } },
          body: { role },
        }),
      ),
    onSuccess: () => void qc.invalidateQueries({ queryKey: peopleKeys.members(workspace) }),
  });
}

/** Removes someone from a shared workspace, or leaves it when `user` is yourself. */
export function useRemoveMember(workspace: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (user: string) =>
      unwrap(
        api.DELETE("/api/v1/workspaces/{id}/members/{user_id}", {
          params: { path: { id: workspace, user_id: user } },
        }),
      ),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: peopleKeys.members(workspace) });
      void qc.invalidateQueries({ queryKey: keys.me });
    },
  });
}

export function useSentInvitations() {
  return useQuery({
    queryKey: peopleKeys.sent,
    refetchInterval: LIVE_REREAD_MS,
    staleTime: 0,
    queryFn: () => unwrap(api.GET("/api/v1/invitations")),
  });
}

export function useCreateInvitation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["CreateInvitation"]) => unwrap(api.POST("/api/v1/invitations", { body })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: peopleKeys.sent }),
  });
}

/** Who can be invited by name into a shared space (ADR-0302): the accounts made last, or those whose name has `q`. */
export function useFoundPeople(workspace: string, q: string) {
  return useQuery({
    queryKey: peopleKeys.found(workspace, q),
    placeholderData: keepPreviousData,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/workspaces/{id}/findable", { params: { path: { id: workspace }, query: { q } } }),
      ),
  });
}

/** Invites somebody who has an account here: they are told in the app, and join once they accept. */
export function useInvitePerson(workspace: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["InvitePerson"]) =>
      unwrap(api.POST("/api/v1/workspaces/{id}/invitations", { params: { path: { id: workspace } }, body })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: peopleKeys.sent });
      void qc.invalidateQueries({ queryKey: peopleKeys.everyFound });
    },
  });
}

/** Another link for an invitation that waits, by email if asked; the one before stops working. */
export function useRenewInvitation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, ...body }: Schemas["RenewInvitation"] & { id: string }) =>
      unwrap(api.POST("/api/v1/invitations/{id}/link", { params: { path: { id } }, body })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: peopleKeys.sent }),
  });
}

/** Revokes an invitation you sent, or declines one addressed to you. */
export function useRevokeInvitation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/invitations/{id}", { params: { path: { id } } })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: peopleKeys.sent });
      void qc.invalidateQueries({ queryKey: peopleKeys.mine });
    },
  });
}

export function useMyInvitations() {
  return useQuery({ queryKey: peopleKeys.mine, queryFn: () => unwrap(api.GET("/api/v1/me/invitations")) });
}

export function useAcceptMyInvitation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["AcceptMyInvitation"]) =>
      unwrap(api.POST("/api/v1/me/invitations/accept", { body })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: peopleKeys.mine });
      void qc.invalidateQueries({ queryKey: keys.me });
    },
  });
}

// ── Sign-in with an OpenID Connect provider (B-009) ──────────────────────────

export const oidcKeys = { status: ["oidc-status"] as const, identities: ["identities"] as const };

export function useOidcStatus() {
  return useQuery({
    queryKey: oidcKeys.status,
    queryFn: () => unwrap(api.GET("/api/v1/auth/oidc")),
    staleTime: 5 * 60_000,
  });
}

export function useLinkedIdentities(enabled: boolean) {
  return useQuery({
    queryKey: oidcKeys.identities,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/me/identities")),
  });
}

/** Starts linking: returns the provider URL to send the browser to. */
export function useLinkIdentity() {
  return useMutation({
    mutationFn: ({ way, password }: { way: "oidc" | "saml"; password: string }) =>
      way === "saml"
        ? unwrap(api.POST("/api/v1/me/identities/saml", { body: { password } }))
        : unwrap(api.POST("/api/v1/me/identities/oidc", { body: { password } })),
  });
}

/** Links the account of a company directory: its password is asked for here. */
export function useLinkDirectory() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["DirectoryLinkRequest"]) =>
      unwrap(api.POST("/api/v1/me/identities/directory", { body })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: oidcKeys.identities }),
  });
}

// ── A company directory (ADR-0208) ───────────────────────────────────────────

const directoryKey = ["admin", "directory"] as const;

export function useCompanyDirectory() {
  return useQuery({
    queryKey: directoryKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/directory")),
  });
}

export function useSaveGroupRoles() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (groups: Schemas["GroupRole"][]) =>
      unwrap(api.PUT("/api/v1/admin/directory/groups", { body: { groups } })),
    onSuccess: (d) => {
      qc.setQueryData(directoryKey, d);
      // People the directory already put in these groups have their role at once.
      rolesChanged(qc);
    },
  });
}

export function useMakeDirectoryKey() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (password: string | null) =>
      unwrap(api.POST("/api/v1/admin/directory/key", { body: { password } })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: directoryKey }),
  });
}

export function useRevokeDirectoryKey() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/admin/directory/key")),
    onSuccess: () => void qc.invalidateQueries({ queryKey: directoryKey }),
  });
}

export function useUnlinkIdentity() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/me/identities/{id}", { params: { path: { id } } })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: oidcKeys.identities }),
  });
}

// ── Passkeys (B-010) ─────────────────────────────────────────────────────────

export const passkeyKeys = { list: ["passkeys"] as const };

export function usePasskeys() {
  return useQuery({ queryKey: passkeyKeys.list, queryFn: () => unwrap(api.GET("/api/v1/me/passkeys")) });
}

/** Asks for the password, lets the browser create the passkey, then saves it. */
export function useAddPasskey() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async ({ password, name }: { password: string; name: string }) => {
      const options = await unwrap(api.POST("/api/v1/me/passkeys/options", { body: { password } }));
      const credential = await createPasskey(options as Record<string, unknown>);
      return unwrap(api.POST("/api/v1/me/passkeys", { body: { name: name.trim() || null, credential } }));
    },
    onSuccess: () => void qc.invalidateQueries({ queryKey: passkeyKeys.list }),
  });
}

export function useRemovePasskey() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/me/passkeys/{id}", { params: { path: { id } } })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: passkeyKeys.list }),
  });
}

// ── API tokens (C-004) ───────────────────────────────────────────────────────

export const apiTokenKeys = { list: ["api-tokens"] as const };

export function useApiTokens() {
  return useQuery({ queryKey: apiTokenKeys.list, queryFn: () => unwrap(api.GET("/api/v1/me/tokens")) });
}

export function useCreateApiToken() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["CreateApiTokenRequest"]) => unwrap(api.POST("/api/v1/me/tokens", { body })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: apiTokenKeys.list }),
  });
}

export function useRevokeApiToken() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/me/tokens/{id}", { params: { path: { id } } })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: apiTokenKeys.list }),
  });
}

// ── Links that show an answer (ADR-0158) ─────────────────────────────────────

export type AnswerLink = Schemas["AnswerLink"];
const answerLinkKeys = { all: ["answer-links"] as const };

/** The links of the person that open; those of one request with `run`. */
export function useAnswerLinks(run?: string) {
  return useQuery({
    queryKey: [...answerLinkKeys.all, run ?? null],
    queryFn: () => unwrap(api.GET("/api/v1/me/answer-links", { params: { query: { run } } })),
  });
}

export function useShareAnswer(run: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["NewAnswerLink"]) =>
      unwrap(api.POST("/api/v1/runs/{id}/links", { params: { path: { id: run } }, body })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: answerLinkKeys.all }),
  });
}

export function useStopAnswerLink() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/me/answer-links/{id}", { params: { path: { id } } })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: answerLinkKeys.all }),
  });
}

// ── Two-step sign-in (B-008) ─────────────────────────────────────────────────

export const twoFactorKeys = { status: ["two-factor"] as const };

export function useTwoFactor() {
  return useQuery({
    queryKey: twoFactorKeys.status,
    queryFn: () => unwrap(api.GET("/api/v1/me/two-factor")),
  });
}

function useTwoFactorMutation<TVars, TOut>(fn: (v: TVars) => Promise<TOut>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: twoFactorKeys.status });
      void qc.invalidateQueries({ queryKey: keys.me });
    },
  });
}

export function useTwoFactorSetup() {
  return useMutation({
    mutationFn: (password: string) => unwrap(api.POST("/api/v1/me/two-factor/setup", { body: { password } })),
  });
}

export function useTwoFactorConfirm() {
  return useTwoFactorMutation((code: string) =>
    unwrap(api.POST("/api/v1/me/two-factor/confirm", { body: { code } })),
  );
}

export type TwoFactorProof = Schemas["TwoFactorProofRequest"];

export function useRecoveryCodes() {
  return useTwoFactorMutation((body: TwoFactorProof) =>
    unwrap(api.POST("/api/v1/me/two-factor/recovery-codes", { body })),
  );
}

export function useDisableTwoFactor() {
  return useTwoFactorMutation((body: TwoFactorProof) =>
    unwrap(api.POST("/api/v1/me/two-factor/disable", { body })),
  );
}

// ── Tools, permissions and approvals ─────────────────────────────────────────

export type ToolGrant = Schemas["ToolGrantDto"];

export const toolKeys = { list: ["tools"] as const };

export function useTools() {
  return useQuery({ queryKey: toolKeys.list, queryFn: () => unwrap(api.GET("/api/v1/tools")) });
}

export function useSetToolPolicy() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ name, decision }: { name: string; decision: "allow" | "ask" | "deny" | null }) =>
      decision
        ? unwrap(api.PUT("/api/v1/tools/{name}/policy", { params: { path: { name } }, body: { decision } }))
        : unwrap(api.DELETE("/api/v1/tools/{name}/policy", { params: { path: { name } } })),
    onSuccess: (data) => qc.setQueryData(toolKeys.list, data),
  });
}

/** Takes back what an answer allowed beyond its request. */
export function useRevokeToolGrant() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/tool-grants/{id}", { params: { path: { id } } })),
    onSuccess: (data) => qc.setQueryData(toolKeys.list, data),
  });
}

export function useSetHalted(scope: "agent" | "instance") {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (halted: boolean) =>
      scope === "agent"
        ? unwrap(api.PUT("/api/v1/agent/halt", { body: { halted } }))
        : unwrap(api.PUT("/api/v1/admin/agents/halt", { body: { halted } })),
    onSuccess: (data) => {
      qc.setQueryData(toolKeys.list, data);
      void qc.invalidateQueries({ queryKey: keys.me });
    },
  });
}

// ── Code sandbox features (administrators, ADR-0045) ────────────────────────

export const sandboxKeys = { settings: ["admin", "sandbox"] as const };
export type SandboxFeatures = Schemas["SandboxFeatures"];
export type SandboxLimits = Schemas["SandboxLimits"];

export function useSandboxSettings(enabled = true) {
  return useQuery({
    enabled,
    queryKey: sandboxKeys.settings,
    queryFn: () => unwrap(api.GET("/api/v1/admin/sandbox")),
    // While the image of a feature comes or goes (ADR-0045), its state is asked again.
    refetchInterval: (q) => {
      const d = q.state.data;
      const moving = (image: string | undefined, on: boolean | undefined) =>
        image === "downloading" || image === (on ? "absent" : "ready");
      const busy =
        moving(d?.controller?.browser_image?.state, d?.features.browser || d?.features.app_builds) ||
        (d?.features.browser &&
          d.controller?.browsers.some((b) => b.helpers && moving(b.image.state, true))) ||
        moving(d?.controller?.build_image?.state, d?.features.app_builds) ||
        moving(d?.controller?.workshop_image?.state, d?.features.workshop);
      return busy ? 3000 : false;
    },
  });
}

const sandboxMachinesKey = ["admin", "sandbox-machines"] as const;

/** The other machines where programs run (ADR-0209), and whether each one answers. */
export function useSandboxMachines() {
  return useQuery({
    queryKey: sandboxMachinesKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/sandbox/machines")),
    // While a browser is being downloaded there.
    refetchInterval: (q) =>
      q.state.data?.machines.some((m) => m.browser_image?.state === "downloading") ? 3000 : false,
  });
}

function machinesChanged(qc: ReturnType<typeof useQueryClient>, now: Schemas["SandboxMachines"]) {
  qc.setQueryData(sandboxMachinesKey, now);
  // The first one may have given this instance its sandbox, the last one may have taken it away.
  for (const queryKey of [sandboxKeys.settings, instanceSettingsKey, toolKeys.list, ["admin", "audit"]]) {
    void qc.invalidateQueries({ queryKey });
  }
}

export function useAddSandboxMachine() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["NewSandboxMachine"]) =>
      unwrap(api.POST("/api/v1/admin/sandbox/machines", { body })),
    onSuccess: (now) => machinesChanged(qc, now),
  });
}

export function useRemoveSandboxMachine() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ name, password }: { name: string; password: string | null }) =>
      unwrap(
        api.DELETE("/api/v1/admin/sandbox/machines/{name}", {
          params: { path: { name } },
          body: { password },
        }),
      ),
    onSuccess: (now) => machinesChanged(qc, now),
  });
}

export const autonomyKey = ["admin", "autonomy"] as const;

/** How much the assistant does without asking, for everyone here (ADR-0097). */
export function useAutonomy() {
  return useQuery({
    queryKey: autonomyKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/autonomy")),
  });
}

/** It may be one's own assistant that changed: what it asks for, one's role and the features follow. */
function autonomyChanged(qc: ReturnType<typeof useQueryClient>, now: Schemas["InstanceAutonomy"]) {
  qc.setQueryData(autonomyKey, now);
  for (const queryKey of [
    toolKeys.list,
    keys.me,
    sandboxKeys.settings,
    instanceSettingsKey,
    ["admin", "audit"],
  ]) {
    void qc.invalidateQueries({ queryKey });
  }
}

export function useSetAutonomy() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["AutonomySettings"]) => unwrap(api.PUT("/api/v1/admin/autonomy", { body })),
    onSuccess: (now) => autonomyChanged(qc, now),
  });
}

export function useSetAutonomyMode() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["AutonomyModeRequest"]) =>
      unwrap(api.PUT("/api/v1/admin/autonomy/mode", { body })),
    onSuccess: (now) => autonomyChanged(qc, now),
  });
}

export function useSetSandboxFeatures() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: SandboxFeatures) => unwrap(api.PUT("/api/v1/admin/sandbox", { body })),
    onSuccess: (data) => {
      qc.setQueryData(sandboxKeys.settings, data);
      void qc.invalidateQueries({ queryKey: toolKeys.list });
      void qc.invalidateQueries({ queryKey: featureRequestKeys.open });
    },
  });
}

export type SandboxFeature = Schemas["SandboxFeature"];
export type FeatureRequest = Schemas["FeatureRequest"];
const featureRequestKeys = { open: ["feature-requests"] as const };

/** Requests for a feature that is off (ADR-0091): one's own, everyone's for an administrator. */
export function useFeatureRequests() {
  return useQuery({
    queryKey: featureRequestKeys.open,
    queryFn: () => unwrap(api.GET("/api/v1/feature-requests")),
  });
}

export function useRequestFeature() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["NewFeatureRequest"]) =>
      unwrap(api.POST("/api/v1/feature-requests", { body })),
    onSuccess: (data) => qc.setQueryData(featureRequestKeys.open, data),
  });
}

/** An administrator's answer to everyone who asked for a feature. */
export function useAnswerFeatureRequests() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ feature, accept }: { feature: SandboxFeature; accept: boolean }) =>
      unwrap(
        api.POST("/api/v1/admin/sandbox/requests/{feature}", {
          params: { path: { feature } },
          body: { accept },
        }),
      ),
    onSuccess: (data) => {
      qc.setQueryData(sandboxKeys.settings, data);
      void qc.invalidateQueries({ queryKey: toolKeys.list });
      return qc.invalidateQueries({ queryKey: featureRequestKeys.open });
    },
  });
}

/** The sites programs and the browser may reach; `null`: everything the sandbox allows. */
export function useSetSandboxSites() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (sites: string[] | null) =>
      unwrap(api.PUT("/api/v1/admin/sandbox/sites", { body: { sites } })),
    onSuccess: (data) => qc.setQueryData(sandboxKeys.settings, data),
  });
}

export type SandboxImage = Schemas["SandboxBuildImage"];
export type SandboxBrowser = Schemas["SandboxBrowserEngine"];

/** Starts the assistant's browser and says what a site sees of it (ADR-0153). It opens no site. */
export function useTrySandboxBrowser() {
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/admin/sandbox/browser/try")),
  });
}

// ── Python apps (administrators, ADR-0049) ──────────────────────────────────

export const pythonAppsKeys = { status: ["admin", "apps", "python"] as const };
export type PythonApps = Schemas["PythonApps"];

/** The switch and the runtime's state; asked again every few seconds while it is being fetched. */
export function usePythonApps() {
  return useQuery({
    queryKey: pythonAppsKeys.status,
    queryFn: () => unwrap(api.GET("/api/v1/admin/apps/python")),
    refetchInterval: (q) => {
      const d = q.state.data;
      const busy = d && (d.enabled ? d.state === "off" || d.state === "downloading" : d.state !== "off");
      return busy ? 3000 : false;
    },
  });
}

export function useSetPythonApps() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (enabled: boolean) => unwrap(api.PUT("/api/v1/admin/apps/python", { body: { enabled } })),
    onSuccess: (data) => qc.setQueryData(pythonAppsKeys.status, data),
  });
}

/** How long an answer counts, for everything of the same kind (ADR-0117). */
export type Remember = "once" | "request" | "hour" | "automation" | "automations" | "always";

export function useDecideApproval() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({
      id,
      approve,
      remember,
      all,
      service,
      everything,
      reply,
    }: {
      id: string;
      approve: boolean;
      remember?: Remember;
      /** The same answer for those asked at the same time. */
      all?: boolean;
      /** Beyond this call, for everything of the connected service (ADR-0225). */
      service?: boolean;
      /** Beyond this call, for whatever could be allowed one by one. */
      everything?: boolean;
      /** What was answered to a service that asked something. */
      reply?: Record<string, Record<string, unknown>>;
    }) =>
      unwrap(
        api.POST("/api/v1/approvals/{id}/decide", {
          params: { path: { id } },
          body: {
            approve,
            remember,
            all: all ?? false,
            service: service ?? false,
            everything: everything ?? false,
            reply: reply as never,
          },
        }),
      ),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: toolKeys.list });
      void qc.invalidateQueries({ queryKey: ["inbox"] });
    },
  });
}

// ── What the assistant proposes to change (ADR-0140) ─────────────────────────

export type Proposal = Schemas["Proposal"];
const proposalKeys = {
  all: ["inbox", "proposals"] as const,
  asked: ["inbox", "proposals", "asked"] as const,
  one: (id: string) => ["inbox", "proposals", id] as const,
};

/** What people asked for, that the role of the person covers. */
export function useAskedProposals(enabled: boolean) {
  return useQuery({
    queryKey: proposalKeys.asked,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/proposals")),
  });
}

export function useProposal(id: string) {
  return useQuery({
    queryKey: proposalKeys.one(id),
    queryFn: () => unwrap(api.GET("/api/v1/proposals/{id}", { params: { path: { id } } })),
  });
}

function useProposalAnswer<V>(answer: (v: V) => Promise<Proposal>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: answer,
    // What it changed may be on any screen, this one included.
    onSuccess: (data) => {
      qc.setQueryData(proposalKeys.one(data.id), data);
      return qc.invalidateQueries();
    },
  });
}

export function useAcceptProposal() {
  return useProposalAnswer(({ id, password }: { id: string; password: string | null }) =>
    unwrap(api.POST("/api/v1/proposals/{id}/accept", { params: { path: { id } }, body: { password } })),
  );
}

export function useDeclineProposal() {
  return useProposalAnswer((id: string) =>
    unwrap(api.POST("/api/v1/proposals/{id}/decline", { params: { path: { id } } })),
  );
}

/** Sends it to the administrators. */
export function useAskForProposal() {
  return useProposalAnswer((id: string) =>
    unwrap(api.POST("/api/v1/proposals/{id}/ask", { params: { path: { id } } })),
  );
}

export function usePendingApprovals(enabled: boolean) {
  return useQuery({
    queryKey: ["inbox", "approvals"],
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/approvals")),
  });
}

// ── Profiles, prices, budgets and usage ──────────────────────────────────────

export const billingKeys = {
  profiles: ["models", "profiles"] as const,
  uses: ["models", "uses"] as const,
  prices: ["models", "prices"] as const,
  budgets: ["budgets"] as const,
  everyUsage: ["usage"] as const,
  usage: (days: number) => ["usage", days] as const,
};

// ── Choosing a model per message (ADR-0076) ─────────────────────────────────

export const modelChoiceKeys = {
  all: ["models", "choice"] as const,
  place: (workspace: string | null) => ["models", "choice", workspace ?? "personal"] as const,
  settings: ["models", "settings"] as const,
  workspace: (id: string) => ["models", "choice", "workspace", id] as const,
};

/** The models the person may choose for work in `workspace` (null: their personal space). */
export function useModelChoice(workspace: string | null, enabled = true) {
  return useQuery({
    queryKey: modelChoiceKeys.place(workspace),
    enabled,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/models/choice", {
          params: { query: { workspace_id: workspace ?? undefined } },
        }),
      ),
  });
}

/** Keeps a model for every message, until the person changes it. */
export function useKeepModelChoice() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { provider_id: string; model: string; workspace_id?: string | null }) =>
      unwrap(api.PUT("/api/v1/models/choice", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: modelChoiceKeys.all }),
  });
}

/** Back to the settings: the kept choice goes. */
export function useClearModelChoice() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/models/choice")),
    onSuccess: () => qc.invalidateQueries({ queryKey: modelChoiceKeys.all }),
  });
}

/** Administration: who may choose a model, and the performance models for code. */
export function useModelSettings(enabled = true) {
  return useQuery({
    queryKey: modelChoiceKeys.settings,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/admin/models/settings")),
  });
}

export function useSetInstanceModelChoice() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { mode: string; models: string[] }) =>
      unwrap(api.PUT("/api/v1/admin/models/choice", { body })),
    onSuccess: (data) => {
      qc.setQueryData(modelChoiceKeys.settings, data);
      void qc.invalidateQueries({ queryKey: modelChoiceKeys.all });
    },
  });
}

export function useSetCodeOnPerformance() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (enabled: boolean) => unwrap(api.PUT("/api/v1/admin/models/code", { body: { enabled } })),
    onSuccess: (data) => qc.setQueryData(modelChoiceKeys.settings, data),
  });
}

/** A shared space's setting, for its members (changed by its owners and administrators). */
export function useWorkspaceModelChoice(id: string) {
  return useQuery({
    queryKey: modelChoiceKeys.workspace(id),
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/workspaces/{id}/model-choice", { params: { path: { id } } })),
  });
}

export function useSetWorkspaceModelChoice(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { mode: string; models: string[] }) =>
      unwrap(api.PUT("/api/v1/workspaces/{id}/model-choice", { params: { path: { id } }, body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: modelChoiceKeys.all }),
  });
}

export function useModelProfiles() {
  return useQuery({
    queryKey: billingKeys.profiles,
    queryFn: () => unwrap(api.GET("/api/v1/models/profiles")),
  });
}

export function useSetModelProfile() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (profile: string | null) => unwrap(api.PUT("/api/v1/models/profile", { body: { profile } })),
    onSuccess: (data) => {
      qc.setQueryData(billingKeys.profiles, data);
      // The private profile also decides where creations may go.
      void qc.invalidateQueries({ queryKey: billingKeys.uses });
    },
  });
}

export function useSetModelRoutes() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({
      profile,
      models,
      light,
    }: {
      profile: string;
      models: { provider_id: string; model: string }[];
      light: { provider_id: string; model: string } | null;
    }) =>
      unwrap(
        api.PUT("/api/v1/models/profiles/{profile}/routes", {
          params: { path: { profile } },
          body: { models, light },
        }),
      ),
    onSuccess: (data) => qc.setQueryData(billingKeys.profiles, data),
  });
}

/** Which models create images, videos, music, sounds and speech (ADR-0086). */
export function useModelUses() {
  return useQuery({ queryKey: billingKeys.uses, queryFn: () => unwrap(api.GET("/api/v1/models/uses")) });
}

export function useSetModelUseRoutes() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ use, models }: { use: string; models: { provider_id: string; model: string }[] }) =>
      unwrap(api.PUT("/api/v1/models/uses/{use}/routes", { params: { path: { use } }, body: { models } })),
    onSuccess: (data) => qc.setQueryData(billingKeys.uses, data),
  });
}

export function usePrices() {
  return useQuery({ queryKey: billingKeys.prices, queryFn: () => unwrap(api.GET("/api/v1/models/prices")) });
}

export type NewPrice = {
  provider_id: string;
  model: string;
  input_per_mtok: number;
  output_per_mtok: number;
  cached_input_per_mtok?: number | null;
  cache_write_per_mtok?: number | null;
  /** What else is billed, for a model that creates, and its price. */
  unit?: string | null;
  per_unit?: number | null;
  effective_from?: string | null;
  note?: string | null;
};

export function useAddPrice() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: NewPrice) => unwrap(api.POST("/api/v1/models/prices", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: billingKeys.prices }),
  });
}

export function useDeletePrice() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/models/prices/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: billingKeys.prices }),
  });
}

export function useBudgets() {
  return useQuery({ queryKey: billingKeys.budgets, queryFn: () => unwrap(api.GET("/api/v1/budgets")) });
}

export type NewBudget = {
  scope: string;
  workspace_id?: string | null;
  period: string;
  limit_micros?: number | null;
  limit_tokens?: number | null;
  alert_percent?: number | null;
  hard_stop?: boolean | null;
};

export function useCreateBudget() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: NewBudget) => unwrap(api.POST("/api/v1/budgets", { body })),
    onSuccess: (data) => qc.setQueryData(billingKeys.budgets, data),
  });
}

export function useDeleteBudget() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/budgets/{id}", { params: { path: { id } } })),
    onSuccess: (data) => qc.setQueryData(billingKeys.budgets, data),
  });
}

export function useUpdateBudget() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, hard_stop }: { id: string; hard_stop: boolean }) =>
      unwrap(api.PATCH("/api/v1/budgets/{id}", { params: { path: { id } }, body: { hard_stop } })),
    onSuccess: (data) => qc.setQueryData(billingKeys.budgets, data),
  });
}

export function useSetCurrency() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (currency: string) => unwrap(api.PUT("/api/v1/admin/currency", { body: { currency } })),
    onSuccess: (data) => {
      qc.setQueryData(billingKeys.budgets, data);
      void qc.invalidateQueries({ queryKey: billingKeys.prices });
    },
  });
}

export function useUsage(days: number) {
  return useQuery({
    queryKey: billingKeys.usage(days),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/usage", { params: { query: { days } } })),
  });
}

// ── Memory (ADR-0011) ──────────────────────────────────────────────────────

export const memoryKeys = {
  all: ["memory"] as const,
  status: ["memory", "status"] as const,
  everyItem: ["memory", "items"] as const,
  items: (filter: object) => ["memory", "items", filter] as const,
  item: (id: string) => ["memory", "item", id] as const,
  everyContext: ["memory", "contexts"] as const,
  contexts: (archived: boolean) => ["memory", "contexts", archived] as const,
  contextMessages: (id: string) => ["memory", "context-messages", id] as const,
  sources: ["memory", "sources"] as const,
  folders: ["memory", "folders"] as const,
  tidy: ["memory", "tidy"] as const,
  finds: ["memory", "finds"] as const,
  chunks: (id: string) => ["memory", "chunks", id] as const,
  graph: (center: string | null, kinds: string, depth = 2) =>
    ["memory", "graph", center, kinds, depth] as const,
  universe: ["memory", "universe"] as const,
  everyPerson: ["memory", "people"] as const,
  people: (q: string) => ["memory", "people", q] as const,
  duplicates: ["memory", "people-duplicates"] as const,
  birthdays: ["memory", "birthdays"] as const,
  embeddings: ["memory", "embeddings"] as const,
};

/** Invalidates everything memory-related (cheap: only mounted queries refetch). */
function useMemoryMutation<TVars, TOut>(fn: (v: TVars) => Promise<TOut>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => void qc.invalidateQueries({ queryKey: memoryKeys.all }),
  });
}

export function useMemoryStatus() {
  return useQuery({ queryKey: memoryKeys.status, queryFn: () => unwrap(api.GET("/api/v1/memory/status")) });
}

export function useSetPrivateMode() {
  return useMemoryMutation((on: boolean) => unwrap(api.PUT("/api/v1/memory/private", { body: { on } })));
}

export type MemoryFilter = { layer?: string; status?: string; review?: boolean; context_id?: string };

export function useMemoryItems(filter: MemoryFilter) {
  return useQuery({
    queryKey: memoryKeys.items(filter),
    queryFn: () => unwrap(api.GET("/api/v1/memory/items", { params: { query: { ...filter, limit: 200 } } })),
  });
}

export function useMemorySearch() {
  return useMutation({
    mutationFn: (query: string) => unwrap(api.POST("/api/v1/memory/search", { body: { query, limit: 30 } })),
  });
}

export function useCreateMemory() {
  return useMemoryMutation(
    (body: { content: string; layer?: string; fact_key?: string; context_id?: string }) =>
      unwrap(api.POST("/api/v1/memory/items", { body: { ...body, about: [], shared: false } })),
  );
}

export function useUpdateMemory() {
  return useMemoryMutation(
    ({ id, ...body }: { id: string; content?: string; layer?: string; shared?: boolean }) =>
      unwrap(api.PATCH("/api/v1/memory/items/{id}", { params: { path: { id } }, body })),
  );
}

export function useForgetMemory() {
  return useMemoryMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/memory/items/{id}", { params: { path: { id } } })),
  );
}

export function useConfirmMemory() {
  return useMemoryMutation((id: string) =>
    unwrap(api.POST("/api/v1/memory/items/{id}/confirm", { params: { path: { id } } })),
  );
}

export function useResolveMemory() {
  return useMemoryMutation(({ id, keep_new }: { id: string; keep_new: boolean }) =>
    unwrap(api.POST("/api/v1/memory/items/{id}/resolve", { params: { path: { id } }, body: { keep_new } })),
  );
}

export function useProvenance(id: string | null) {
  return useQuery({
    queryKey: memoryKeys.item(id ?? ""),
    enabled: !!id,
    queryFn: async () => {
      const path = { id: id ?? "" };
      const [provenance, versions] = await Promise.all([
        unwrap(api.GET("/api/v1/memory/items/{id}/provenance", { params: { path } })),
        unwrap(api.GET("/api/v1/memory/items/{id}/versions", { params: { path } })),
      ]);
      return { provenance, versions };
    },
  });
}

export function useForgetEverything() {
  return useMemoryMutation(() =>
    unwrap(api.POST("/api/v1/memory/forget-all", { body: { confirm: "forget everything" } })),
  );
}

export function useContexts(archived: boolean) {
  return useQuery({
    queryKey: memoryKeys.contexts(archived),
    queryFn: () => unwrap(api.GET("/api/v1/memory/contexts", { params: { query: { archived } } })),
  });
}

export function useCreateContext() {
  return useMemoryMutation((title: string) =>
    unwrap(api.POST("/api/v1/memory/contexts", { body: { title } })),
  );
}

export function useUpdateContext() {
  return useMemoryMutation(
    ({ id, ...body }: { id: string; title?: string; pinned?: boolean; archived?: boolean }) =>
      unwrap(api.PATCH("/api/v1/memory/contexts/{id}", { params: { path: { id } }, body })),
  );
}

/** A topic of the person, or a shared space (ADR-0257). */
export type GuidancePlace = { kind: "topic" | "space"; id: string };

export const guidanceKeys = {
  all: ["guidance"] as const,
  of: (p: GuidancePlace) => ["guidance", p.kind, p.id] as const,
};

/** What Bragnan follows in a topic, or in a shared space. */
export function useGuidance({ kind, id }: GuidancePlace) {
  return useQuery({
    queryKey: guidanceKeys.of({ kind, id }),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      kind === "topic"
        ? unwrap(api.GET("/api/v1/memory/contexts/{id}/guidance", { params: { path: { id } } }))
        : unwrap(api.GET("/api/v1/workspaces/{id}/guidance", { params: { path: { id } } })),
  });
}

export function useSetGuidance({ kind, id }: GuidancePlace) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["SetGuidance"]) =>
      kind === "topic"
        ? unwrap(api.PUT("/api/v1/memory/contexts/{id}/guidance", { params: { path: { id } }, body }))
        : unwrap(api.PUT("/api/v1/workspaces/{id}/guidance", { params: { path: { id } }, body })),
    onSuccess: (data) => {
      qc.setQueryData(guidanceKeys.of({ kind, id }), data);
      void qc.invalidateQueries({ queryKey: memoryKeys.everyContext });
    },
  });
}

export function useForgetContext() {
  return useMemoryMutation(({ id, with_messages }: { id: string; with_messages: boolean }) =>
    unwrap(
      api.DELETE("/api/v1/memory/contexts/{id}", { params: { path: { id }, query: { with_messages } } }),
    ),
  );
}

export function useMergeContext() {
  return useMemoryMutation(({ id, into }: { id: string; into: string }) =>
    unwrap(api.POST("/api/v1/memory/contexts/{id}/merge", { params: { path: { id } }, body: { into } })),
  );
}

export function useSplitContext() {
  return useMemoryMutation(
    ({ id, title, message_ids }: { id: string; title: string; message_ids: string[] }) =>
      unwrap(
        api.POST("/api/v1/memory/contexts/{id}/split", {
          params: { path: { id } },
          body: { title, message_ids },
        }),
      ),
  );
}

export function useContextMessages(id: string | null) {
  return useQuery({
    queryKey: memoryKeys.contextMessages(id ?? ""),
    enabled: !!id,
    queryFn: () =>
      unwrap(api.GET("/api/v1/memory/contexts/{id}/messages", { params: { path: { id: id ?? "" } } })),
  });
}

export function useSources() {
  return useQuery({
    queryKey: memoryKeys.sources,
    queryFn: () => unwrap(api.GET("/api/v1/memory/sources")),
    // Documents are indexed in the background: poll while some are pending.
    refetchInterval: (q) => (q.state.data?.some((s) => s.status === "pending") ? 2000 : false),
  });
}

export function useUploadSource() {
  return useMemoryMutation((file: File) =>
    unwrap(
      api.POST("/api/v1/memory/sources/upload", {
        params: { query: { file_name: file.name, shared: false } },
        // The raw file is the body; its type tells the server the format.
        body: file as unknown as number[],
        bodySerializer: (b: unknown) => b as BodyInit,
        headers: { "content-type": file.type || "application/octet-stream" },
      }),
    ),
  );
}

export function useAddNote() {
  return useMemoryMutation((body: { title?: string; text: string }) =>
    unwrap(api.POST("/api/v1/memory/sources/note", { body: { ...body, shared: false } })),
  );
}

export function useForgetSource() {
  return useMemoryMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/memory/sources/{id}", { params: { path: { id } } })),
  );
}

/** Asks for a document that could not be read to be read again. */
export function useReadSourceAgain() {
  return useMemoryMutation((id: string) =>
    unwrap(api.POST("/api/v1/memory/sources/{id}/again", { params: { path: { id } } })),
  );
}

/** What Bragnan proposes to put together or to forget (ADR-0191). */
export function useTidying() {
  return useQuery({
    queryKey: memoryKeys.tidy,
    queryFn: () => unwrap(api.GET("/api/v1/memory/tidy")),
    refetchInterval: (q) => (q.state.data?.looking ? 3000 : false),
  });
}

export function useLookOverMemory() {
  return useMemoryMutation(() => unwrap(api.POST("/api/v1/memory/tidy")));
}

export function useAnswerTidying() {
  return useMemoryMutation(({ id, ...body }: { id: string; accept: boolean; content?: string }) =>
    unwrap(api.POST("/api/v1/memory/tidy/{id}", { params: { path: { id } }, body })),
  );
}

export function useUndoTidying() {
  return useMemoryMutation((id: string) =>
    unwrap(api.POST("/api/v1/memory/tidy/{id}/undo", { params: { path: { id } } })),
  );
}

/** What Bragnan found when it read again what the person wrote during the day (ADR-0256). */
export function useFinds() {
  return useQuery({
    queryKey: memoryKeys.finds,
    queryFn: () => unwrap(api.GET("/api/v1/memory/finds")),
    refetchInterval: (q) => (q.state.data?.looking ? 3000 : false),
  });
}

export function useReadDayAgain() {
  return useMemoryMutation(() => unwrap(api.POST("/api/v1/memory/finds")));
}

export function useAnswerFind() {
  return useMemoryMutation(({ id, ...body }: { id: string; accept: boolean; content?: string }) =>
    unwrap(api.POST("/api/v1/memory/finds/{id}", { params: { path: { id } }, body })),
  );
}

export function useUndoFind() {
  return useMemoryMutation((id: string) =>
    unwrap(api.POST("/api/v1/memory/finds/{id}/undo", { params: { path: { id } } })),
  );
}

/** Folders of the person's drives kept in their memory (ADR-0190). */
export function useKeptFolders() {
  const qc = useQueryClient();
  const folders = useQuery({
    queryKey: memoryKeys.folders,
    queryFn: () => unwrap(api.GET("/api/v1/memory/folders")),
    // They are read in the background, a few documents at a time: one just chosen at once, the rest of a large one
    // every few minutes.
    refetchInterval: (q) => {
      const reading = q.state.data?.folders.filter((f) => !f.stopped && !f.error) ?? [];
      if (reading.some((f) => !f.seen_at)) return 2_000;
      return reading.some((f) => f.waiting > 0) ? 15_000 : false;
    },
  });
  // What a folder brought or took away is in the lists beside it too.
  const documents = folders.data?.folders.reduce((n, f) => n + f.documents, 0);
  const shown = useRef(documents);
  useEffect(() => {
    if (shown.current !== undefined && documents !== shown.current)
      void qc.invalidateQueries({
        queryKey: memoryKeys.all,
        predicate: (q) => q.queryKey[1] !== memoryKeys.folders[1],
      });
    shown.current = documents;
  }, [documents, qc]);
  return folders;
}

export function useAddKeptFolder() {
  return useMemoryMutation((body: Schemas["AddMemoryFolder"]) =>
    unwrap(api.POST("/api/v1/memory/folders", { body })),
  );
}

/** Looks at a folder now, also one that failed too many times. */
export function useCheckKeptFolder() {
  const qc = useQueryClient();
  return useMemoryMutation(async (id: string) => {
    const folder = await unwrap(api.POST("/api/v1/memory/folders/{id}/check", { params: { path: { id } } }));
    // It is looked at in the background: what was found is there a moment later.
    window.setTimeout(() => void qc.invalidateQueries({ queryKey: memoryKeys.folders }), 4_000);
    return folder;
  });
}

export function useRemoveKeptFolder() {
  return useMemoryMutation(({ id, forget }: { id: string; forget: boolean }) =>
    unwrap(api.DELETE("/api/v1/memory/folders/{id}", { params: { path: { id }, query: { forget } } })),
  );
}

/** Shares a document with a space (read only for its other members), or makes it private again. */
export function useShareSource() {
  return useMemoryMutation(
    ({ id, shared, workspace_id }: { id: string; shared: boolean; workspace_id?: string }) =>
      unwrap(
        api.PUT("/api/v1/memory/sources/{id}/shared", {
          params: { path: { id } },
          body: { shared, workspace_id: shared ? workspace_id : undefined },
        }),
      ),
  );
}

// ── Knowledge base of a space (ADR-0073) ────────────────────────────────────

export const knowledgeKeys = {
  all: ["knowledge"] as const,
  base: (ws: string) => ["knowledge", ws] as const,
  search: (ws: string, q: string) => ["knowledge", ws, "search", q] as const,
};

function useKnowledgeMutation<TVars, TOut>(fn: (v: TVars) => Promise<TOut>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => void qc.invalidateQueries({ queryKey: knowledgeKeys.all }),
  });
}

export function useKnowledgeBase(workspace: string | null) {
  return useQuery({
    queryKey: knowledgeKeys.base(workspace ?? ""),
    enabled: !!workspace,
    queryFn: () =>
      unwrap(api.GET("/api/v1/workspaces/{id}/knowledge", { params: { path: { id: workspace ?? "" } } })),
    // Documents are indexed in the background: poll while some are pending.
    refetchInterval: (q) => (q.state.data?.documents.some((s) => s.status === "pending") ? 2000 : false),
  });
}

export function useAddKnowledge(workspace: string) {
  return useKnowledgeMutation((file: File) =>
    unwrap(
      api.POST("/api/v1/workspaces/{id}/knowledge/upload", {
        params: { path: { id: workspace }, query: { file_name: file.name } },
        body: file as unknown as number[],
        bodySerializer: (b: unknown) => b as BodyInit,
        headers: { "content-type": file.type || "application/octet-stream" },
      }),
    ),
  );
}

export function useRemoveKnowledge(workspace: string) {
  return useKnowledgeMutation((id: string) =>
    unwrap(
      api.DELETE("/api/v1/workspaces/{id}/knowledge/{source_id}", {
        params: { path: { id: workspace, source_id: id } },
      }),
    ),
  );
}

export function useSearchKnowledge(workspace: string, q: string) {
  return useQuery({
    queryKey: knowledgeKeys.search(workspace, q),
    enabled: q.trim().length >= 2,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/workspaces/{id}/knowledge/search", {
          params: { path: { id: workspace }, query: { q: q.trim() } },
        }),
      ),
  });
}

// ── Accounts and audit log (instance administrators) ────────────────────────

export const adminKeys = {
  accounts: ["admin", "accounts"] as const,
  roles: ["admin", "roles"] as const,
  audit: (filter: object) => ["admin", "audit", filter] as const,
  auditActions: ["admin", "audit", "actions"] as const,
};

export function useAccounts() {
  return useQuery({
    queryKey: adminKeys.accounts,
    queryFn: () => unwrap(api.GET("/api/v1/admin/users")),
  });
}

export function useSetAccountActive() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, active }: { id: string; active: boolean }) =>
      active
        ? unwrap(api.POST("/api/v1/admin/users/{id}/reactivate", { params: { path: { id } } }))
        : unwrap(api.POST("/api/v1/admin/users/{id}/deactivate", { params: { path: { id } } })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: adminKeys.accounts });
      void qc.invalidateQueries({ queryKey: ["admin", "audit"] });
    },
  });
}

/** The roles of the instance (ADR-0096), for those who manage people or roles. */
export function useRoles(enabled = true) {
  return useQuery({
    queryKey: adminKeys.roles,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/admin/roles")),
  });
}

/** A change of a role or of who has it: the accounts, the log and one's own rights follow. */
function rolesChanged(qc: ReturnType<typeof useQueryClient>) {
  void qc.invalidateQueries({ queryKey: adminKeys.roles });
  void qc.invalidateQueries({ queryKey: adminKeys.accounts });
  void qc.invalidateQueries({ queryKey: ["admin", "audit"] });
}

export function useSaveRole() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, body }: { id: string | null; body: Schemas["RoleInput"] }) =>
      id
        ? unwrap(api.PUT("/api/v1/admin/roles/{id}", { params: { path: { id } }, body }))
        : unwrap(api.POST("/api/v1/admin/roles", { body })),
    onSuccess: () => rolesChanged(qc),
  });
}

export function useDeleteRole() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/admin/roles/{id}", { params: { path: { id } } })),
    onSuccess: () => rolesChanged(qc),
  });
}

export function useSetAccountRole() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, role_id }: { id: string; role_id: string }) =>
      unwrap(api.PUT("/api/v1/admin/users/{id}/role", { params: { path: { id } }, body: { role_id } })),
    onSuccess: () => rolesChanged(qc),
  });
}

export type AuditFilter = { action?: string; actor_id?: string; outcome?: string; since?: string };

export function useAuditLog(filter: AuditFilter) {
  return useInfiniteQuery({
    queryKey: adminKeys.audit(filter),
    initialPageParam: undefined as number | undefined,
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/v1/admin/audit", { params: { query: { ...filter, before: pageParam, limit: 50 } } }),
      ),
    getNextPageParam: (last) => last.next ?? undefined,
  });
}

export function useAuditActions() {
  return useQuery({
    queryKey: adminKeys.auditActions,
    queryFn: () => unwrap(api.GET("/api/v1/admin/audit/actions")),
  });
}

export function useSourceChunks(id: string | null) {
  return useQuery({
    queryKey: memoryKeys.chunks(id ?? ""),
    enabled: !!id,
    queryFn: () =>
      unwrap(api.GET("/api/v1/memory/sources/{id}/chunks", { params: { path: { id: id ?? "" } } })),
  });
}

export function useGraph(center: string | null, kinds: string[], depth = 2) {
  const k = kinds.join(",");
  return useQuery({
    queryKey: memoryKeys.graph(center, k, depth),
    placeholderData: (prev) => prev,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/memory/graph", {
          params: { query: { center: center ?? undefined, kinds: k || undefined, depth, limit: 150 } },
        }),
      ),
  });
}

/** Everything the home screen shows around the sphere: the heaviest nodes of the memory graph. */
export function useUniverse() {
  return useQuery({
    queryKey: memoryKeys.universe,
    staleTime: 60_000,
    placeholderData: (prev) => prev,
    queryFn: () => unwrap(api.GET("/api/v1/memory/graph", { params: { query: { depth: 2, limit: 400 } } })),
  });
}

export function usePeople(q: string) {
  return useQuery({
    queryKey: memoryKeys.people(q),
    queryFn: () => unwrap(api.GET("/api/v1/people", { params: { query: { q: q || undefined } } })),
  });
}

export type PersonInput = {
  name?: string;
  relationship?: string | null;
  nickname?: string | null;
  notes?: string | null;
  birthday?: { day: number; month: number; year?: number | null } | null;
  remind_birthday?: boolean;
  /** Their own card. */
  is_self?: boolean;
};

export function useCreatePerson() {
  return useMemoryMutation((body: PersonInput) => unwrap(api.POST("/api/v1/people", { body })));
}

export function useUpdatePerson() {
  return useMemoryMutation(({ id, ...body }: PersonInput & { id: string }) =>
    unwrap(api.PATCH("/api/v1/people/{id}", { params: { path: { id } }, body })),
  );
}

export function usePeopleDuplicates() {
  return useQuery({
    queryKey: memoryKeys.duplicates,
    queryFn: () => unwrap(api.GET("/api/v1/people/duplicates")),
  });
}

export function useMergePerson() {
  return useMemoryMutation(({ keep, drop }: { keep: string; drop: string }) =>
    unwrap(api.POST("/api/v1/people/{id}/merge", { params: { path: { id: keep } }, body: { drop } })),
  );
}

export function useBirthdays() {
  return useQuery({
    queryKey: memoryKeys.birthdays,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/people/birthdays", { params: { query: { days: 60 } } })),
  });
}

export function useImportMemory() {
  return useMemoryMutation((body: unknown) =>
    unwrap(api.POST("/api/v1/memory/import", { body: body as never })),
  );
}

/** How memory search finds meaning; asked again while a model downloads or texts are indexed. */
export function useEmbeddingSettings(enabled: boolean) {
  return useQuery({
    queryKey: memoryKeys.embeddings,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/admin/embeddings")),
    refetchInterval: (q) => pollEvery(q.state.data),
  });
}

/** Asks the worker to download a model of the catalog (ADR-0062). */
export function useInstallEmbeddingModel() {
  return useMemoryMutation((id: string) =>
    unwrap(api.POST("/api/v1/admin/embeddings/models/{id}", { params: { path: { id } } })),
  );
}

export function useCancelEmbeddingModel() {
  return useMemoryMutation((id: string) =>
    unwrap(api.POST("/api/v1/admin/embeddings/models/{id}/cancel", { params: { path: { id } } })),
  );
}

export function useRemoveEmbeddingModel() {
  return useMemoryMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/admin/embeddings/models/{id}", { params: { path: { id } } })),
  );
}

export function useSetEmbeddingSettings() {
  return useMemoryMutation(
    (body: { mode: string; provider_id?: string | null; model?: string | null; allow_remote: boolean }) =>
      unwrap(api.PUT("/api/v1/admin/embeddings", { body })),
  );
}

// ── Tasks (T-001) ────────────────────────────────────────────────────────────

export const taskKeys = {
  all: ["tasks"] as const,
  list: (q: TaskQuery) => ["tasks", "list", q] as const,
  detail: (id: string) => ["tasks", "detail", id] as const,
  events: (id: string) => ["tasks", "events", id] as const,
  lists: (archived: boolean) => ["tasks", "lists", archived] as const,
  labels: ["tasks", "labels"] as const,
  assignables: ["tasks", "assignables"] as const,
};

export type TaskQuery = {
  place?: "inbox" | "list" | "subtasks" | "all";
  list_id?: string;
  parent_id?: string;
  status?: string;
  label_id?: string;
  assignee?: string;
  review?: boolean;
  q?: string;
  sort?: "position" | "due" | "priority" | "updated";
  due_before?: string;
  due_after?: string;
};

export function useTasks(q: TaskQuery) {
  return useQuery({
    queryKey: taskKeys.list(q),
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/tasks", { params: { query: q } })),
  });
}

/** Between two looks at a task Bragnan is doing by itself. */
const TASK_WORK_MS = 5_000;

export function useTask(id: string | null) {
  return useQuery({
    queryKey: taskKeys.detail(id ?? ""),
    enabled: !!id,
    // While Bragnan does it by itself, or is about to, where it stands is followed.
    refetchInterval: (q) =>
      ["waiting", "working"].includes(q.state.data?.alone?.state ?? "") ? TASK_WORK_MS : false,
    queryFn: () => unwrap(api.GET("/api/v1/tasks/{id}", { params: { path: { id: id ?? "" } } })),
  });
}

export function useTaskEvents(id: string | null) {
  return useQuery({
    queryKey: taskKeys.events(id ?? ""),
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/tasks/{id}/events", { params: { path: { id: id ?? "" } } })),
  });
}

export function useTaskLists(archived = false) {
  return useQuery({
    queryKey: taskKeys.lists(archived),
    queryFn: () => unwrap(api.GET("/api/v1/task-lists", { params: { query: { archived } } })),
  });
}

export function useTaskLabels() {
  return useQuery({ queryKey: taskKeys.labels, queryFn: () => unwrap(api.GET("/api/v1/task-labels")) });
}

export function useAssignables() {
  return useQuery({
    queryKey: taskKeys.assignables,
    queryFn: () => unwrap(api.GET("/api/v1/tasks/assignables")),
    staleTime: 60_000,
  });
}

function useTaskMutation<TVars, TOut>(fn: (v: TVars) => Promise<TOut>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: taskKeys.all });
      void qc.invalidateQueries({ queryKey: inboxKeys.all });
    },
  });
}

export type TaskInput = {
  title?: string;
  workspace_id?: string;
  notes?: string | null;
  status?: "todo" | "in_progress" | "done" | "cancelled";
  priority?: number;
  due?: string | null;
  /** How often it comes back once done; nothing: it does not. */
  repeat?: Schemas["TaskRepeat"] | null;
  progress?: number;
  list_id?: string | null;
  parent_id?: string | null;
  assignee_user_id?: string | null;
  assignee_agent?: boolean;
  /** When Bragnan begins it by itself, once left to it. */
  start?: Schemas["TaskStart"];
  position?: number;
  label_ids?: string[];
  needs_review?: boolean;
};

export function useCreateTask() {
  return useTaskMutation((body: TaskInput) => unwrap(api.POST("/api/v1/tasks", { body })));
}

export function useUpdateTask() {
  return useTaskMutation(({ id, ...body }: TaskInput & { id: string }) =>
    unwrap(api.PATCH("/api/v1/tasks/{id}", { params: { path: { id } }, body })),
  );
}

export function useDeleteTask() {
  return useTaskMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/tasks/{id}", { params: { path: { id } } })),
  );
}

/** Bragnan does the task by itself, or does it again (ADR-0163). */
export function useStartTaskWork() {
  return useTaskMutation(({ id, start }: { id: string; start: Schemas["TaskStart"] }) =>
    unwrap(api.POST("/api/v1/tasks/{id}/work", { params: { path: { id } }, body: { start } })),
  );
}

export function useStopTaskWork() {
  return useTaskMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/tasks/{id}/work", { params: { path: { id } } })),
  );
}

export function useAddDependency() {
  return useTaskMutation(({ id, depends_on }: { id: string; depends_on: string }) =>
    unwrap(api.POST("/api/v1/tasks/{id}/dependencies", { params: { path: { id } }, body: { depends_on } })),
  );
}

export function useRemoveDependency() {
  return useTaskMutation(({ id, depends_on }: { id: string; depends_on: string }) =>
    unwrap(
      api.DELETE("/api/v1/tasks/{id}/dependencies/{depends_on}", { params: { path: { id, depends_on } } }),
    ),
  );
}

export function useAddTaskLink() {
  return useTaskMutation(({ id, url, title }: { id: string; url: string; title?: string }) =>
    unwrap(
      api.POST("/api/v1/tasks/{id}/links", {
        params: { path: { id } },
        body: { kind: "url", url, title: title || undefined },
      }),
    ),
  );
}

export function useRemoveTaskLink() {
  return useTaskMutation(({ id, link_id }: { id: string; link_id: string }) =>
    unwrap(api.DELETE("/api/v1/tasks/{id}/links/{link_id}", { params: { path: { id, link_id } } })),
  );
}

export function useAddReminder() {
  return useTaskMutation(({ id, remind_at }: { id: string; remind_at: string }) =>
    unwrap(api.POST("/api/v1/tasks/{id}/reminders", { params: { path: { id } }, body: { remind_at } })),
  );
}

export function useRemoveReminder() {
  return useTaskMutation(({ id, reminder_id }: { id: string; reminder_id: string }) =>
    unwrap(
      api.DELETE("/api/v1/tasks/{id}/reminders/{reminder_id}", { params: { path: { id, reminder_id } } }),
    ),
  );
}

export type TaskListInput = {
  name?: string;
  kind?: "list" | "project";
  description?: string | null;
  color?: string;
  archived?: boolean;
  workspace_id?: string;
};

export function useCreateTaskList() {
  return useTaskMutation((body: TaskListInput) => unwrap(api.POST("/api/v1/task-lists", { body })));
}

export function useUpdateTaskList() {
  return useTaskMutation(({ id, ...body }: TaskListInput & { id: string }) =>
    unwrap(api.PATCH("/api/v1/task-lists/{id}", { params: { path: { id } }, body: body as never })),
  );
}

export function useDeleteTaskList() {
  return useTaskMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/task-lists/{id}", { params: { path: { id } } })),
  );
}

export function useCreateTaskLabel() {
  return useTaskMutation((body: { name: string; color?: string; workspace_id?: string }) =>
    unwrap(api.POST("/api/v1/task-labels", { body })),
  );
}

export function useDeleteTaskLabel() {
  return useTaskMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/task-labels/{id}", { params: { path: { id } } })),
  );
}

// ── Notifications (T-003) ────────────────────────────────────────────────────

/** How well this server could run local models (the setup assistant's recommendation). */
export function useHardware() {
  return useQuery({
    queryKey: ["setup", "hardware"],
    queryFn: () => unwrap(api.GET("/api/v1/setup/hardware")),
    staleTime: Infinity,
  });
}

export function useInboxCount() {
  return useQuery({
    queryKey: inboxKeys.count,
    queryFn: () => unwrap(api.GET("/api/v1/notifications/count")),
    refetchInterval: LIVE_REREAD_MS,
    refetchIntervalInBackground: false,
  });
}

export function useInbox(enabled: boolean) {
  return useQuery({
    queryKey: inboxKeys.list,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/notifications", { params: { query: { limit: 50 } } })),
  });
}

export function useMarkRead() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (ids?: string[]) => unwrap(api.POST("/api/v1/notifications/read", { body: { ids } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: inboxKeys.all }),
  });
}

export function useDeleteNotification() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/notifications/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: inboxKeys.all }),
  });
}

/** Whether one thing that waits for the person is said again (ADR-0224). */
export function useRemindNotification() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, on }: { id: string; on: boolean }) =>
      unwrap(api.POST("/api/v1/notifications/{id}/reminders", { params: { path: { id } }, body: { on } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: inboxKeys.all }),
  });
}

// ── Subjects and reminders (ADR-0068) ─────────────────────────────────────────

export type Subject = Schemas["Subject"];
export type SubjectDelivery = Schemas["SubjectDelivery"];
export type PersonalReminder = Schemas["PersonalReminder"];
export type ReminderRepeat = Schemas["ReminderRepeat"];
export type NewPersonalReminder = Schemas["NewPersonalReminder"];

/** The inbox grouped by subject, the most recent first. */
export function useSubjects(enabled: boolean) {
  return useQuery({
    queryKey: inboxKeys.subjects,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/subjects")),
    refetchInterval: LIVE_REREAD_MS,
    refetchIntervalInBackground: false,
  });
}

/** The messages of one subject. */
export function useSubjectInbox(id: string | null) {
  return useQuery({
    queryKey: inboxKeys.subject(id ?? ""),
    enabled: !!id,
    queryFn: () =>
      unwrap(api.GET("/api/v1/notifications", { params: { query: { subject: id!, limit: 100 } } })),
  });
}

export function useSetSubjectDelivery() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({
      id,
      delivery,
      digest_hour,
    }: {
      id: string;
      delivery: SubjectDelivery;
      digest_hour?: number;
    }) =>
      unwrap(
        api.PATCH("/api/v1/subjects/{id}", {
          params: { path: { id } },
          body: { delivery, digest_hour },
        }),
      ),
    onSuccess: () => qc.invalidateQueries({ queryKey: inboxKeys.all }),
  });
}

export function useMarkSubjectRead() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/subjects/{id}/read", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: inboxKeys.all }),
  });
}

export function useReminders(enabled: boolean) {
  return useQuery({
    queryKey: inboxKeys.reminders,
    enabled,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/reminders")),
  });
}

export function useCreateReminder() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: NewPersonalReminder) => unwrap(api.POST("/api/v1/reminders", { body })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: inboxKeys.reminders });
      void qc.invalidateQueries({ queryKey: inboxKeys.subjects });
      void qc.invalidateQueries({ queryKey: ["automations"] });
    },
  });
}

export function useDeleteReminder() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/reminders/{id}", { params: { path: { id } } })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: inboxKeys.reminders });
      void qc.invalidateQueries({ queryKey: ["automations"] });
    },
  });
}

export type NotificationSettings = Schemas["NotificationSettings"];

export const notificationKeys = {
  settings: ["notification-settings"] as const,
  devices: ["notification-devices"] as const,
  deliveries: (id: string) => ["notification-deliveries", id] as const,
};

/** A device added or removed also changes what can reach the person (`reach`). */
function useDevicesChanged() {
  const qc = useQueryClient();
  return () =>
    Promise.all([
      qc.invalidateQueries({ queryKey: notificationKeys.devices }),
      qc.invalidateQueries({ queryKey: notificationKeys.settings }),
    ]);
}

export function useNotificationSettings() {
  return useQuery({
    queryKey: notificationKeys.settings,
    queryFn: () => unwrap(api.GET("/api/v1/notifications/settings")),
  });
}

export function useSaveNotificationSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: NotificationSettings) => unwrap(api.PUT("/api/v1/notifications/settings", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: notificationKeys.settings }),
  });
}

export function usePushDevices() {
  return useQuery({
    queryKey: notificationKeys.devices,
    queryFn: () => unwrap(api.GET("/api/v1/notifications/devices")),
  });
}

export function useAddPushDevice() {
  const changed = useDevicesChanged();
  return useMutation({
    mutationFn: (body: { endpoint: string; p256dh: string; auth: string; label?: string }) =>
      unwrap(api.POST("/api/v1/notifications/devices", { body })),
    onSuccess: changed,
  });
}

export function useDeletePushDevice() {
  const changed = useDevicesChanged();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/notifications/devices/{id}", { params: { path: { id } } })),
    onSuccess: changed,
  });
}

export function useForgetPushDevice() {
  const changed = useDevicesChanged();
  return useMutation({
    mutationFn: (endpoint: string) =>
      unwrap(api.POST("/api/v1/notifications/devices/forget", { body: { endpoint } })),
    onSuccess: changed,
  });
}

export function useSendTestNotification() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/notifications/test")),
    onSuccess: (sent) => {
      qc.setQueryData(notificationKeys.deliveries(sent.id), sent.deliveries);
      return qc.invalidateQueries({ queryKey: inboxKeys.all });
    },
  });
}

/** What became of a notification, asked every second until the worker is done or `waiting` ends. */
export function useNotificationDeliveries(id: string | undefined, waiting: boolean) {
  return useQuery({
    queryKey: notificationKeys.deliveries(id ?? ""),
    enabled: !!id,
    queryFn: () =>
      unwrap(api.GET("/api/v1/notifications/{id}/deliveries", { params: { path: { id: id! } } })),
    refetchInterval: (q) => (waiting && !finished(q.state.data ?? []) ? 1_000 : false),
    // A push takes the focus away from the page that waits for it.
    refetchIntervalInBackground: true,
  });
}

// ── Outgoing email (administrators) ──────────────────────────────────────────

export type OutgoingEmailAccount = Schemas["OutgoingEmailAccount"];
export type OutgoingEmailInput = Schemas["OutgoingEmailInput"];

const outgoingKey = ["outgoing-email"] as const;

export function useOutgoingEmail(enabled = true) {
  return useQuery({
    queryKey: outgoingKey,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/admin/outgoing-email")),
  });
}

function useOutgoingChanged() {
  const qc = useQueryClient();
  return (now: Schemas["OutgoingEmail"]) => {
    qc.setQueryData(outgoingKey, now);
    return Promise.all([
      qc.invalidateQueries({ queryKey: notificationKeys.settings }),
      qc.invalidateQueries({ queryKey: ["health"] }),
    ]);
  };
}

export function useSaveOutgoingEmail() {
  const changed = useOutgoingChanged();
  return useMutation({
    mutationFn: (body: OutgoingEmailInput) => unwrap(api.PUT("/api/v1/admin/outgoing-email", { body })),
    onSuccess: changed,
  });
}

export function useRemoveOutgoingEmail() {
  const changed = useOutgoingChanged();
  return useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/admin/outgoing-email")),
    onSuccess: changed,
  });
}

export function useTestOutgoingEmail() {
  return useMutation({ mutationFn: () => unwrap(api.POST("/api/v1/admin/outgoing-email/test")) });
}

// ── Settings of the instance (administrators, ADR-0083) ─────────────────────

export type InstanceSettings = Schemas["InstanceSettings"];
export type InstanceSetting = Schemas["InstanceSetting"];
export type InstanceSettingField = Schemas["InstanceSettingField"];

const instanceSettingsKey = ["instance-settings"] as const;

export function useInstanceSettings(enabled = true) {
  return useQuery({
    queryKey: instanceSettingsKey,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/admin/settings")),
  });
}

/** A setting changes what other screens offer (a sign-in, a chat app, a limit): they are asked again. */
function useInstanceSettingsChanged() {
  const qc = useQueryClient();
  return (now: InstanceSettings) => {
    qc.setQueryData(instanceSettingsKey, now);
    void qc.invalidateQueries({ predicate: (q) => q.queryKey[0] !== instanceSettingsKey[0] });
  };
}

export function useSaveInstanceSetting() {
  const changed = useInstanceSettingsChanged();
  return useMutation({
    mutationFn: ({ unit, ...body }: { unit: string } & Schemas["InstanceSettingInput"]) =>
      unwrap(api.PUT("/api/v1/admin/settings/{unit}", { params: { path: { unit } }, body })),
    onSuccess: changed,
  });
}

const signInProtectionKey = ["sign-in-protection"] as const;

/** Who waits before signing in again, and what was refused (ADR-0278). It is in the memory of the server: nothing tells of it. */
export function useSignInProtection() {
  return useQuery({
    queryKey: signInProtectionKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/sign-in-protection")),
    refetchInterval: LIVE_REREAD_MS,
  });
}

export function useLetSignIn() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/admin/sign-in-protection/held/{id}", { params: { path: { id } } })),
    // Also when it was no longer waiting.
    onSettled: () => qc.invalidateQueries({ queryKey: signInProtectionKey }),
  });
}

/** Tries the check against robots with what is typed, and saves nothing. */
export function useTryRobotCheck() {
  return useMutation({
    mutationFn: (body: Schemas["RobotCheckTry"]) =>
      unwrap(api.POST("/api/v1/admin/sign-in-protection/try", { body })),
  });
}

/** Starts linking the Signal service to a phone: the address of the code to scan (ADR-0104). */
export function useStartSignalLink() {
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/admin/settings/signal/link")),
  });
}

/** Waits for the phone to scan the code; then the service speaks as its account. */
export function useFinishSignalLink() {
  return useMutation({
    mutationFn: (uri: string) =>
      unwrap(api.POST("/api/v1/admin/settings/signal/link/finish", { body: { uri } })),
  });
}

export function useRemoveInstanceSetting() {
  const changed = useInstanceSettingsChanged();
  return useMutation({
    mutationFn: ({ unit, password }: { unit: string; password: string | null }) =>
      unwrap(api.DELETE("/api/v1/admin/settings/{unit}", { params: { path: { unit } }, body: { password } })),
    onSuccess: changed,
  });
}

// ── Automations (T-002) ─────────────────────────────────────────────────────

export type Automation = Schemas["Automation"];
export type AutomationDefinition = Schemas["AutomationDefinition"];
export type AutomationRun = Schemas["AutomationRun"];
export type AutomationPreview = Schemas["AutomationPreview"];

export const automationKeys = {
  all: ["automations"] as const,
  runs: (id: string) => ["automations", id, "runs"] as const,
};

export function useAutomations(enabled = true) {
  return useQuery({
    queryKey: automationKeys.all,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/automations")),
    refetchInterval: LIVE_REREAD_MS,
  });
}

export type MorningBrief = Schemas["MorningBrief"];

const briefKey = [...automationKeys.all, "brief"] as const;

/** The morning brief of the person signed in (ADR-0159): an automation of its own kind. */
export function useBrief() {
  return useQuery({ queryKey: briefKey, queryFn: () => unwrap(api.GET("/api/v1/me/brief")) });
}

export function useSetBrief() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["NewMorningBrief"]) => unwrap(api.PUT("/api/v1/me/brief", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

export function useRemoveBrief() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/me/brief")),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

/** Planned runs of active automations between two instants (at most 62 days apart). */
export function useAutomationCalendar(from: string, to: string) {
  return useQuery({
    queryKey: [...automationKeys.all, "calendar", from, to],
    queryFn: () => unwrap(api.GET("/api/v1/automations/calendar", { params: { query: { from, to } } })),
  });
}

export function useAutomationRuns(id: string | null) {
  return useQuery({
    queryKey: automationKeys.runs(id ?? ""),
    enabled: !!id,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/automations/{id}/runs", {
          params: { path: { id: id ?? "" }, query: { limit: 30 } },
        }),
      ),
  });
}

export function usePreviewAutomation() {
  return useMutation({
    mutationFn: (body: AutomationDefinition) => unwrap(api.POST("/api/v1/automations/preview", { body })),
  });
}

export function useSaveAutomation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, body }: { id: string | null; body: AutomationDefinition }) =>
      id
        ? unwrap(api.PUT("/api/v1/automations/{id}", { params: { path: { id } }, body }))
        : unwrap(api.POST("/api/v1/automations", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

export function useDeleteAutomation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/automations/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

export function useSetAutomationPaused() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, paused }: { id: string; paused: boolean }) =>
      unwrap(api.PUT("/api/v1/automations/{id}/paused", { params: { path: { id } }, body: { paused } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

/** Whether it goes on past the limits the instance sets for one request (ADR-0244). */
export function useSetAutomationPastLimits() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, on }: { id: string; on: boolean }) =>
      unwrap(
        api.PUT("/api/v1/automations/{id}/past-limits", {
          params: { path: { id } },
          body: { past_limits: on },
        }),
      ),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

/** How the person wants the work done each time its program wakes Bragnan (ADR-0296). */
export function useSetAutomationRules() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, rules }: { id: string; rules: string | null }) =>
      unwrap(api.PUT("/api/v1/automations/{id}/rules", { params: { path: { id } }, body: { rules } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

/** Puts automations in the morning brief, or keeps them apart (ADR-0250). */
export function useSetAutomationsInBrief() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async ({ ids, told }: { ids: string[]; told: boolean }) => {
      for (const id of ids) {
        await unwrap(
          api.PUT("/api/v1/automations/{id}/in-brief", {
            params: { path: { id } },
            body: { in_brief: told },
          }),
        );
      }
    },
    // Some may be done when one is refused.
    onSettled: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

export function useRunAutomation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/automations/{id}/run", { params: { path: { id } } })),
    // Its history, and the widget of a page that shows its last text.
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

/** Asks the assistant to repair or change an automation (ADR-0187): a request of its own, shown like any other. */
export function useAskAboutAutomation() {
  return useMutation({
    mutationFn: ({ id, text }: { id: string; text: string }) =>
      unwrap(api.POST("/api/v1/automations/{id}/ask", { params: { path: { id } }, body: { text } })),
  });
}

export type AutomationSignIn = Schemas["AutomationSignIn"];

const signInKeys = (id: string) => [...automationKeys.all, id, "sign-ins"] as const;

/** Saved logins an automation may use without asking, each on one site (ADR-0043). */
export function useAutomationSignIns(id: string) {
  return useQuery({
    queryKey: signInKeys(id),
    queryFn: () => unwrap(api.GET("/api/v1/automations/{id}/sign-ins", { params: { path: { id } } })),
  });
}

export function useAddAutomationSignIn(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { secret_id: string; site: string }) =>
      unwrap(api.POST("/api/v1/automations/{id}/sign-ins", { params: { path: { id } }, body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: signInKeys(id) }),
  });
}

export function useRemoveAutomationSignIn(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (signInId: string) =>
      unwrap(
        api.DELETE("/api/v1/automations/{id}/sign-ins/{sign_in_id}", {
          params: { path: { id, sign_in_id: signInId } },
        }),
      ),
    onSuccess: () => qc.invalidateQueries({ queryKey: signInKeys(id) }),
  });
}

export function useAutomationRunAction() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ runId, action }: { runId: string; action: "retry" | "cancel" | "now" }) => {
      const run = { params: { path: { run_id: runId } } };
      if (action === "now") return unwrap(api.POST("/api/v1/automations/runs/{run_id}/now", run));
      if (action === "cancel") return unwrap(api.POST("/api/v1/automations/runs/{run_id}/cancel", run));
      return unwrap(api.POST("/api/v1/automations/runs/{run_id}/retry", run));
    },
    onSuccess: (r) => qc.invalidateQueries({ queryKey: automationKeys.runs(r.automation_id) }),
  });
}

export type WebhookScheme = Schemas["WebhookScheme"];
export type WebhookCall = Schemas["WebhookDelivery"];

const webhookKey = (id: string) => [...automationKeys.all, id, "webhook"] as const;

/** How a service proves that it calls (ADR-0264); `secret`: the one it made itself. */
export function useRotateWebhookSecret() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, ...body }: { id: string; scheme: WebhookScheme; secret?: string }) =>
      unwrap(api.POST("/api/v1/automations/{id}/webhook-secret", { params: { path: { id } }, body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

/** The address of a webhook automation and its last calls. */
export function useWebhookCalls(id: string) {
  return useQuery({
    queryKey: webhookKey(id),
    queryFn: () => unwrap(api.GET("/api/v1/automations/{id}/webhook-calls", { params: { path: { id } } })),
    refetchInterval: LIVE_REREAD_MS,
  });
}

export function useTestWebhook(id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: string) =>
      unwrap(
        api.POST("/api/v1/automations/{id}/webhook-test", {
          params: { path: { id } },
          body: { body: body.trim() || null },
        }),
      ),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

// Script automations (ADR-0066): the program's versions, approved or declined by the person.
export type AutomationScript = Schemas["AutomationScript"];

const scriptKeys = (id: string) => [...automationKeys.all, id, "script"] as const;

export function useAutomationScripts(id: string | null) {
  return useQuery({
    queryKey: scriptKeys(id ?? ""),
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/automations/{id}/script", { params: { path: { id: id ?? "" } } })),
  });
}

export function useDecideAutomationScript() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async ({
      id,
      versionId,
      approve,
      always = false,
    }: {
      id: string;
      versionId: string;
      approve: boolean;
      /** The next versions run without asking, within what is approved. */
      always?: boolean;
    }) => {
      const path = { id, version_id: versionId };
      if (approve) {
        await unwrap(
          api.POST("/api/v1/automations/{id}/script/{version_id}/approve", {
            params: { path, query: { always } },
          }),
        );
      } else {
        await unwrap(api.POST("/api/v1/automations/{id}/script/{version_id}/reject", { params: { path } }));
      }
    },
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

/** The answer to a change Bragnan proposes for an automation (ADR-0194). */
export function useAnswerAutomationProposal() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, proposalId, accept }: { id: string; proposalId: string; accept: boolean }) =>
      unwrap(
        api.POST("/api/v1/automations/{id}/proposals/{proposal_id}", {
          params: { path: { id, proposal_id: proposalId } },
          body: { accept },
        }),
      ),
    // Refused because it no longer applies: the list shows how it is now.
    onSettled: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

/** The next versions of its program run without asking, or ask again. */
export function useSetAutomationScriptAlways() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, always }: { id: string; always: boolean }) =>
      unwrap(
        api.PUT("/api/v1/automations/{id}/script/always", { params: { path: { id } }, body: { always } }),
      ),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

export function useSetAutomationSchedule() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({
      id,
      ...body
    }: {
      id: string;
      schedule_kind: string;
      schedule: string;
      timezone?: string;
    }) => unwrap(api.PUT("/api/v1/automations/{id}/schedule", { params: { path: { id } }, body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: automationKeys.all }),
  });
}

// ── Files (S-001..S-003) ────────────────────────────────────────────────────

export type FileEntry = Schemas["FileEntry"];
export type Folder = Schemas["Folder"];
export type FolderListing = Schemas["FolderListing"];
export type FileVersion = Schemas["FileVersion"];
export type FileLink = Schemas["FileLink"];
export type StorageUsage = Schemas["StorageUsage"];
export type StorageBackend = Schemas["StorageBackend"];
export type NewS3Backend = Schemas["NewS3Backend"];
export type FileRule = Schemas["FileRule"];
export type FileRuleInput = Schemas["FileRuleInput"];
export type FileRulePreview = Schemas["FileRulePreview"];
export type FileSorting = Schemas["FileOrganizeAction"];
export type FileSortingDecision = Schemas["FileSortingDecision"];
export type ArrangeFiles = Schemas["ArrangeFiles"];
export type ArrangedFiles = Schemas["ArrangedFiles"];

export type FileQuery = {
  workspace_id?: string;
  folder_id?: string;
  q?: string;
  tag?: string;
  favorites?: boolean;
  /** The files changed last, wherever they are. */
  recent?: boolean;
  trash?: boolean;
};

export const fileKeys = {
  all: ["files"] as const,
  list: (q: FileQuery) => ["files", "list", q] as const,
  usage: ["files", "usage"] as const,
  versions: (id: string) => ["files", "versions", id] as const,
  links: (id: string) => ["files", "links", id] as const,
  notes: (id: string) => ["files", "notes", id] as const,
  everyComment: ["files", "comments"] as const,
  comments: (id: string) => ["files", "comments", id] as const,
  backends: ["storage-backends"] as const,
  rules: (ws?: string) => ["files", "rules", ws ?? ""] as const,
  sorting: (ws?: string) => ["files", "sorting", ws ?? ""] as const,
};

/** Where a file's bytes are served (same origin, so the session cookie applies). */
export function fileContentUrl(id: string, opts: { version?: number; download?: boolean } = {}): string {
  const q = new URLSearchParams();
  if (opts.version) q.set("version", String(opts.version));
  if (opts.download) q.set("download", "true");
  const s = q.toString();
  return `/api/v1/files/${id}/content${s ? `?${s}` : ""}`;
}

export const filesQuery = (q: FileQuery) => ({
  queryKey: fileKeys.list(q),
  queryFn: () => unwrap(api.GET("/api/v1/files", { params: { query: q } })),
});

/** The pictures taken on this day of earlier years (ADR-0304). */
export function useMemories(day: string) {
  return useQuery({
    queryKey: [...fileKeys.all, "on-this-day", day] as const,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/files/on-this-day", { params: { query: { day } } })),
  });
}

export function useFiles(q: FileQuery) {
  return useQuery({ ...filesQuery(q), refetchInterval: LIVE_REREAD_MS });
}

export function useFile(id: string | null) {
  return useQuery({
    queryKey: [...fileKeys.all, "one", id ?? ""] as const,
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}", { params: { path: { id: id ?? "" } } })),
  });
}

export function useFolders(workspace_id?: string) {
  return useQuery({
    queryKey: [...fileKeys.all, "folders", workspace_id ?? ""] as const,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/folders", { params: { query: { workspace_id } } })),
  });
}

export function useStorageUsage() {
  return useQuery({ queryKey: fileKeys.usage, queryFn: () => unwrap(api.GET("/api/v1/files/usage")) });
}

function useFilesMutation<A, R>(fn: (a: A) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => qc.invalidateQueries({ queryKey: fileKeys.all }),
  });
}

export function useCreateFolder() {
  return useFilesMutation((body: { name: string; parent_id?: string | null; workspace_id?: string | null }) =>
    unwrap(api.POST("/api/v1/folders", { body })),
  );
}

export function useUpdateFolder() {
  return useFilesMutation(({ id, ...body }: { id: string; name?: string; parent_id?: string | null }) =>
    unwrap(api.PATCH("/api/v1/folders/{id}", { params: { path: { id } }, body })),
  );
}

export function useTrashFolder() {
  return useFilesMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/folders/{id}", { params: { path: { id } } })),
  );
}

export function useRestoreFolder() {
  return useFilesMutation((id: string) =>
    unwrap(api.POST("/api/v1/folders/{id}/restore", { params: { path: { id } } })),
  );
}

export function useUpdateFile() {
  return useFilesMutation(
    ({ id, ...body }: { id: string; name?: string; folder_id?: string | null; tags?: string[] }) =>
      unwrap(api.PATCH("/api/v1/files/{id}", { params: { path: { id } }, body })),
  );
}

export function useSetFileFavorite() {
  return useFilesMutation(({ id, favorite }: { id: string; favorite: boolean }) =>
    unwrap(api.PUT("/api/v1/files/{id}/favorite", { params: { path: { id } }, body: { favorite } })),
  );
}

export function useSetFolderFavorite() {
  return useFilesMutation(({ id, favorite }: { id: string; favorite: boolean }) =>
    unwrap(api.PUT("/api/v1/folders/{id}/favorite", { params: { path: { id } }, body: { favorite } })),
  );
}

/** Several files and folders at once (ADR-0276). */
export function useArrangeFiles() {
  return useFilesGone((body: ArrangeFiles) => unwrap(api.POST("/api/v1/files/arrange", { body })));
}

export function useTrashFile() {
  return useFilesMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/files/{id}", { params: { path: { id } } })),
  );
}

export function useRestoreFile() {
  return useFilesMutation((id: string) =>
    unwrap(api.POST("/api/v1/files/{id}/restore", { params: { path: { id } } })),
  );
}

/** Files that are no more: the requests that were read say what came with them, and are read again. */
function useFilesGone<A, R>(fn: (a: A) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["runs", "request"] });
      return qc.invalidateQueries({ queryKey: fileKeys.all });
    },
  });
}

export function useDeleteFileForever() {
  return useFilesGone((id: string) =>
    unwrap(api.DELETE("/api/v1/files/{id}/forever", { params: { path: { id } } })),
  );
}

export function useEmptyTrash() {
  return useFilesGone((workspace_id?: string) =>
    unwrap(api.POST("/api/v1/files/trash/empty", { params: { query: { workspace_id } } })),
  );
}

/** What is remembered of a file that was deleted for good (ADR-0228). */
export function useGoneFile(id: string | undefined) {
  return useQuery({
    queryKey: [...fileKeys.all, "gone", id ?? ""] as const,
    enabled: !!id,
    retry: false,
    staleTime: Infinity,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}/gone", { params: { path: { id: id ?? "" } } })),
  });
}

/** The folders of what Bragnan makes and of what is sent to it, and how many files are in neither. */
export function useFilePlaces() {
  return useQuery({
    queryKey: [...fileKeys.all, "places"] as const,
    queryFn: () => unwrap(api.GET("/api/v1/files/places")),
  });
}

export function useTidyFiles() {
  return useFilesMutation(() => unwrap(api.POST("/api/v1/files/tidy")));
}

export function useFileVersions(id: string | null) {
  return useQuery({
    queryKey: fileKeys.versions(id ?? ""),
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}/versions", { params: { path: { id: id ?? "" } } })),
  });
}

export function useRestoreFileVersion() {
  return useFilesMutation(({ id, version }: { id: string; version: number }) =>
    unwrap(api.POST("/api/v1/files/{id}/versions/{version}/restore", { params: { path: { id, version } } })),
  );
}

export function useDeleteFileVersion() {
  return useFilesMutation(({ id, version }: { id: string; version: number }) =>
    unwrap(api.DELETE("/api/v1/files/{id}/versions/{version}", { params: { path: { id, version } } })),
  );
}

export function useFileLinks(id: string | null) {
  return useQuery({
    queryKey: fileKeys.links(id ?? ""),
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}/links", { params: { path: { id: id ?? "" } } })),
  });
}

export function useCreateFileLink() {
  return useFilesMutation(
    ({
      id,
      expires_in_hours,
      max_downloads,
    }: {
      id: string;
      expires_in_hours: number;
      max_downloads?: number | null;
    }) =>
      unwrap(
        api.POST("/api/v1/files/{id}/links", {
          params: { path: { id } },
          body: { expires_in_hours, max_downloads },
        }),
      ),
  );
}

export function useRevokeFileLink() {
  return useFilesMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/files/links/{id}", { params: { path: { id } } })),
  );
}

/** What a note names, and what names it (ADR-0218). */
export function useNoteLinks(id: string, enabled: boolean) {
  return useQuery({
    queryKey: fileKeys.notes(id),
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}/notes", { params: { path: { id } } })),
  });
}

/** Where a name written in a file leads: null when no file has it. */
export async function followNote(id: string, name: string) {
  const to = await unwrap(
    api.GET("/api/v1/files/{id}/notes/follow", { params: { path: { id }, query: { name } } }),
  );
  return to.file ?? null;
}

export type FileComment = Schemas["FileComment"];

export function useFileComments(id: string, enabled: boolean) {
  return useQuery({
    queryKey: fileKeys.comments(id),
    enabled,
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/files/{id}/comments", { params: { path: { id } } })),
  });
}

function useCommentMutation<A, R>(file: string, fn: (a: A) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSettled: () => qc.invalidateQueries({ queryKey: fileKeys.comments(file) }),
  });
}

export function useAddComment(file: string) {
  return useCommentMutation(file, (body: Schemas["NewFileComment"]) =>
    unwrap(api.POST("/api/v1/files/{id}/comments", { params: { path: { id: file } }, body })),
  );
}

export function useChangeComment(file: string) {
  return useCommentMutation(file, ({ id, ...body }: { id: string } & Schemas["FileCommentPatch"]) =>
    unwrap(api.PATCH("/api/v1/files/comments/{id}", { params: { path: { id } }, body })),
  );
}

export function useDeleteComment(file: string) {
  return useCommentMutation(file, (id: string) =>
    unwrap(api.DELETE("/api/v1/files/comments/{id}", { params: { path: { id } } })),
  );
}

export type UploadParams = {
  name: string;
  folder_id?: string;
  workspace_id?: string;
  replace?: string;
  /** Sent with a message: it goes to the folder of those (ADR-0228). */
  for_message?: boolean;
  /** With `replace`: the version this one was written from; refused when there is another by now. */
  base?: number;
};

function csrfToken(): string | undefined {
  const m = document.cookie.match(/(?:^|;\s*)bragnan_csrf=([^;]+)/);
  return m?.[1] ? decodeURIComponent(m[1]) : undefined;
}

/**
 * Uploads one file as the raw request body, reporting progress (0..1). XMLHttpRequest is used
 * because fetch cannot report upload progress.
 */
export function uploadFile(
  file: Blob,
  params: UploadParams,
  onProgress?: (fraction: number) => void,
  signal?: AbortSignal,
): Promise<FileEntry> {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) if (v) q.set(k, String(v));
  return sendFile<FileEntry>(`/api/v1/files/upload?${q.toString()}`, file, onProgress, signal);
}

/** Sends a file as the raw body of a request, with its progress (fetch cannot report it). */
function sendFile<T>(
  url: string,
  file: Blob,
  onProgress?: (fraction: number) => void,
  signal?: AbortSignal,
): Promise<T> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", url);
    xhr.withCredentials = true;
    xhr.setRequestHeader("content-type", "application/octet-stream");
    const csrf = csrfToken();
    if (csrf) xhr.setRequestHeader("x-csrf-token", csrf);
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) onProgress?.(e.loaded / e.total);
    };
    xhr.onload = () => {
      let body: unknown;
      try {
        body = xhr.responseText ? JSON.parse(xhr.responseText) : undefined;
      } catch {
        body = undefined;
      }
      if (xhr.status >= 200 && xhr.status < 300) resolve(body as T);
      else reject(new ApiError(xhr.status, body as ConstructorParameters<typeof ApiError>[1]));
    };
    xhr.onerror = () => reject(new ApiError(0, undefined));
    xhr.onabort = () => reject(new ApiError(0, undefined));
    signal?.addEventListener("abort", () => xhr.abort());
    xhr.send(file);
  });
}

export function useStorageBackends(enabled: boolean) {
  return useQuery({
    queryKey: fileKeys.backends,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/admin/storage")),
  });
}

function useBackendMutation<A, R>(fn: (a: A) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => qc.invalidateQueries({ queryKey: fileKeys.backends }),
  });
}

export function useCreateStorageBackend() {
  return useBackendMutation((body: NewS3Backend) => unwrap(api.POST("/api/v1/admin/storage", { body })));
}

export function useTestStorageBackend() {
  return useBackendMutation((id: string) =>
    unwrap(api.POST("/api/v1/admin/storage/{id}/test", { params: { path: { id } } })),
  );
}

export function useActivateStorageBackend() {
  return useBackendMutation((id: string) =>
    unwrap(api.PUT("/api/v1/admin/storage/{id}/active", { params: { path: { id } } })),
  );
}

export function useDeleteStorageBackend() {
  return useBackendMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/admin/storage/{id}", { params: { path: { id } } })),
  );
}

// ── Storage migrations (S-004) ──────────────────────────────────────────────

export type StorageMigration = Schemas["StorageMigration"];
export type StorageMigrationRequest = Schemas["StorageMigrationRequest"];
export type MigrationAction = Schemas["MigrationAction"];

const migrationKeys = { all: ["storage-migrations"] as const };

export function useStorageMigrations() {
  return useQuery({
    queryKey: migrationKeys.all,
    queryFn: () => unwrap(api.GET("/api/v1/admin/storage/migrations")),
    // Follow a copy in progress.
    refetchInterval: (q) => (q.state.data?.some((m) => m.status === "copying") ? 3_000 : false),
  });
}

export function usePreviewStorageMigration() {
  return useMutation({
    mutationFn: (body: StorageMigrationRequest) =>
      unwrap(api.POST("/api/v1/admin/storage/migrations/preview", { body })),
  });
}

export function useStartStorageMigration() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: StorageMigrationRequest) =>
      unwrap(api.POST("/api/v1/admin/storage/migrations", { body })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: migrationKeys.all });
      void qc.invalidateQueries({ queryKey: fileKeys.backends });
    },
  });
}

export function useMigrationAction() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, action }: { id: string; action: MigrationAction }) =>
      unwrap(
        api.POST("/api/v1/admin/storage/migrations/{id}/action", {
          params: { path: { id } },
          body: { action },
        }),
      ),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: migrationKeys.all });
      void qc.invalidateQueries({ queryKey: fileKeys.backends });
    },
  });
}

// ── Sorting rules (S-005) ───────────────────────────────────────────────────

export function useFileRules(workspace_id?: string) {
  return useQuery({
    queryKey: fileKeys.rules(workspace_id),
    queryFn: () => unwrap(api.GET("/api/v1/files/rules", { params: { query: { workspace_id } } })),
  });
}

/** Open suggestions and the latest moves. */
export function useFileSorting(workspace_id?: string) {
  return useQuery({
    queryKey: fileKeys.sorting(workspace_id),
    queryFn: () => unwrap(api.GET("/api/v1/files/sorting", { params: { query: { workspace_id } } })),
  });
}

export function useSaveFileRule() {
  return useFilesMutation(({ id, ...body }: FileRuleInput & { id?: string }) =>
    id
      ? unwrap(api.PUT("/api/v1/files/rules/{id}", { params: { path: { id } }, body }))
      : unwrap(api.POST("/api/v1/files/rules", { body })),
  );
}

export function useDeleteFileRule() {
  return useFilesMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/files/rules/{id}", { params: { path: { id } } })),
  );
}

export function useRunFileRule() {
  return useFilesMutation((id: string) =>
    unwrap(api.POST("/api/v1/files/rules/{id}/run", { params: { path: { id } } })),
  );
}

export function usePreviewFileRule() {
  return useMutation({
    mutationFn: (body: FileRuleInput) => unwrap(api.POST("/api/v1/files/rules/preview", { body })),
  });
}

export function useDecideFileSorting() {
  return useFilesMutation(({ id, decision }: { id: string; decision: FileSortingDecision }) =>
    unwrap(api.POST("/api/v1/files/sorting/{id}", { params: { path: { id } }, body: { decision } })),
  );
}

// ---- Health center (H-001)

export type HealthCheck = Schemas["HealthCheck"];

export function useHealth() {
  return useQuery({
    queryKey: ["health"],
    queryFn: () => unwrap(api.GET("/api/v1/health")),
    // Often while secrets are re-encrypted, so the check turns OK when it is done.
    refetchInterval: (q) =>
      q.state.data?.checks.some((c) => (c.facts as { rotating?: boolean } | null)?.rotating) ? 5000 : 60_000,
  });
}

/** Re-encrypts the secrets that still use an older master key, in the background. */
export function useRotateVaultKeys() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/admin/vault/rotate")),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["health"] }),
  });
}

/** Tries again what Bragnan stopped trying by itself, the code sandbox first (administrators). */
export function useRecheckHealth() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/admin/health/recheck")),
    onSettled: () => void qc.invalidateQueries({ queryKey: ["health"] }),
  });
}

/** Leaves a security check of the instance as it is, or takes that back (ADR-0198). */
export function useAcceptCheck() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, accepted }: { id: string; accepted: boolean }) =>
      unwrap(api.PUT("/api/v1/admin/health/checks/{id}", { params: { path: { id } }, body: { accepted } })),
    onSettled: () => qc.invalidateQueries({ queryKey: ["health"] }),
  });
}

/** Closes one's own tokens and devices that nothing used for months. */
export function useCloseIdleAccess() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/health/own-access/close")),
    onSettled: () => qc.invalidateQueries(),
  });
}

/** The redacted diagnostics document (administrators only), as text ready to save. */
export function useDiagnostics() {
  return useMutation({
    mutationFn: () => unwrap(api.GET("/api/v1/admin/diagnostics", { parseAs: "text" })),
  });
}

// ---- Statistics (H-004, W-012)

export type Stats = Schemas["StatsDto"];

export function useStats(days: number, everyone: boolean) {
  return useQuery({
    queryKey: ["stats", days, everyone],
    queryFn: () => unwrap(api.GET("/api/v1/stats", { params: { query: { days, everyone } } })),
    placeholderData: (prev) => prev,
  });
}

/** The usage export as text, ready to save. */
export function useExportStats() {
  return useMutation({
    mutationFn: (q: { days: number; everyone: boolean; format: "csv" | "json" }) =>
      unwrap(api.GET("/api/v1/stats/export", { params: { query: q }, parseAs: "text" })),
  });
}

// ---- Updates (H-003)

export type Release = Schemas["Release"];
export type Updates = Schemas["UpdatesDto"];

export type InstallCount = Schemas["InstallCount"];

/** Whether this installation is counted, and what that sends (ADR-0125). */
export function useInstallCount(enabled = true) {
  return useQuery({
    queryKey: ["install-count"],
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/admin/install-count")),
  });
}

export function useUpdates() {
  return useQuery({
    queryKey: ["updates"],
    queryFn: () => unwrap(api.GET("/api/v1/admin/updates")),
    // Followed until the check under way is over.
    refetchInterval: (q) => (q.state.data?.checking ? 1_000 : false),
  });
}

/** The first spaces of the person, or those with these words in their name: what was found stays until the next answer. */
export function useFoundSpaces(q: string, wanted: boolean) {
  return useQuery({
    // Under `me`, which is read again when a space is made, renamed or left.
    queryKey: ["me", "spaces", q],
    enabled: wanted,
    queryFn: () => unwrap(api.GET("/api/v1/workspaces", { params: { query: q ? { q } : {} } })),
    placeholderData: keepPreviousData,
  });
}

export type PublishedVersion = Schemas["PublishedVersion"];

/** Every version published, ten at a time; the page before stays until the next one is there. */
export function useVersions(page: number) {
  return useQuery({
    queryKey: ["updates", "versions", page],
    queryFn: () => unwrap(api.GET("/api/v1/admin/updates/history", { params: { query: { page } } })),
    placeholderData: keepPreviousData,
  });
}

export function useCheckUpdates() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/admin/updates/check")),
    // It says that a check is under way; `useUpdates` then follows it to its end.
    onSuccess: (now) => qc.setQueryData(["updates"], now),
  });
}

export function useSetUpdateChecks() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (on: boolean) => unwrap(api.PUT("/api/v1/admin/updates/checks", { body: { on } })),
    onSuccess: (now) => {
      qc.setQueryData(["updates"], now);
      qc.invalidateQueries({ queryKey: ["health"] });
    },
  });
}

// ---- The server and its manager (ADR-0063)

export type ServerInfo = Schemas["ServerInfo"];
export type ServerStatus = Schemas["ServerStatus"];
export type ServerJob = Schemas["ServerJob"];
export type ServerAction = Schemas["ServerAction"];
export type InstanceBackup = Schemas["InstanceBackup"];
export type ServerComponent = Schemas["ServerComponent"];
export type ServerServiceMemory = Schemas["ServerServiceMemory"];

const serverKey = ["server"] as const;

/** What the manager sees. While a job runs, read again every two seconds. */
export function useServer() {
  return useQuery({
    queryKey: serverKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/server")),
    refetchInterval: (q) => (q.state.data?.status?.job?.state === "running" ? 2000 : false),
  });
}

export type ServerUse = Schemas["ServerUse"];
export type ServerWork = Schemas["ServerWork"];
export type ServerWorkState = Schemas["WorkState"];

const workKey = ["server", "work"] as const;

/** What the machine uses, read every two seconds while its screen is open, and every ten on a page that shows it. */
export function useServerUse(every = 2000, enabled = true) {
  return useQuery({
    queryKey: ["server", "use"],
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/admin/server/use")),
    refetchInterval: every,
  });
}

export type ServerDisk = Schemas["ServerDisk"];

const diskKey = ["server", "disk"] as const;

/** What fills the disk, as it was last measured; read again while it is being measured. */
export function useServerDisk() {
  return useQuery({
    queryKey: diskKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/server/disk")),
    refetchInterval: (q) => (q.state.data?.reading ? 2000 : false),
  });
}

export function useReadServerDisk() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/admin/server/disk")),
    onSuccess: (disk) => client.setQueryData(diskKey, disk),
  });
}

/** Everything the server works on (ADR-0124). */
export function useServerWork() {
  return useQuery({
    queryKey: workKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/work")),
    refetchInterval: 3000,
  });
}

/** What takes far longer than it should, looked for every minute wherever the person is in the app. */
export function useLateWork() {
  return useQuery({
    queryKey: ["server", "late-work"],
    queryFn: () => unwrap(api.GET("/api/v1/admin/work")),
    select: (all) => all.work.filter((w) => w.late),
    refetchInterval: 60_000,
  });
}

export function useStopWork() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ source, id }: Pick<ServerWork, "source" | "id">) =>
      unwrap(api.POST("/api/v1/admin/work/{source}/{id}/stop", { params: { path: { source, id } } })),
    onSuccess: (now) => {
      qc.setQueryData(workKey, now);
      qc.setQueryData(["server", "late-work"], now);
    },
  });
}

/** Tells the people who run the server that this request is too slow. */
export function useReportSlow() {
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/runs/{id}/slow", { params: { path: { id } } })),
  });
}

/** The last lines the installer printed for the current or last job. */
export function useServerJobLog(enabled: boolean) {
  return useQuery({
    queryKey: [...serverKey, "log"],
    queryFn: () => unwrap(api.GET("/api/v1/admin/server/jobs/log", { parseAs: "text" })),
    enabled,
    refetchInterval: enabled ? 2000 : false,
  });
}

export function useStartServerJob() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { action: ServerAction; password?: string | null }) =>
      unwrap(api.POST("/api/v1/admin/server/jobs", { body })),
    onSuccess: () => readAgain(qc, serverKey),
  });
}

export function useSetBackups() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: { nightly: boolean; by_host: boolean }) =>
      unwrap(api.PUT("/api/v1/admin/server/backups", { body })),
    onSuccess: (now) => {
      qc.setQueryData(serverKey, now);
      qc.invalidateQueries({ queryKey: ["health"] });
    },
  });
}

export function useSetAntivirus() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (address: string | null) =>
      unwrap(api.PUT("/api/v1/admin/server/antivirus", { body: { address } })),
    onSuccess: (now) => {
      qc.setQueryData(serverKey, now);
      qc.invalidateQueries({ queryKey: ["health"] });
    },
  });
}

// ---- A terminal of the server (ADR-0263)

export type ServerTerminal = Schemas["ServerTerminal"];

/** Whether a terminal can be opened here. What allows it is done on the server: the person asks again. */
export function useServerTerminal() {
  return useQuery({
    queryKey: ["server", "terminal"],
    queryFn: () => unwrap(api.GET("/api/v1/admin/terminal")),
    refetchOnWindowFocus: true,
  });
}

export function useOpenServerTerminal() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["OpenServerTerminal"]) => unwrap(api.POST("/api/v1/admin/terminal", { body })),
    // Said under the code, in the words of this screen.
    meta: { quiet: true },
    // Too many wrong codes, or forbidden meanwhile: the screen says so. A code that was right is good for a while.
    onSettled: () => qc.invalidateQueries({ queryKey: ["server", "terminal"] }),
  });
}

export const typeInServerTerminal = (id: string, text: string) =>
  unwrap(api.POST("/api/v1/admin/terminal/{id}/typed", { params: { path: { id } }, body: { text } }));

export const resizeServerTerminal = (id: string, size: Schemas["ServerTerminalSize"]) =>
  unwrap(api.POST("/api/v1/admin/terminal/{id}/size", { params: { path: { id } }, body: size }));

/** Sends a file to the server, where the terminal is. `apart`: in a temporary folder of its own. */
export const sendToServerTerminal = (
  id: string,
  file: File,
  apart: boolean,
  onProgress: (fraction: number) => void,
  signal: AbortSignal,
) => {
  const q = new URLSearchParams({
    name: file.name,
    size: String(file.size),
    place: apart ? "apart" : "here",
  });
  return sendFile<Schemas["ServerTerminalFile"]>(
    `/api/v1/admin/terminal/${id}/files?${q.toString()}`,
    file,
    onProgress,
    signal,
  );
};

export const closeServerTerminal = (id: string) =>
  unwrap(api.DELETE("/api/v1/admin/terminal/{id}", { params: { path: { id } } }));

// ---- Models that run on this server (ADR-0087)

export type LocalModelsView = Schemas["LocalModelsView"];
export type LocalModelsStatus = Schemas["LocalModelsStatus"];
export type LocalCatalogModel = Schemas["LocalCatalogModel"];
export type InstalledLocalModel = Schemas["InstalledLocalModel"];

const localModelsKey = ["local-models"] as const;
const CATALOG_PAGE = 24;

/** What is installed and what is being installed; read again while it moves. */
export function useLocalModels() {
  return useQuery({
    queryKey: localModelsKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/local-models")),
    refetchInterval: (q) => pollLocalModels(q.state.data),
  });
}

export type CatalogFilter = {
  use: LocalModelUse | null;
  q: string;
  fits: boolean;
  sort: "suggested" | "smallest" | "largest" | "name";
};

export function useLocalModelCatalog(f: CatalogFilter) {
  return useInfiniteQuery({
    queryKey: [...localModelsKey, "catalog", f],
    initialPageParam: 0,
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/v1/admin/local-models/catalog", {
          params: {
            query: {
              use: f.use ?? undefined,
              q: f.q || undefined,
              fits: f.fits,
              sort: f.sort,
              offset: pageParam,
              limit: CATALOG_PAGE,
            },
          },
        }),
      ),
    placeholderData: (before) => before,
    getNextPageParam: (last, pages) => {
      const shown = pages.length * CATALOG_PAGE;
      return shown < last.total ? shown : undefined;
    },
  });
}

/** What an action on the models answers is what the screen shows; their provider changed too. */
function useLocalModelsMutation<V>(run: (v: V) => Promise<LocalModelsView>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: run,
    onSuccess: (now) => {
      qc.setQueryData(localModelsKey, now);
      providersChanged(qc);
    },
  });
}

/** Downloads a model of the catalog, or another one by its address on Hugging Face. */
export function useInstallLocalModel() {
  return useLocalModelsMutation((body: { id: string } | { address: string }) =>
    unwrap(api.POST("/api/v1/admin/local-models/models", { body })),
  );
}

export function useCancelLocalModel() {
  return useLocalModelsMutation((name: string) =>
    unwrap(api.DELETE("/api/v1/admin/local-models/installs/{name}", { params: { path: { name } } })),
  );
}

export function useSetLocalModelsSettings() {
  return useLocalModelsMutation((body: Schemas["LocalModelsServiceSettings"]) =>
    unwrap(api.PUT("/api/v1/admin/local-models/settings", { body })),
  );
}

/** Removes a model, unless it is used: then the answer says where, and `force` removes it. */
export function useRemoveLocalModel() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ name, force }: { name: string; force: boolean }) =>
      unwrap(
        api.DELETE("/api/v1/admin/local-models/models/{name}", {
          params: { path: { name }, query: { force } },
        }),
      ),
    onSuccess: (r) => {
      if (!r.removed) return;
      void qc.invalidateQueries({ queryKey: localModelsKey });
      providersChanged(qc);
    },
  });
}

export function useLocalModelSettings(name: string) {
  return useQuery({
    queryKey: [...localModelsKey, "settings", name],
    queryFn: () =>
      unwrap(api.GET("/api/v1/admin/local-models/models/{name}/settings", { params: { path: { name } } })),
  });
}

export function useSetLocalModelSettings(name: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["LocalModelSettings"]) =>
      unwrap(
        api.PUT("/api/v1/admin/local-models/models/{name}/settings", { params: { path: { name } }, body }),
      ),
    onSuccess: (now) => {
      qc.setQueryData([...localModelsKey, "settings", name], now);
      void qc.invalidateQueries({ queryKey: localModelsKey, exact: true });
    },
  });
}

// ---- The self-hosting platform (ADR-0064)

export type PlatformSettings = Schemas["PlatformSettings"];

const platformKey = ["platform"] as const;

/** The platform Bragnan runs on, if any. While a change runs, read again every five seconds. */
export function usePlatform() {
  return useQuery({
    queryKey: platformKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/platform")),
    refetchInterval: (q) => (q.state.data?.change?.state === "running" ? 5000 : false),
  });
}

export function useConnectPlatform() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["ConnectPlatformRequest"]) =>
      unwrap(api.PUT("/api/v1/admin/platform", { body })),
    onSuccess: (now) => qc.setQueryData(platformKey, now),
  });
}

export function useDisconnectPlatform() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/admin/platform")),
    onSuccess: () => qc.invalidateQueries({ queryKey: platformKey }),
  });
}

export function useTestPlatform() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/admin/platform/test")),
    onSuccess: (now) => qc.setQueryData(platformKey, now),
  });
}

export function useUpdateThroughPlatform() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (version: string) => unwrap(api.POST("/api/v1/admin/platform/update", { body: { version } })),
    onSuccess: (now) => qc.setQueryData(platformKey, now),
  });
}

export function useSetPlatformServices() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["PlatformServices"]) =>
      unwrap(api.PUT("/api/v1/admin/platform/services", { body })),
    onSuccess: (now) => qc.setQueryData(platformKey, now),
  });
}

// ---- Apps (PL-001..PL-005, W-013)

export type AppsList = Schemas["AppsDto"];
export type App = Schemas["App"];
export type AppVersion = Schemas["AppVersion"];
export type AppInstall = Schemas["AppInstall"];
export type AppBlock = Schemas["AppBlock"];
export type AppCallResult = Schemas["AppCallResult"];

const appsKey = ["apps"] as const;

export function useApps() {
  return useQuery({ queryKey: appsKey, queryFn: () => unwrap(api.GET("/api/v1/apps")) });
}

function useAppsMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: appsKey });
      void qc.invalidateQueries({ queryKey: ["app-store"] });
      // App tools appear in My Bragnan → Permissions.
      void qc.invalidateQueries({ queryKey: ["tools"] });
    },
  });
}

export function useInstallApp() {
  return useAppsMutation((b: { checksum: string; accepted_permissions: string[] }) =>
    unwrap(api.POST("/api/v1/apps/install", { body: b })),
  );
}

export function useSwitchAppVersion() {
  return useAppsMutation((b: { app_id: string; checksum: string; accepted_permissions: string[] }) =>
    unwrap(
      api.POST("/api/v1/apps/{app_id}/version", {
        params: { path: { app_id: b.app_id } },
        body: { checksum: b.checksum, accepted_permissions: b.accepted_permissions },
      }),
    ),
  );
}

export function useRollbackApp() {
  return useAppsMutation((b: { app_id: string; accepted_permissions: string[] }) =>
    unwrap(
      api.POST("/api/v1/apps/{app_id}/rollback", {
        params: { path: { app_id: b.app_id } },
        body: { accepted_permissions: b.accepted_permissions },
      }),
    ),
  );
}

export function useUpdateAppFlags() {
  return useAppsMutation((b: { app_id: string; enabled?: boolean; pinned?: boolean }) =>
    unwrap(
      api.PATCH("/api/v1/apps/{app_id}", {
        params: { path: { app_id: b.app_id } },
        body: { enabled: b.enabled, pinned: b.pinned },
      }),
    ),
  );
}

export function useUninstallApp() {
  return useAppsMutation((b: { app_id: string; erase_data: boolean }) =>
    unwrap(
      api.DELETE("/api/v1/apps/{app_id}", {
        params: { path: { app_id: b.app_id }, query: { erase_data: b.erase_data } },
      }),
    ),
  );
}

export function useSetAppSecret() {
  return useAppsMutation((b: { app_id: string; name: string; value: string }) =>
    unwrap(
      api.PUT("/api/v1/apps/{app_id}/secrets/{name}", {
        params: { path: { app_id: b.app_id, name: b.name } },
        body: { value: b.value },
      }),
    ),
  );
}

export function useClearAppSecret() {
  return useAppsMutation((b: { app_id: string; name: string }) =>
    unwrap(
      api.DELETE("/api/v1/apps/{app_id}/secrets/{name}", {
        params: { path: { app_id: b.app_id, name: b.name } },
      }),
    ),
  );
}

/** Calls a tool of an app for its own interface (the host bridge). */
export function callAppTool(appId: string, tool: string, args: unknown, confirmed: boolean) {
  return unwrap(
    api.POST("/api/v1/apps/{app_id}/call", {
      params: { path: { app_id: appId } },
      body: { tool, args, confirmed },
    }),
  );
}

export function useAddAppPackage() {
  return useAppsMutation((file: File) =>
    unwrap(
      api.POST("/api/v1/admin/apps/packages", {
        body: file as unknown as number[],
        bodySerializer: (b: unknown) => b as BodyInit,
        headers: { "content-type": "application/octet-stream" },
      }),
    ),
  );
}

export function useRemoveAppPackage() {
  return useAppsMutation((checksum: string) =>
    unwrap(api.DELETE("/api/v1/admin/apps/packages/{checksum}", { params: { path: { checksum } } })),
  );
}

export function useBlockApp() {
  return useAppsMutation((b: { app_id?: string; checksum?: string; signer?: string; reason: string }) =>
    unwrap(api.POST("/api/v1/admin/apps/blocks", { body: b })),
  );
}

export function useUnblockApp() {
  return useAppsMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/admin/apps/blocks/{id}", { params: { path: { id } } })),
  );
}

/** URL of a file the app's manifest exposes (icon, screenshots, interface). */
export function appFileUrl(checksum: string, path: string) {
  return `/api/v1/apps/files/${checksum}/${path.split("/").map(encodeURIComponent).join("/")}`;
}

// ---- The Apps screen (ADR-0065): one list of cards, an app's page, installs from the catalog

export type AppStore = Schemas["AppStore"];
export type AppStoreItem = Schemas["AppStoreItem"];
export type AppStorePage = Schemas["AppStorePage"];
export type AppStoreVersion = Schemas["AppStoreVersion"];
export type AppInstallPolicy = Schemas["AppInstallPolicy"];
export type AppPublication = Schemas["AppPublication"];
export type AppStoreFilter = "all" | "installed" | "updates";

const storeKey = ["app-store"] as const;

/** The cards, page after page: the instance's apps and the caller's drafts come on the first one. */
export function useAppStore(q: { q: string; category: string | null; filter: AppStoreFilter }) {
  return useInfiniteQuery({
    queryKey: [...storeKey, "list", q],
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/v1/apps/store", {
          params: {
            query: {
              q: q.q || undefined,
              category: q.category ?? undefined,
              filter: q.filter,
              page: pageParam,
            },
          },
        }),
      ),
    initialPageParam: 1,
    getNextPageParam: (last) => (last.more ? last.page + 1 : undefined),
    placeholderData: (previous) => previous,
  });
}

export function useAppStorePage(appId: string | null) {
  return useQuery({
    queryKey: [...storeKey, "page", appId],
    queryFn: () =>
      unwrap(api.GET("/api/v1/apps/store/{app_id}", { params: { path: { app_id: appId ?? "" } } })),
    enabled: !!appId,
  });
}

function useStoreMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: storeKey });
      void qc.invalidateQueries({ queryKey: appsKey });
      void qc.invalidateQueries({ queryKey: draftsKey });
      void qc.invalidateQueries({ queryKey: ["tools"] });
    },
  });
}

export function useInstallFromStore() {
  return useStoreMutation((b: { app_id: string; accepted_permissions: string[] }) =>
    unwrap(
      api.POST("/api/v1/apps/store/{app_id}/install", {
        params: { path: { app_id: b.app_id } },
        body: { accepted_permissions: b.accepted_permissions },
      }),
    ),
  );
}

export function useUpdateFromStore() {
  return useStoreMutation((b: { app_id: string; accepted_permissions: string[] }) =>
    unwrap(
      api.POST("/api/v1/apps/store/{app_id}/update", {
        params: { path: { app_id: b.app_id } },
        body: { accepted_permissions: b.accepted_permissions },
      }),
    ),
  );
}

export function useRequestApp() {
  return useStoreMutation((b: { app_id: string; note: string }) =>
    unwrap(
      api.POST("/api/v1/apps/store/{app_id}/request", {
        params: { path: { app_id: b.app_id } },
        body: { note: b.note },
      }),
    ),
  );
}

export function useDeclineAppRequests() {
  return useStoreMutation((appId: string) =>
    unwrap(api.POST("/api/v1/admin/apps/store/{app_id}/decline", { params: { path: { app_id: appId } } })),
  );
}

export function usePublishAppDraft() {
  return useStoreMutation(
    (b: { id: string; notes: string; license: string | null; keep_personal: boolean }) =>
      unwrap(
        api.POST("/api/v1/apps/drafts/{id}/publish", {
          params: { path: { id: b.id } },
          body: { notes: b.notes, license: b.license, keep_personal: b.keep_personal, confirm: true },
        }),
      ),
  );
}

// ---- Apps made from an answer (ADR-0139)

export type AppPage = Schemas["AppPage"];
export type AppPageConnection = Schemas["AppPageConnection"];

/** The page of an installed app: read again when its connections or the app change. */
export function useAppPage(app_id: string) {
  return useQuery({
    queryKey: [...appsKey, app_id, "page"],
    queryFn: () => unwrap(api.GET("/api/v1/apps/{app_id}/page", { params: { path: { app_id } } })),
    retry: false,
  });
}

export type PublicApp = Schemas["PublicApp"];
const publicAppsKey = ["public-apps"] as const;

/** The pages of the person on the web (ADR-0202). */
export function usePublicApps(enabled: boolean) {
  return useQuery({
    queryKey: publicAppsKey,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/me/public-apps")),
  });
}

export function usePutPublicApp(app_id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["PutPublicApp"]) =>
      unwrap(api.PUT("/api/v1/apps/{app_id}/public", { params: { path: { app_id } }, body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: publicAppsKey }),
  });
}

export function useRemovePublicApp() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (app_id: string) =>
      unwrap(api.DELETE("/api/v1/apps/{app_id}/public", { params: { path: { app_id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: publicAppsKey }),
  });
}

export function useChooseAppConnection(app_id: string) {
  const qc = useQueryClient();
  return useAppsMutation(async (b: { name: string; connection_id: string | null }) => {
    await unwrap(
      api.PUT("/api/v1/apps/{app_id}/connections/{name}", {
        params: { path: { app_id, name: b.name } },
        body: { connection_id: b.connection_id },
      }),
    );
    // What its views showed came through the connection of before.
    void qc.resetQueries({ queryKey: ["live", appPlace(app_id)] });
  });
}

/** A draft of an app whose page is the answer to this request. */
export function useAppFromAnswer() {
  return useAppsMutation((b: { run: string; title: string }) =>
    unwrap(
      api.POST("/api/v1/runs/{id}/app", {
        params: { path: { id: b.run } },
        body: { title: b.title.trim() || null },
      }),
    ),
  );
}

export function useAppPublications() {
  return useQuery({
    queryKey: [...storeKey, "publications"],
    queryFn: () => unwrap(api.GET("/api/v1/apps/publications")),
  });
}

export function useAppInstallPolicy(enabled: boolean) {
  return useQuery({
    queryKey: [...storeKey, "policy"],
    queryFn: () => unwrap(api.GET("/api/v1/admin/apps/policy")),
    enabled,
  });
}

export function useSetAppInstallPolicy() {
  return useStoreMutation((b: { members_install: boolean; member_limit: number; publishers?: string }) =>
    unwrap(api.PUT("/api/v1/admin/apps/policy", { body: b })),
  );
}

// ---- Apps written by the assistant (PL-007, ADR-0032)

export type AppDrafts = Schemas["AppDrafts"];
export type AppDraft = Schemas["AppDraft"];
export type AppDraftDetail = Schemas["AppDraftDetail"];
export type AppDraftReview = Schemas["AppDraftReview"];

const draftsKey = ["app-drafts"] as const;

export function useAppDrafts() {
  return useQuery({ queryKey: draftsKey, queryFn: () => unwrap(api.GET("/api/v1/apps/drafts")) });
}

export function useAppDraft(id: string | null) {
  return useQuery({
    queryKey: [...draftsKey, id],
    queryFn: () => unwrap(api.GET("/api/v1/apps/drafts/{id}", { params: { path: { id: id ?? "" } } })),
    enabled: !!id,
    // The security review runs apart: its outcome comes by itself.
    refetchInterval: (q) => (q.state.data?.review?.state === "running" ? 3_000 : false),
  });
}

function useDraftsMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: draftsKey });
      void qc.invalidateQueries({ queryKey: appsKey });
      void qc.invalidateQueries({ queryKey: ["app-store"] });
      void qc.invalidateQueries({ queryKey: ["tools"] });
    },
  });
}

export function useInstallAppDraft() {
  return useDraftsMutation((b: { id: string; accepted_permissions: string[] }) =>
    unwrap(
      api.POST("/api/v1/apps/drafts/{id}/install", {
        params: { path: { id: b.id } },
        body: { accepted_permissions: b.accepted_permissions },
      }),
    ),
  );
}

/** Starts the security review a draft needs before it is sent to the catalog (ADR-0115). */
export function useReviewAppDraft() {
  return useDraftsMutation((id: string) =>
    unwrap(api.POST("/api/v1/apps/drafts/{id}/review", { params: { path: { id } } })),
  );
}

export function useDeleteAppDraft() {
  return useDraftsMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/apps/drafts/{id}", { params: { path: { id } } })),
  );
}

/** A screenshot of a draft's last build (a path inside its package, `screenshots/<name>.png`). */
export function draftScreenshotUrl(id: string, path: string) {
  return `/api/v1/apps/drafts/${id}/screenshots/${encodeURIComponent(path.replace(/^screenshots\//, ""))}`;
}

/** The draft's last build, signed with the person's publisher key, to publish elsewhere. */
export function draftPackageUrl(id: string) {
  return `/api/v1/apps/drafts/${id}/package`;
}

// ---- Skills (PL-006)

export type Skill = Schemas["Skill"];
export type SkillInput = Schemas["SkillInput"];

const skillsKey = ["skills"] as const;

export function useSkills() {
  return useQuery({ queryKey: skillsKey, queryFn: () => unwrap(api.GET("/api/v1/skills")) });
}

function useSkillsMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({ mutationFn: fn, onSuccess: () => qc.invalidateQueries({ queryKey: skillsKey }) });
}

export function useCreateSkill() {
  return useSkillsMutation((body: SkillInput) => unwrap(api.POST("/api/v1/skills", { body })));
}

export function useUpdateSkill() {
  return useSkillsMutation((b: { id: string; body: SkillInput }) =>
    unwrap(api.PUT("/api/v1/skills/{id}", { params: { path: { id: b.id } }, body: b.body })),
  );
}

export type CatalogSkill = Schemas["CatalogSkill"];
export type CatalogSkillPage = Schemas["CatalogSkillPage"];
export type SkillPublication = Schemas["SkillPublication"];
export type SkillPublishBody = Schemas["SkillPublishBody"];

/** The skills that come with Bragnan and that the person removed. */
export function useMissingSkills() {
  return useQuery({
    queryKey: [...skillsKey, "shipped"],
    queryFn: () => unwrap(api.GET("/api/v1/skills/shipped")),
  });
}

/** Puts a skill back as Bragnan ships it. */
export function useRestoreSkill() {
  return useSkillsMutation((name: string) =>
    unwrap(api.POST("/api/v1/skills/shipped/{name}/restore", { params: { path: { name } } })),
  );
}

/** The skills of the public catalog, page after page (ADR-0088). */
export function useSkillCatalog(q: { q: string; category: string | null }) {
  return useInfiniteQuery({
    queryKey: [...skillsKey, "catalog", q],
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/v1/skills/catalog", {
          params: { query: { q: q.q || undefined, category: q.category ?? undefined, page: pageParam } },
        }),
      ),
    initialPageParam: 1,
    getNextPageParam: (last) => (last.more ? last.page + 1 : undefined),
    placeholderData: (previous) => previous,
  });
}

export function useCatalogSkill(id: string) {
  return useQuery({
    queryKey: [...skillsKey, "catalog", "page", id],
    queryFn: () => unwrap(api.GET("/api/v1/skills/catalog/{id}", { params: { path: { id } } })),
  });
}

export function useInstallCatalogSkill() {
  return useSkillsMutation((id: string) =>
    unwrap(api.POST("/api/v1/skills/catalog/{id}/install", { params: { path: { id } } })),
  );
}

/** The skills the person sent to the catalog, newest first. */
export function useSkillPublications() {
  return useQuery({
    queryKey: [...skillsKey, "publications"],
    queryFn: () => unwrap(api.GET("/api/v1/skills/publications")),
  });
}

export function usePublishSkill() {
  return useSkillsMutation((b: { id: string; body: SkillPublishBody }) =>
    unwrap(api.POST("/api/v1/skills/{id}/publish", { params: { path: { id: b.id } }, body: b.body })),
  );
}

export function useSetSkillStatus() {
  return useSkillsMutation((b: { id: string; status: "active" | "disabled" }) =>
    unwrap(
      api.PUT("/api/v1/skills/{id}/status", { params: { path: { id: b.id } }, body: { status: b.status } }),
    ),
  );
}

export function useDeleteSkill() {
  return useSkillsMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/skills/{id}", { params: { path: { id } } })),
  );
}

/** Imports a SKILL.md, or a skill folder as a zip archive (ADR-0053). */
export function useImportSkill() {
  return useSkillsMutation(async (file: File) => {
    const zip = /\.zip$/i.test(file.name) || file.type === "application/zip";
    return unwrap(
      api.POST("/api/v1/skills/import", {
        params: { query: { file_name: file.name } },
        body: (zip ? await file.arrayBuffer() : await file.text()) as never,
        bodySerializer: (b: unknown) => b as BodyInit,
        headers: { "content-type": zip ? "application/zip" : "text/markdown" },
      }),
    );
  });
}

export type SkillChange = Schemas["SkillChange"];
export type SkillVersion = Schemas["SkillVersion"];

/** What happens with what Bragnan learns (ADR-0095): for the instance, and for this person. */
/** Whether requests are filed by themselves on this instance, and for this person. */
export function useFiling() {
  return useQuery({
    queryKey: [...memoryKeys.all, "filing"],
    queryFn: () => unwrap(api.GET("/api/v1/memory/filing")),
  });
}

/** The requests filed by hand, which teach where the next ones go (ADR-0134); the latest first. */
export type TopicCorrection = Schemas["TopicCorrection"];
export function useCorrections() {
  return useQuery({
    queryKey: [...memoryKeys.all, "corrections"],
    queryFn: () => unwrap(api.GET("/api/v1/memory/corrections")),
  });
}

/** Forgets one of them, or all of them with `null`. */
export function useForgetCorrections() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (id: string | null) => {
      if (id) await unwrap(api.DELETE("/api/v1/memory/corrections/{id}", { params: { path: { id } } }));
      else await unwrap(api.DELETE("/api/v1/memory/corrections"));
    },
    onSettled: () => qc.invalidateQueries({ queryKey: [...memoryKeys.all, "corrections"] }),
  });
}

/** What the files, tasks and drafts they correct taught, and what is proposed to them once (ADR-0134). */
export type Habit = Schemas["Habit"];
export type HabitProposal = Schemas["HabitProposal"];
const habitKeys = ["habits"] as const;
export function useHabits(enabled = true) {
  return useQuery({
    queryKey: habitKeys,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/habits")),
  });
}

/** Forgets one of them, or all of them with `null`. */
export function useForgetHabits() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (id: string | null) => {
      if (id) await unwrap(api.DELETE("/api/v1/habits/{id}", { params: { path: { id } } }));
      else await unwrap(api.DELETE("/api/v1/habits"));
    },
    onSettled: () => qc.invalidateQueries({ queryKey: habitKeys }),
  });
}

/** `values`: for a limit, other ones than those proposed, by field. */
type HabitAnswer = Pick<HabitProposal, "kind" | "key"> & {
  accept: boolean;
  values?: Record<string, number>;
};

/** Yes or no to a proposal: no is for good. */
export function useAnswerProposal() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ kind, key, accept, values }: HabitAnswer) =>
      unwrap(api.POST("/api/v1/habits/proposals", { body: { kind, key, accept, values } })),
    // What it changed shows in Permissions, in Notifications or in Shared models.
    onSettled: () => qc.invalidateQueries(),
  });
}

export function useSkillLearning() {
  return useQuery({
    queryKey: [...skillsKey, "learning"],
    queryFn: () => unwrap(api.GET("/api/v1/skills/learning")),
  });
}

/** A skill's earlier texts, the latest first. */
export function useSkillVersions(id: string) {
  return useQuery({
    queryKey: [...skillsKey, id, "versions"],
    queryFn: () => unwrap(api.GET("/api/v1/skills/{id}/versions", { params: { path: { id } } })),
  });
}

export function useRestoreSkillVersion() {
  return useSkillsMutation((b: { id: string; version: number }) =>
    unwrap(api.POST("/api/v1/skills/{id}/versions/{version}/restore", { params: { path: b } })),
  );
}

/** Accepts or refuses a change that Bragnan proposes. */
export function useDecideSkillChange() {
  return useSkillsMutation((b: { id: string; accept: boolean }) =>
    unwrap(
      api.POST("/api/v1/skills/changes/{id}", { params: { path: { id: b.id } }, body: { accept: b.accept } }),
    ),
  );
}

export type SkillFile = Schemas["SkillFileDto"];

/** A skill's files with their content, for the review (ADR-0053). */
export function useSkillFiles(id: string | null) {
  return useQuery({
    queryKey: [...skillsKey, id, "files"],
    enabled: id !== null,
    queryFn: () => unwrap(api.GET("/api/v1/skills/{id}/files", { params: { path: { id: id ?? "" } } })),
  });
}

// Imports from other agents (ADR-0055)

export type AgentImport = Schemas["AgentImport"];
export type AgentImportPreview = Schemas["AgentImportPreview"];
export type AgentImportReport = Schemas["AgentImportReport"];
export type AgentImportChoice = Schemas["AgentImportChoice"];
export type AgentImportPart = Schemas["AgentImportPart"];
export type AgentImportDigestChoice = Schemas["AgentImportDigestChoice"];
export type AgentImportCost = Schemas["AgentImportCost"];
export type AgentImportRemote = Schemas["AgentImportRemote"];
export type NewAgentImportRemote = Schemas["NewAgentImportRemote"];
export type AgentImportHostKey = Schemas["AgentImportHostKey"];
export type ImportedConversation = Schemas["ImportedConversation"];
export type ImportedMessage = Schemas["ImportedMessage"];

const importsKey = ["agent-imports"] as const;

export function useAgentImports(enabled = true) {
  return useQuery({
    queryKey: importsKey,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/imports")),
    // While the worker imports (ADR-0135), or Bragnan reads it (ADR-0056) or looks at it (ADR-0233), it moves.
    refetchInterval: (q) =>
      q.state.data?.some((i) => i.status === "running" || i.status === "undoing")
        ? 1000
        : q.state.data?.some((i) => i.digest.status === "running" || i.busy)
          ? 4000
          : false,
  });
}

/** Uploads an archive (raw body, with progress) and returns its preview. */
export function uploadAgentImport(file: File, onProgress?: (fraction: number) => void): Promise<AgentImport> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", `/api/v1/imports?${new URLSearchParams({ name: file.name }).toString()}`);
    xhr.withCredentials = true;
    xhr.setRequestHeader("content-type", "application/octet-stream");
    const csrf = csrfToken();
    if (csrf) xhr.setRequestHeader("x-csrf-token", csrf);
    xhr.upload.onprogress = (e) => {
      if (e.lengthComputable) onProgress?.(e.loaded / e.total);
    };
    xhr.onload = () => {
      let body: unknown;
      try {
        body = xhr.responseText ? JSON.parse(xhr.responseText) : undefined;
      } catch {
        body = undefined;
      }
      if (xhr.status >= 200 && xhr.status < 300) resolve(body as AgentImport);
      else reject(new ApiError(xhr.status, body as ConstructorParameters<typeof ApiError>[1]));
    };
    xhr.onerror = () => reject(new ApiError(0, undefined));
    xhr.send(file);
  });
}

export function useUploadAgentImport() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (b: { file: File; onProgress?: (fraction: number) => void }) =>
      uploadAgentImport(b.file, b.onProgress),
    onSuccess: () => qc.invalidateQueries({ queryKey: importsKey }),
  });
}

export function useRunAgentImport() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (b: {
      id: string;
      secrets: AgentImportChoice[];
      digest: AgentImportDigestChoice;
      skip: AgentImportPart[];
      folder?: string | null;
      then?: string | null;
      proposals?: string[];
    }) => {
      const { id, ...body } = b;
      return unwrap(api.POST("/api/v1/imports/{id}/run", { params: { path: { id } }, body }));
    },
    onSuccess: () => qc.invalidateQueries({ queryKey: importsKey }),
  });
}

/** Asks Bragnan to look at an import that waits, or to finish the work of one that is done (ADR-0233). */
export function useAskAgentImport() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (b: { id: string; text: string; proposals?: string[] }) =>
      unwrap(
        api.POST("/api/v1/imports/{id}/ask", {
          params: { path: { id: b.id } },
          body: { text: b.text, proposals: b.proposals ?? [] },
        }),
      ),
    onSuccess: () => qc.invalidateQueries({ queryKey: importsKey }),
  });
}

/** Takes away everything an import brought; the worker does it, then what every screen shows has changed. */
export function useUndoAgentImport() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/imports/{id}/undo", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: importsKey }),
  });
}

/** Deletes the archive kept of an import; what it brought stays. */
export function useDeleteAgentImportArchive() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/imports/{id}/archive", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: importsKey }),
  });
}

export function useCancelAgentImport() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/imports/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: importsKey }),
  });
}

/** Pauses, resumes or cancels the reading of an import (ADR-0056). */
export function useAgentImportDigest() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (b: { id: string; action: "pause" | "resume" | "cancel" }) => {
      const params = { params: { path: { id: b.id } } };
      if (b.action === "pause") return unwrap(api.POST("/api/v1/imports/{id}/digest/pause", params));
      if (b.action === "resume") return unwrap(api.POST("/api/v1/imports/{id}/digest/resume", params));
      return unwrap(api.POST("/api/v1/imports/{id}/digest/cancel", params));
    },
    onSuccess: () => qc.invalidateQueries({ queryKey: importsKey }),
  });
}

export type MemberBackup = Schemas["MemberBackup"];
export type MemberRestore = Schemas["MemberRestore"];

const backupsKey = ["member-backups"] as const;
/** The person's own backups, and the last times they went back to one (ADR-0136). */
export function useMemberBackups() {
  return useQuery({
    queryKey: backupsKey,
    queryFn: () => unwrap(api.GET("/api/v1/backups")),
    refetchInterval: (q) =>
      q.state.data?.backups.some(underWay) || q.state.data?.restores.some(underWay) ? 1000 : false,
  });
}

export function useMakeMemberBackup() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/backups")),
    onSuccess: () => qc.invalidateQueries({ queryKey: backupsKey }),
  });
}

export function useDeleteMemberBackup() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/backups/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: backupsKey }),
  });
}

export function useRestoreMemberBackup() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (b: { id: string; password: string | null }) =>
      unwrap(
        api.POST("/api/v1/backups/{id}/restore", {
          params: { path: { id: b.id } },
          body: { password: b.password },
        }),
      ),
    onSuccess: () => qc.invalidateQueries({ queryKey: backupsKey }),
  });
}

const remotesKey = ["agent-import-remotes"] as const;

/** Imports over SSH waiting for their folder (ADR-0057). */
export function useAgentImportRemotes() {
  return useQuery({
    queryKey: remotesKey,
    queryFn: () => unwrap(api.GET("/api/v1/imports/remote")),
    // While the assistant works there, it ends without this screen.
    refetchInterval: (q) => (q.state.data?.some((r) => r.status === "working") ? 10_000 : false),
  });
}

/** Makes the key pair of an import over SSH and returns the line to allow it. */
export function useCreateAgentImportRemote() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: NewAgentImportRemote) => unwrap(api.POST("/api/v1/imports/remote", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: remotesKey }),
  });
}

/** The old server's host key, for the person to compare. */
export function useAgentImportHostKey() {
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/imports/remote/{id}/host-key", { params: { path: { id } } })),
  });
}

/** Fetches the folder from the confirmed server and returns its preview. */
export function useFetchAgentImportRemote() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (b: { id: string; hostKey: string }) =>
      unwrap(
        api.POST("/api/v1/imports/remote/{id}/fetch", {
          params: { path: { id: b.id } },
          body: { host_key: b.hostKey },
        }),
      ),
    onSettled: () => {
      void qc.invalidateQueries({ queryKey: remotesKey });
      void qc.invalidateQueries({ queryKey: importsKey });
    },
  });
}

/** Lets the assistant take care of the confirmed server (ADR-0181): the request that does it. */
export function useStartAgentImportRemote() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (b: { id: string; hostKey: string; text: string }) =>
      unwrap(
        api.POST("/api/v1/imports/remote/{id}/start", {
          params: { path: { id: b.id } },
          body: { host_key: b.hostKey, text: b.text },
        }),
      ),
    onSettled: () => qc.invalidateQueries({ queryKey: remotesKey }),
  });
}

/** Stops waiting for the folder and deletes the key. */
export function useCancelAgentImportRemote() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/imports/remote/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: remotesKey }),
  });
}

/** Those that came from other assistants: the conversations, what ran by itself, or what goes with one. */
export function useImportedConversations(asked: { search?: string; byItself?: boolean; beside?: string }) {
  return useInfiniteQuery({
    queryKey: ["imported-conversations", asked],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/v1/imports/conversations", {
          params: {
            query: {
              search: asked.search || undefined,
              by_itself: asked.byItself ?? false,
              beside: asked.beside,
              before: pageParam,
            },
          },
        }),
      ),
    getNextPageParam: (last) => (last.more ? last.conversations.at(-1)?.id : undefined),
  });
}

/** The messages of one of them, from the first. */
export function useImportedMessages(id: string) {
  return useInfiniteQuery({
    queryKey: ["imported-messages", id],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/v1/imports/conversations/{id}/messages", {
          params: { path: { id }, query: { after: pageParam } },
        }),
      ),
    getNextPageParam: (last) => (last.more ? last.messages.at(-1)?.id : undefined),
  });
}

// Email accounts (C-001)

export type MailAccount = Schemas["MailAccount"];
export type MailAccountInput = Schemas["MailAccountInput"];
export type MailAccountUpdate = Schemas["MailAccountUpdate"];
export type MailCommand = Schemas["MailCommand"];

const mailKey = ["mail", "accounts"] as const;

export function useMailAccounts() {
  return useQuery({ queryKey: mailKey, queryFn: () => unwrap(api.GET("/api/v1/mail/accounts")) });
}

/** How long the emails not read, and the weather, stay as they are on a page. */
const MAIL_READ_MS = 5 * 60_000;
const WEATHER_READ_MS = 30 * 60_000;

/** Of every inbox, who wrote and about what. */
export function useUnreadMail() {
  return useQuery({
    queryKey: [...mailKey, "unread"],
    staleTime: MAIL_READ_MS,
    refetchInterval: MAIL_READ_MS,
    queryFn: () => unwrap(api.GET("/api/v1/mail/unread")),
  });
}

export type WeatherPlace = Schemas["WeatherPlace"];

export function useWeather(lat: number, lon: number) {
  return useQuery({
    queryKey: ["weather", lat, lon],
    staleTime: WEATHER_READ_MS,
    refetchInterval: WEATHER_READ_MS,
    queryFn: () => unwrap(api.GET("/api/v1/weather", { params: { query: { lat, lon } } })),
  });
}

const NEWS_READ_MS = 30 * 60_000;
/** What these sites published, each by itself: one that does not answer hides none of the others. */
export function useNews(urls: readonly string[]) {
  return useQueries({
    queries: urls.map((url) => ({
      queryKey: ["news", url],
      staleTime: NEWS_READ_MS,
      refetchInterval: NEWS_READ_MS,
      retry: false,
      queryFn: () => unwrap(api.GET("/api/v1/news", { params: { query: { url } } })),
    })),
  });
}

/** What currencies are worth: published once a day, so read again when a page is opened later. */
export function useCurrencyRates() {
  return useQuery({
    queryKey: ["currency-rates"],
    staleTime: 60 * 60_000,
    queryFn: () => unwrap(api.GET("/api/v1/rates")),
  });
}

/** The places with a name, as somebody types it. */
export function useWeatherPlaces(q: string, language: string) {
  return useQuery({
    queryKey: ["weather", "places", q, language],
    enabled: q.length >= 2,
    staleTime: Infinity,
    placeholderData: keepPreviousData,
    queryFn: () => unwrap(api.GET("/api/v1/weather/places", { params: { query: { q, language } } })),
  });
}

/** Whether a site lets a page show it (ADR-0295): a browser says nothing of it. */
export function useFraming(url: string | null) {
  return useQuery({
    queryKey: ["framing", url],
    enabled: !!url,
    staleTime: Infinity,
    retry: false,
    queryFn: () => unwrap(api.GET("/api/v1/framing", { params: { query: { url: url! } } })),
  });
}

/** Addresses and places by their name, from OpenStreetMap: only once they are asked for, with few questions a day (ADR-0288). */
export function useFoundPlaces(q: string | null) {
  return useQuery({
    queryKey: ["places", q],
    enabled: q !== null,
    staleTime: Infinity,
    retry: false,
    queryFn: () => unwrap(api.GET("/api/v1/places", { params: { query: { q: q ?? "" } } })),
  });
}

function useMailMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      // An account signed in to goes with what used it (Connected accounts).
      void qc.invalidateQueries({ queryKey: ["oauth"] });
      return qc.invalidateQueries({ queryKey: ["mail"] });
    },
  });
}

/** Checks both servers, then saves the account. */
export function useCreateMailAccount() {
  return useMailMutation((body: MailAccountInput) => unwrap(api.POST("/api/v1/mail/accounts", { body })));
}

export function useUpdateMailAccount() {
  return useMailMutation((b: { id: string; body: MailAccountUpdate }) =>
    unwrap(api.PATCH("/api/v1/mail/accounts/{id}", { params: { path: { id: b.id } }, body: b.body })),
  );
}

export function useTestMailAccount() {
  return useMailMutation((id: string) =>
    unwrap(api.POST("/api/v1/mail/accounts/{id}/test", { params: { path: { id } } })),
  );
}

export function useDeleteMailAccount() {
  return useMailMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/mail/accounts/{id}", { params: { path: { id } } })),
  );
}

export function useMailCommands(id: string | null) {
  return useQuery({
    queryKey: ["mail", "commands", id],
    enabled: !!id,
    queryFn: () => unwrap(api.GET("/api/v1/mail/accounts/{id}/commands", { params: { path: { id: id! } } })),
  });
}

// Chat apps (C-002, ADR-0101)

export type Chats = Schemas["Chats"];
export type ChatLink = Schemas["ChatLink"];
export type ChatCode = Schemas["ChatCode"];
export type ChatApp = Schemas["ChatChannel"];
export type ChatGroup = Schemas["ChatGroup"];
export type ChatPlace = Schemas["ChatPlace"];

/** Every chat app Bragnan knows, and whether this server has it. */
export function useChatApps() {
  return useQuery({
    queryKey: ["chats", "channels"],
    queryFn: () => unwrap(api.GET("/api/v1/chats/channels")),
    staleTime: 60_000,
  });
}

const chatsKey = ["chats"] as const;

/** `waiting`: a link code is shown, so the link made from the chat appears without a reload. */
export function useChats(waiting = false) {
  return useQuery({
    queryKey: chatsKey,
    queryFn: () => unwrap(api.GET("/api/v1/chats")),
    refetchInterval: waiting ? 3000 : false,
  });
}

function useChatsMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({ mutationFn: fn, onSuccess: () => qc.invalidateQueries({ queryKey: chatsKey }) });
}

export function useCreateChatCode() {
  return useChatsMutation((channel: string) =>
    unwrap(api.POST("/api/v1/chats/codes", { body: { channel } })),
  );
}

export type ChatDestination = Schemas["ChatDestination"];

/** Links a one-way app (ntfy, Pushover…) to where the person receives it; a webhook's signing
 * secret comes back this once. */
export function useCreateChatDestination() {
  return useChatsMutation((b: { channel: string; destination: string }) =>
    unwrap(api.POST("/api/v1/chats/destinations", { body: b })),
  );
}

export function useUpdateChatLink() {
  return useChatsMutation((b: { id: string; approvals: boolean }) =>
    unwrap(
      api.PATCH("/api/v1/chats/{id}", { params: { path: { id: b.id } }, body: { approvals: b.approvals } }),
    ),
  );
}

export function useDeleteChatLink() {
  return useChatsMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/chats/{id}", { params: { path: { id } } })),
  );
}

export function useUpdateChatGroup() {
  return useChatsMutation(({ id, ...body }: { id: string } & Schemas["ChatGroupUpdate"]) =>
    unwrap(api.PATCH("/api/v1/chats/groups/{id}", { params: { path: { id } }, body })),
  );
}

export function useDeleteChatGroup() {
  return useChatsMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/chats/groups/{id}", { params: { path: { id } } })),
  );
}

/** Which topic of the memory a topic of a chat is about; `null` lets the assistant find it each time. */
export function useUpdateChatPlace() {
  return useChatsMutation(({ id, ...body }: { id: string; context_id: string | null }) =>
    unwrap(api.PATCH("/api/v1/chats/places/{id}", { params: { path: { id } }, body })),
  );
}

// Web APIs (ADR-0089)

export type ApiConnection = Schemas["ApiConnection"];
export type ApiService = Schemas["ApiService"];
export type ApiSetup = Schemas["ApiSetup"];
export type ApiSetupInput = Schemas["ApiSetupInput"];
export type ApiAuth = Schemas["ApiAuth"];
export type ApiKeyInput = Schemas["ApiKeyInput"];
export type ApiOperation = Schemas["ApiOperation"];

const apisKey = ["apis"] as const;

export function useApiConnections(enabled = true) {
  return useQuery({
    queryKey: [...apisKey, "list"],
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/apis")),
  });
}

/** The ready-made services: they change with Bragnan only. */
export function useApiServices() {
  return useQuery({
    queryKey: ["api-services"],
    queryFn: () => unwrap(api.GET("/api/v1/apis/services")),
    staleTime: Infinity,
  });
}

/** What an API can do, by words. `method`: only those with it. */
export function useApiOperations(id: string, q: string, method?: "GET") {
  return useQuery({
    queryKey: [...apisKey, id, "operations", q, method],
    enabled: id !== "",
    queryFn: () =>
      unwrap(
        api.GET("/api/v1/apis/{id}/operations", {
          params: { path: { id }, query: { ...(q && { q }), ...(method && { method }) } },
        }),
      ),
    placeholderData: (previous) => previous,
  });
}

/** A key typed for an API becomes an item of the vault, so the vault is read again too. */
function useApisMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: vaultKeys.all });
      // The cards of an import say whether the data of a service can come (ADR-0243).
      void qc.invalidateQueries({ queryKey: importsKey });
      // An account signed in to goes with what used it (Connected accounts).
      void qc.invalidateQueries({ queryKey: ["oauth"] });
      return qc.invalidateQueries({ queryKey: apisKey });
    },
  });
}

export function useCreateApiConnection() {
  return useApisMutation((body: Schemas["ApiConnectionInput"]) => unwrap(api.POST("/api/v1/apis", { body })));
}

export function useUpdateApiConnection() {
  return useApisMutation((b: { id: string; body: Schemas["ApiConnectionUpdate"] }) =>
    unwrap(api.PATCH("/api/v1/apis/{id}", { params: { path: { id: b.id } }, body: b.body })),
  );
}

export function useApproveApiConnection() {
  return useApisMutation((b: { id: string; body: Schemas["ApiApproval"] }) =>
    unwrap(api.POST("/api/v1/apis/{id}/approve", { params: { path: { id: b.id } }, body: b.body })),
  );
}

export function useDeclineApiConnection() {
  return useApisMutation((id: string) =>
    unwrap(api.POST("/api/v1/apis/{id}/decline", { params: { path: { id } } })),
  );
}

/** Where to go to sign in to an API on the page of its service (ADR-0272). */
export function useSignInApiConnection() {
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/apis/{id}/sign-in", { params: { path: { id } } })),
  });
}

export function useCheckApiConnection() {
  return useApisMutation((id: string) =>
    unwrap(api.POST("/api/v1/apis/{id}/check", { params: { path: { id } } })),
  );
}

export function useDeleteApiConnection() {
  return useApisMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/apis/{id}", { params: { path: { id } } })),
  );
}

// Ways out to the internet (ADR-0137)

export type WayOut = Schemas["WayOut"];
export type WayOutDevice = Schemas["WayOutDevice"];
export type NewWayOut = Schemas["NewWayOut"];
export type WayOutChanges = Schemas["WayOutChanges"];

const waysOutKey = ["ways-out"] as const;

/** The person's own, then those of the instance. */
export function useWaysOut() {
  return useQuery({ queryKey: waysOutKey, queryFn: () => unwrap(api.GET("/api/v1/ways-out")) });
}

function useWaysOutMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => qc.invalidateQueries({ queryKey: waysOutKey }),
  });
}

export function useAddWayOut() {
  return useWaysOutMutation((body: NewWayOut) => unwrap(api.POST("/api/v1/ways-out", { body })));
}

export function useUpdateWayOut() {
  return useWaysOutMutation((w: { id: string; body: WayOutChanges }) =>
    unwrap(api.PATCH("/api/v1/ways-out/{id}", { params: { path: { id: w.id } }, body: w.body })),
  );
}

export function useDeleteWayOut() {
  return useWaysOutMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/ways-out/{id}", { params: { path: { id } } })),
  );
}

/** Goes out by it once, and says which address sites see. Up to a minute the first time. */
export function useCheckWayOut() {
  return useWaysOutMutation((id: string) =>
    unwrap(api.POST("/api/v1/ways-out/{id}/check", { params: { path: { id } } })),
  );
}

// The checks people write (ADR-0212)

export type OwnCheck = Schemas["OwnCheck"];
export type OwnCheckInput = Schemas["OwnCheckInput"];
export type OwnCheckTrial = Schemas["OwnCheckTrial"];

const checksKey = ["checks"] as const;

/** The person's own, then those of the instance; `on` says whether they run here. */
export function useOwnChecks() {
  return useQuery({ queryKey: checksKey, queryFn: () => unwrap(api.GET("/api/v1/checks")) });
}

function useChecksMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({ mutationFn: fn, onSuccess: () => qc.invalidateQueries({ queryKey: checksKey }) });
}

export function useAddOwnCheck() {
  return useChecksMutation((body: OwnCheckInput) => unwrap(api.POST("/api/v1/checks", { body })));
}

export function useChangeOwnCheck() {
  return useChecksMutation((c: { id: string; body: OwnCheckInput }) =>
    unwrap(api.PUT("/api/v1/checks/{id}", { params: { path: { id: c.id } }, body: c.body })),
  );
}

export function useEnableOwnCheck() {
  return useChecksMutation((c: { id: string; enabled: boolean }) =>
    unwrap(
      api.PUT("/api/v1/checks/{id}/enabled", {
        params: { path: { id: c.id } },
        body: { enabled: c.enabled },
      }),
    ),
  );
}

export function useDeleteOwnCheck() {
  return useChecksMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/checks/{id}", { params: { path: { id } } })),
  );
}

/** Runs a program on an action that is only imagined. */
export function useTryOwnCheck() {
  return useMutation({
    mutationFn: (body: OwnCheckTrial) => unwrap(api.POST("/api/v1/checks/try", { body })),
  });
}

// The workshop (ADR-0090)

export type WorkshopPackage = Schemas["WorkshopPackage"];
export type WorkshopSnapshot = Schemas["WorkshopSnapshot"];
export type WorkshopSpace = Schemas["WorkshopSpace"];
export type WorkshopWork = Schemas["WorkshopWork"];

export type Training = Schemas["Training"];
export type TrainingDetail = Schemas["TrainingDetail"];
export type TrainingReport = Schemas["TrainingReport"];
export type TrainingPrediction = Schemas["TrainingPrediction"];
export type TrainingMissing = Schemas["TrainingMissing"];
export type TableColumn = Schemas["TableColumn"];

const trainingKeys = {
  all: ["trainings"] as const,
  list: ["trainings", "list"] as const,
  one: (id: string) => ["trainings", "one", id] as const,
  table: (file: string) => ["trainings", "table", file] as const,
};

const goesOn = (t: { status: string }) => t.status === "queued" || t.status === "training";

/** The models the person trained (ADR-0114), read again while one is being trained. */
export function useTrainings() {
  return useQuery({
    queryKey: trainingKeys.list,
    queryFn: () => unwrap(api.GET("/api/v1/trainings")),
    refetchInterval: (q) => (q.state.data?.trainings.some(goesOn) ? 3000 : false),
  });
}

export function useTraining(id: string) {
  return useQuery({
    queryKey: trainingKeys.one(id),
    queryFn: () => unwrap(api.GET("/api/v1/trainings/{id}", { params: { path: { id } } })),
    refetchInterval: (q) => {
      const t = q.state.data;
      return t && (goesOn(t) || t.predictions.some((p) => p.status === "queued")) ? 2000 : false;
    },
  });
}

/** The columns of a table of Files, to choose what to foresee. */
export function useTrainingTable(file_id: string | null) {
  return useQuery({
    queryKey: trainingKeys.table(file_id ?? ""),
    enabled: file_id !== null,
    retry: false,
    queryFn: () =>
      unwrap(api.GET("/api/v1/trainings/table", { params: { query: { file_id: file_id ?? "" } } })),
  });
}

function useTrainingChange<A, R>(change: (asked: A) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: change,
    onSuccess: () => qc.invalidateQueries({ queryKey: trainingKeys.all }),
  });
}

export const useStartTraining = () =>
  useTrainingChange((body: Schemas["NewTraining"]) => unwrap(api.POST("/api/v1/trainings", { body })));

export const useStopTraining = () =>
  useTrainingChange((id: string) =>
    unwrap(api.POST("/api/v1/trainings/{id}/stop", { params: { path: { id } } })),
  );

export const useRenameTraining = () =>
  useTrainingChange(({ id, name }: { id: string; name: string }) =>
    unwrap(api.PATCH("/api/v1/trainings/{id}", { params: { path: { id } }, body: { name } })),
  );

export const useAskTrainedModel = () =>
  useTrainingChange(({ id, ...body }: { id: string } & Schemas["NewPrediction"]) =>
    unwrap(api.POST("/api/v1/trainings/{id}/predictions", { params: { path: { id } }, body })),
  );

export function useDeleteTraining() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/trainings/{id}", { params: { path: { id } } })),
    // Its own page is closed by then: only the list is read again.
    onSuccess: () => qc.invalidateQueries({ queryKey: trainingKeys.list }),
  });
}

export type Robot = Schemas["Robot"];
export type RobotReport = Schemas["RobotReport"];

const robotKeys = {
  all: ["robots"] as const,
  list: ["robots", "list"] as const,
  one: (id: string) => ["robots", "one", id] as const,
};
const isLearning = (r: Pick<Robot, "status">) => r.status === "queued" || r.status === "training";

export function useRobots() {
  return useQuery({
    queryKey: robotKeys.list,
    queryFn: () => unwrap(api.GET("/api/v1/robots")),
    refetchInterval: (q) => (q.state.data?.robots.some(isLearning) ? 5000 : false),
  });
}

export function useRobot(id: string) {
  return useQuery({
    queryKey: robotKeys.one(id),
    queryFn: () => unwrap(api.GET("/api/v1/robots/{id}", { params: { path: { id } } })),
    refetchInterval: (q) => (q.state.data && isLearning(q.state.data) ? 5000 : false),
  });
}

function useRobotChange<A, R>(change: (asked: A) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: change,
    onSuccess: () => qc.invalidateQueries({ queryKey: robotKeys.all }),
  });
}

export const useStartRobot = () =>
  useRobotChange((body: Schemas["NewRobot"]) => unwrap(api.POST("/api/v1/robots", { body })));

export const useStopRobot = () =>
  useRobotChange((id: string) => unwrap(api.POST("/api/v1/robots/{id}/stop", { params: { path: { id } } })));

export const useRenameRobot = () =>
  useRobotChange(({ id, name }: { id: string; name: string }) =>
    unwrap(api.PATCH("/api/v1/robots/{id}", { params: { path: { id } }, body: { name } })),
  );

export function useDeleteRobot() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/robots/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: robotKeys.list }),
  });
}

export type Teaching = Schemas["Teaching"];
export type TeachingDetail = Schemas["TeachingDetail"];
export type TeachingExample = Schemas["TeachingExample"];
export type TeachingService = Schemas["TeachingService"];

const teachingKeys = {
  all: ["teachings"] as const,
  list: ["teachings", "list"] as const,
  one: (id: string) => ["teachings", "one", id] as const,
};

const isTaught = (t: { status: string }) => ["writing", "sending", "training"].includes(t.status);

/** The small models the person teaches a task (ADR-0114), read again while one goes on. */
export function useTeachings() {
  return useQuery({
    queryKey: teachingKeys.list,
    queryFn: () => unwrap(api.GET("/api/v1/teachings")),
    refetchInterval: (q) => (q.state.data?.teachings.some(isTaught) ? 5000 : false),
  });
}

export function useTeaching(id: string) {
  return useQuery({
    queryKey: teachingKeys.one(id),
    queryFn: () => unwrap(api.GET("/api/v1/teachings/{id}", { params: { path: { id } } })),
    refetchInterval: (q) => (q.state.data && isTaught(q.state.data) ? 3000 : false),
  });
}

function useTeachingChange<A, R>(change: (asked: A) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: change,
    onSuccess: () => qc.invalidateQueries({ queryKey: teachingKeys.all }),
  });
}

export const useStartTeaching = () =>
  useTeachingChange((body: Schemas["NewTeaching"]) => unwrap(api.POST("/api/v1/teachings", { body })));

export const useStopTeaching = () =>
  useTeachingChange((id: string) =>
    unwrap(api.POST("/api/v1/teachings/{id}/stop", { params: { path: { id } } })),
  );

export const useRenameTeaching = () =>
  useTeachingChange(({ id, name }: { id: string; name: string }) =>
    unwrap(api.PATCH("/api/v1/teachings/{id}", { params: { path: { id } }, body: { name } })),
  );

export const useWriteMoreExamples = () =>
  useTeachingChange(({ id, examples }: { id: string; examples: number }) =>
    unwrap(api.POST("/api/v1/teachings/{id}/more", { params: { path: { id } }, body: { examples } })),
  );

export const useAddTeachingExample = () =>
  useTeachingChange(({ id, ...body }: { id: string } & Schemas["NewTeachingExample"]) =>
    unwrap(api.POST("/api/v1/teachings/{id}/examples", { params: { path: { id } }, body })),
  );

export const useChangeTeachingExample = () =>
  useTeachingChange(
    ({ id, example, ...body }: { id: string; example: string } & Schemas["TeachingExampleChange"]) =>
      unwrap(
        api.PATCH("/api/v1/teachings/{id}/examples/{example}", { params: { path: { id, example } }, body }),
      ),
  );

export const useSendTeaching = () =>
  useTeachingChange(({ id, ...body }: { id: string } & Schemas["SendTeaching"]) =>
    unwrap(api.POST("/api/v1/teachings/{id}/send", { params: { path: { id } }, body })),
  );

export function useDeleteTeaching() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/teachings/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: teachingKeys.list }),
  });
}

const workshopKeys = { get: ["workshop"] as const, space: ["workshop-space"] as const };

/** Read again every other second while something is being done to it. */
export function useWorkshop() {
  return useQuery({
    queryKey: workshopKeys.get,
    queryFn: () => unwrap(api.GET("/api/v1/workshop")),
    refetchInterval: (q) => (q.state.data?.working ? 2000 : false),
  });
}

/** The space it takes and its snapshots, measured once nothing is being done to it. */
export function useWorkshopSpace(enabled: boolean, working: string | null) {
  return useQuery({
    queryKey: [...workshopKeys.space, working],
    queryFn: () => unwrap(api.GET("/api/v1/workshop/space")),
    enabled: enabled && working === null,
    staleTime: 0,
    placeholderData: (previous) => previous,
  });
}

export function useWorkOnWorkshop() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: WorkshopWork) => unwrap(api.POST("/api/v1/workshop/work", { body })),
    onSuccess: (data) => {
      qc.setQueryData(workshopKeys.get, data);
      return qc.invalidateQueries({ queryKey: workshopKeys.space });
    },
  });
}

// Science kits (ADR-0100)

export type ScienceKits = Schemas["ScienceKits"];
export type ScienceKit = Schemas["ScienceKit"];

export type InstanceFeature = Schemas["InstanceFeature"];
const instanceFeaturesKey = ["admin", "features"] as const;

/** What can be turned on or off for everyone (ADR-0157), whichever switch it has. */
export function useInstanceFeatures() {
  return useQuery({
    queryKey: instanceFeaturesKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/features")),
  });
}

/** A feature changes what other screens offer: they are asked again. */
export function useSetInstanceFeature() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, on }: { id: string; on: boolean }) =>
      unwrap(api.PUT("/api/v1/admin/features/{id}", { params: { path: { id } }, body: { on } })),
    onSuccess: (now) => {
      qc.setQueryData(instanceFeaturesKey, now);
      void qc.invalidateQueries({ predicate: (q) => q.queryKey[1] !== instanceFeaturesKey[1] });
    },
  });
}

export type OfferedFeature = Schemas["OfferedFeature"];
const offeredKey = ["features"] as const;

/** Everything Bragnan can do here, on or off, as everybody sees it (ADR-0238). */
export function useOfferedFeatures() {
  return useQuery({ queryKey: offeredKey, queryFn: () => unwrap(api.GET("/api/v1/features")) });
}

/** Asks the administrators to turn a feature on. */
export function useAskForFeature() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, note }: { id: string; note: string }) =>
      unwrap(api.POST("/api/v1/features/{id}/ask", { params: { path: { id } }, body: { note } })),
    onSuccess: (now) => qc.setQueryData(offeredKey, now),
  });
}

const kitsKey = ["admin", "kits"] as const;

/** Read again while the worker installs or removes one. */
export function useScienceKits() {
  return useQuery({
    queryKey: kitsKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/kits")),
    refetchInterval: (q) =>
      q.state.data?.kits.some((k) => k.state && ["waiting", "installing", "removing"].includes(k.state))
        ? 3000
        : false,
  });
}

export function useInstallScienceKit() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.POST("/api/v1/admin/kits/{id}", { params: { path: { id } } })),
    onSuccess: (data) => qc.setQueryData(kitsKey, data),
  });
}

export function useRemoveScienceKit() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/admin/kits/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: kitsKey }),
  });
}

// MCP servers (C-003)

export type McpServers = Schemas["McpServers"];
export type McpServer = Schemas["McpServer"];
export type McpToolEntry = Schemas["McpToolEntry"];
export type McpServerInput = Schemas["McpServerInput"];
export type McpServerUpdate = Schemas["McpServerUpdate"];

const mcpKey = ["mcp", "servers"] as const;

export function useMcpServers() {
  return useQuery({ queryKey: mcpKey, queryFn: () => unwrap(api.GET("/api/v1/mcp/servers")) });
}

function useMcpMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      // An account signed in to goes with what used it (Connected accounts).
      void qc.invalidateQueries({ queryKey: ["oauth"] });
      return qc.invalidateQueries({ queryKey: mcpKey });
    },
  });
}

export function useCreateMcpServer() {
  return useMcpMutation((body: McpServerInput) => unwrap(api.POST("/api/v1/mcp/servers", { body })));
}

export function useUpdateMcpServer() {
  return useMcpMutation((b: { id: string; body: McpServerUpdate }) =>
    unwrap(api.PATCH("/api/v1/mcp/servers/{id}", { params: { path: { id: b.id } }, body: b.body })),
  );
}

/** What can happen in a connected service, asked now. */
export function useMcpEvents(id: string | null) {
  return useQuery({
    queryKey: [...mcpKey, id, "events"],
    enabled: id !== null,
    retry: false,
    // The service is asked each time: not again for a field that takes the focus back.
    staleTime: 60_000,
    queryFn: () => unwrap(api.GET("/api/v1/mcp/servers/{id}/events", { params: { path: { id: id ?? "" } } })),
  });
}

export function useCheckMcpServer() {
  return useMcpMutation((id: string) =>
    unwrap(api.POST("/api/v1/mcp/servers/{id}/check", { params: { path: { id } } })),
  );
}

export function useAcceptMcpTools() {
  return useMcpMutation((id: string) =>
    unwrap(api.POST("/api/v1/mcp/servers/{id}/accept", { params: { path: { id } } })),
  );
}

/** Connects a server the assistant proposed; one with a sign-in answers `sign_in_required`. */
export function useApproveMcpServer() {
  return useMcpMutation((b: { id: string; body: { token: string | null } }) =>
    unwrap(api.POST("/api/v1/mcp/servers/{id}/approve", { params: { path: { id: b.id } }, body: b.body })),
  );
}

export function useDeleteMcpServer() {
  return useMcpMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/mcp/servers/{id}", { params: { path: { id } } })),
  );
}

/** Adds a server that asks for a sign-in; the browser then goes to its authorization server. */
export function useMcpSignIn() {
  return useMcpMutation((body: { name: string; url: string }) =>
    unwrap(api.POST("/api/v1/mcp/servers/sign-in", { body })),
  );
}

export function useMcpSignInAgain() {
  return useMcpMutation((id: string) =>
    unwrap(api.POST("/api/v1/mcp/servers/{id}/sign-in", { params: { path: { id } } })),
  );
}

// The screens of connected servers in answers (ADR-0165).

export type McpScreen = Schemas["McpScreen"];

export function useMcpScreen(id: string) {
  return useQuery({
    queryKey: ["mcp", "screens", id],
    queryFn: () => unwrap(api.GET("/api/v1/mcp/screens/{id}", { params: { path: { id } } })),
    // What a call gave does not change.
    staleTime: Infinity,
    retry: (n, e) => n < 2 && !(e instanceof ApiError && e.status === 404),
  });
}

/** The page of a screen, for a frame of its own. */
export const mcpScreenPage = (id: string) => `/api/v1/mcp/screens/${id}/page`;

/** Calls a tool of the same server for a screen. */
export function callFromMcpScreen(
  id: string,
  tool: string,
  args: Record<string, unknown>,
  confirmed: boolean,
) {
  return unwrap(
    api.POST("/api/v1/mcp/screens/{id}/call", {
      params: { path: { id } },
      body: { tool, args: args as never, confirmed },
    }),
  );
}

// OAuth connections (C-005): accounts at other services Bragnan signs in to for you.

export type OAuthConnection = Schemas["OAuthConnection"];

const oauthKey = ["oauth", "connections"] as const;

/** Which providers the administrator set up for email sign-in. */
export function useOAuthProviders() {
  return useQuery({
    queryKey: ["oauth", "providers"],
    queryFn: () => unwrap(api.GET("/api/v1/oauth/providers")),
    staleTime: 5 * 60_000,
  });
}

export function useOAuthConnections() {
  return useQuery({ queryKey: oauthKey, queryFn: () => unwrap(api.GET("/api/v1/oauth/connections")) });
}

/** What uses a connection changes with it: accounts, calendars, contacts, drives, APIs, models and MCP servers are read again. */
function useOAuthMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["oauth"] });
      void qc.invalidateQueries({ queryKey: ["mail"] });
      void qc.invalidateQueries({ queryKey: mcpKey });
      void qc.invalidateQueries({ queryKey: apisKey });
      void qc.invalidateQueries({ queryKey: calendarKeys.all });
      void qc.invalidateQueries({ queryKey: contactKeys.all });
      void qc.invalidateQueries({ queryKey: driveKeys.all });
      void providersChanged(qc);
    },
  });
}

export function useCheckOAuthConnection() {
  return useOAuthMutation((id: string) =>
    unwrap(api.POST("/api/v1/oauth/connections/{id}/check", { params: { path: { id } } })),
  );
}

export function useDeleteOAuthConnection() {
  return useOAuthMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/oauth/connections/{id}", { params: { path: { id } } })),
  );
}

/** Starts an email sign-in at Google or Microsoft; the browser then goes there. */
export function useStartMailOAuth() {
  return useMutation({
    mutationFn: (body: { provider: "google" | "microsoft"; label?: string; account_id?: string | null }) =>
      unwrap(api.POST("/api/v1/mail/accounts/oauth", { body: { label: "", ...body } })),
  });
}

// Calendars (ADR-0071): your own calendar, connected accounts, and the events of a range.

export type CalendarAccount = Schemas["CalendarAccount"];
export type CalendarInfo = Schemas["CalendarInfo"];
export type CalendarOccurrence = Schemas["CalendarOccurrence"];
export type CalendarEvent = Schemas["CalendarEvent"];
export type CalendarEventBody = Schemas["CalendarEventBody"];
export type NewCalendarAccount = Schemas["NewCalendarAccount"];
export type CalendarRepeat = Schemas["CalendarRepeat"];

export const calendarKeys = {
  all: ["calendar"] as const,
  accounts: ["calendar", "accounts"] as const,
  events: (from: string, to: string) => ["calendar", "events", from, to] as const,
};

export function useCalendarAccounts() {
  return useQuery({
    queryKey: calendarKeys.accounts,
    queryFn: () => unwrap(api.GET("/api/v1/calendar/accounts")),
  });
}

/** The occurrences of the shown calendars between two instants (repeats expanded). */
export function useCalendarEvents(from: string, to: string) {
  return useQuery({
    queryKey: calendarKeys.events(from, to),
    queryFn: () => unwrap(api.GET("/api/v1/calendar/events", { params: { query: { from, to } } })),
    placeholderData: (previous) => previous,
    refetchInterval: LIVE_REREAD_MS,
  });
}

/** Everything about calendars is reloaded after a change: accounts, calendars and events. */
function useCalendarMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: calendarKeys.all });
      void qc.invalidateQueries({ queryKey: ["oauth"] });
    },
  });
}

export function useCreateCalendarAccount() {
  return useCalendarMutation((body: NewCalendarAccount) =>
    unwrap(api.POST("/api/v1/calendar/accounts", { body })),
  );
}

export function useUpdateCalendarAccount() {
  return useCalendarMutation((b: { id: string; label?: string; password?: string }) =>
    unwrap(
      api.PATCH("/api/v1/calendar/accounts/{id}", {
        params: { path: { id: b.id } },
        body: { label: b.label ?? null, password: b.password ?? null },
      }),
    ),
  );
}

export function useSyncCalendarAccount() {
  return useCalendarMutation((id: string) =>
    unwrap(api.POST("/api/v1/calendar/accounts/{id}/sync", { params: { path: { id } } })),
  );
}

export function useDeleteCalendarAccount() {
  return useCalendarMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/calendar/accounts/{id}", { params: { path: { id } } })),
  );
}

export function useUpdateCalendar() {
  return useCalendarMutation((b: { id: string; shown?: boolean; color?: string }) =>
    unwrap(
      api.PATCH("/api/v1/calendar/calendars/{id}", {
        params: { path: { id: b.id } },
        body: { shown: b.shown ?? null, color: b.color ?? null },
      }),
    ),
  );
}

export function useCreateCalendarEvent() {
  return useCalendarMutation((body: CalendarEventBody) =>
    unwrap(api.POST("/api/v1/calendar/events", { body })),
  );
}

export function useUpdateCalendarEvent() {
  return useCalendarMutation((b: { id: string; body: CalendarEventBody }) =>
    unwrap(api.PATCH("/api/v1/calendar/events/{id}", { params: { path: { id: b.id } }, body: b.body })),
  );
}

export function useDeleteCalendarEvent() {
  return useCalendarMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/calendar/events/{id}", { params: { path: { id } } })),
  );
}

/** Loads one event to change it (the occurrence shown does not hold its repeat rule). */
export function useCalendarEvent(id: string | null) {
  return useQuery({
    queryKey: ["calendar", "event", id],
    enabled: Boolean(id),
    queryFn: () => unwrap(api.GET("/api/v1/calendar/events/{id}", { params: { path: { id: id! } } })),
  });
}

/** Starts a calendar sign-in at Google or Microsoft; the browser then goes there. */
export function useStartCalendarOAuth() {
  return useMutation({
    mutationFn: (body: { provider: "google" | "microsoft"; label?: string; account_id?: string | null }) =>
      unwrap(api.POST("/api/v1/calendar/accounts/oauth", { body: { label: "", ...body } })),
  });
}

// Goals the assistant keeps at (ADR-0193).

export const goalsKey = ["goals"] as const;

/** The person's goals; followed while one of them goes on by itself. */
export function useGoals() {
  return useQuery({
    queryKey: goalsKey,
    queryFn: () => unwrap(api.GET("/api/v1/goals")),
    refetchInterval: LIVE_REREAD_MS,
  });
}

function useGoalMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => void qc.invalidateQueries({ queryKey: goalsKey }),
  });
}

export function useCreateGoal() {
  return useGoalMutation((body: Schemas["NewGoal"]) => unwrap(api.POST("/api/v1/goals", { body })));
}

export function useChangeGoal() {
  return useGoalMutation(({ id, ...body }: { id: string } & Schemas["GoalChange"]) =>
    unwrap(api.PATCH("/api/v1/goals/{id}", { params: { path: { id } }, body })),
  );
}

/** Forgets a goal that is over. */
export function useDeleteGoal() {
  return useGoalMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/goals/{id}", { params: { path: { id } } })),
  );
}

// Calls the assistant joins (ADR-0222).

export type AttendedCall = Schemas["AttendedCall"];

const attendedKey = ["attended-calls"] as const;

/** The calls the assistant joined; followed while it is in one. */
export function useAttendedCalls() {
  return useQuery({
    queryKey: attendedKey,
    queryFn: () => unwrap(api.GET("/api/v1/attended-calls")),
    refetchInterval: (q) => (q.state.data?.calls.some((c) => c.state !== "over") ? 4_000 : false),
  });
}

function useAttendedMutation(fn: (id: string) => Promise<unknown>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => void qc.invalidateQueries({ queryKey: attendedKey }),
  });
}

export function useLeaveCall() {
  return useAttendedMutation((id) =>
    unwrap(api.POST("/api/v1/attended-calls/{id}/leave", { params: { path: { id } } })),
  );
}

/** Its words go to Files once more: there was no room for them. */
export function useKeepCall() {
  return useAttendedMutation((id) =>
    unwrap(api.POST("/api/v1/attended-calls/{id}/keep", { params: { path: { id } } })),
  );
}

export function useForgetCall() {
  return useAttendedMutation((id) =>
    unwrap(api.DELETE("/api/v1/attended-calls/{id}", { params: { path: { id } } })),
  );
}

// Packs (ADR-0211): skills, automations, connections and instructions that go together.

export type PackView = Schemas["PackView"];
export type PackItem = Schemas["PackItem"];
export type PackPart = Schemas["PackPart"];
/** The file of a pack, as it was read: the server says whether it is one. */
export type PackFile = Schemas["Pack"];

const packsKey = ["packs"] as const;

export function usePacks() {
  return useQuery({ queryKey: packsKey, queryFn: () => unwrap(api.GET("/api/v1/packs")) });
}

/** What a file holds: nothing is added yet. */
export function useReadPack() {
  return useMutation({
    mutationFn: (body: PackFile) => unwrap(api.POST("/api/v1/packs/read", { body })),
  });
}

/** What a pack brought shows at once where it now is. */
function usePackMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      for (const key of ["packs", "skills", "automations", "apis", "memory"])
        void qc.invalidateQueries({ queryKey: [key] });
    },
  });
}

export function useAddPack() {
  return usePackMutation((body: Schemas["PackChoice"]) => unwrap(api.POST("/api/v1/packs", { body })));
}

export function useRemovePack() {
  return usePackMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/packs/{id}", { params: { path: { id } } })),
  );
}

/** What the person has that could go in a pack; asked when they make one. */
export function usePackParts() {
  return useQuery({
    queryKey: [...packsKey, "parts"],
    queryFn: () => unwrap(api.GET("/api/v1/packs/parts")),
  });
}

export function useMakePack() {
  return useMutation({
    mutationFn: (body: Schemas["NewPack"]) => unwrap(api.POST("/api/v1/packs/make", { body })),
  });
}

// Contacts (ADR-0192): the address books of a person, read only.

export type ContactAccount = Schemas["ContactAccount"];
export type ContactCard = Schemas["ContactCard"];

const contactKeys = {
  all: ["contacts"] as const,
  accounts: ["contacts", "accounts"] as const,
  found: (q: string) => ["contacts", "found", q] as const,
};

export function useContactAccounts() {
  return useQuery({
    queryKey: contactKeys.accounts,
    queryFn: () => unwrap(api.GET("/api/v1/contacts/accounts")),
  });
}

/** The contacts that match, or the first ones by name. */
export function useContacts(q: string) {
  return useQuery({
    queryKey: contactKeys.found(q),
    queryFn: () => unwrap(api.GET("/api/v1/contacts", { params: { query: { q } } })),
    placeholderData: (previous) => previous,
  });
}

function useContactMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: contactKeys.all });
      void qc.invalidateQueries({ queryKey: ["oauth"] });
    },
  });
}

export function useCreateContactAccount() {
  return useContactMutation((body: Schemas["NewContactAccount"]) =>
    unwrap(api.POST("/api/v1/contacts/accounts", { body })),
  );
}

/** A vCard file, as a new address book or in the place of an earlier file. */
export function useImportContacts() {
  return useContactMutation(({ file, account_id }: { file: File; account_id?: string }) =>
    unwrap(
      api.POST("/api/v1/contacts/file", {
        params: { query: { label: file.name.replace(/\.(vcf|vcard)$/i, ""), account_id } },
        body: file as unknown as number[],
        bodySerializer: (b: unknown) => b as BodyInit,
        headers: { "content-type": "text/vcard" },
      }),
    ),
  );
}

export function useUpdateContactAccount() {
  return useContactMutation((b: { id: string; label?: string; password?: string }) =>
    unwrap(
      api.PATCH("/api/v1/contacts/accounts/{id}", {
        params: { path: { id: b.id } },
        body: { label: b.label ?? null, password: b.password ?? null },
      }),
    ),
  );
}

export function useSyncContactAccount() {
  return useContactMutation((id: string) =>
    unwrap(api.POST("/api/v1/contacts/accounts/{id}/sync", { params: { path: { id } } })),
  );
}

export function useDeleteContactAccount() {
  return useContactMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/contacts/accounts/{id}", { params: { path: { id } } })),
  );
}

/** Starts a sign-in at Google or Microsoft for their contacts; the browser then goes there. */
export function useStartContactsOAuth() {
  return useMutation({
    mutationFn: (body: { provider: "google" | "microsoft"; label?: string; account_id?: string | null }) =>
      unwrap(api.POST("/api/v1/contacts/accounts/oauth", { body: { label: "", ...body } })),
  });
}

// Bank accounts (ADR-0216): what people's banks say of their accounts, read only.

export type BankSource = Schemas["BankSource"];
export type BankAccount = Schemas["BankAccount"];
export type BankLine = Schemas["BankLine"];
export type Statement = Schemas["Statement"];
export type StatementColumns = Schemas["StatementColumns"];

/** Which lines: words, an account, a way, days. */
export interface BankFilter {
  q: string;
  account: string | null;
  way: "out" | "in" | null;
  from: string;
  to: string;
}

export const bankKeys = {
  all: ["bank"] as const,
  overview: ["bank", "overview"] as const,
  lines: (f: BankFilter) => ["bank", "lines", f] as const,
  banks: (country: string) => ["bank-choices", country] as const,
};

/** The banks and their accounts. */
export function useBank() {
  return useQuery({
    queryKey: bankKeys.overview,
    queryFn: () => unwrap(api.GET("/api/v1/bank")),
    refetchInterval: LIVE_REREAD_MS,
  });
}

export const healthKeys = { all: ["health-data"] as const };

/** What the person's phones sent, and who may read it (ADR-0217). */
export function useHealthData() {
  return useQuery({
    queryKey: [...healthKeys.all, "overview"],
    queryFn: () => unwrap(api.GET("/api/v1/health-data")),
  });
}

export function useHealthDays(from: string, to: string) {
  return useQuery({
    queryKey: [...healthKeys.all, "days", from, to],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => unwrap(api.GET("/api/v1/health-data/days", { params: { query: { from, to } } })),
  });
}

export function useDeleteHealthData() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/health-data")),
    onSuccess: () => void qc.invalidateQueries({ queryKey: healthKeys.all }),
  });
}

export function useBankLines(f: BankFilter) {
  return useInfiniteQuery({
    queryKey: bankKeys.lines(f),
    initialPageParam: 0,
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/v1/bank/lines", {
          params: {
            query: {
              q: f.q,
              account: f.account ?? undefined,
              way: f.way ?? undefined,
              from: f.from || undefined,
              to: f.to || undefined,
              skip: pageParam,
            },
          },
        }),
      ),
    getNextPageParam: (last, pages) =>
      last.more ? pages.reduce((n, p) => n + p.lines.length, 0) : undefined,
    placeholderData: (previous) => previous,
  });
}

/** The banks of a country, asked for once a country is chosen. */
export function useBankChoices(country: string) {
  return useQuery({
    queryKey: bankKeys.banks(country),
    queryFn: () => unwrap(api.GET("/api/v1/bank/banks", { params: { query: { country } } })),
    enabled: country !== "",
    staleTime: 60 * 60 * 1000,
    retry: false,
  });
}

function useBankMutation<T, R>(fn: (v: T) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => void qc.invalidateQueries({ queryKey: bankKeys.all }),
  });
}

export function useConnectSimplefin() {
  return useBankMutation((b: { token: string; label: string; source_id?: string }) =>
    unwrap(api.POST("/api/v1/bank/simplefin", { body: { ...b, source_id: b.source_id ?? null } })),
  );
}

export function useSaveBankKey() {
  return useBankMutation((body: Schemas["NewBankKey"]) => unwrap(api.PUT("/api/v1/bank/key", { body })));
}

export function useForgetBankKey() {
  return useBankMutation(() => unwrap(api.DELETE("/api/v1/bank/key")));
}

/** Asks a bank for its permission; the browser then goes there. */
export function useConnectBank() {
  return useMutation({
    mutationFn: (b: { bank?: string; country?: string; source_id?: string; language: string }) =>
      unwrap(
        api.POST("/api/v1/bank/connect", {
          body: {
            bank: b.bank ?? "",
            country: b.country ?? "",
            label: "",
            source_id: b.source_id ?? null,
            language: b.language,
          },
        }),
      ),
  });
}

const statement = (file: File) => ({
  body: file as unknown as number[],
  bodySerializer: (b: unknown) => b as BodyInit,
  headers: { "content-type": "application/octet-stream" },
});

/** What a statement says, without keeping it. */
export function useLookAtStatement() {
  return useMutation({
    mutationFn: ({ file, columns }: { file: File; columns?: StatementColumns }) =>
      unwrap(
        api.POST("/api/v1/bank/file/look", {
          params: { query: { columns: columns ? JSON.stringify(columns) : undefined } },
          ...statement(file),
        }),
      ),
  });
}

export function useImportStatement() {
  return useBankMutation(
    (b: { file: File; label: string; source_id?: string; columns?: StatementColumns; currency?: string }) =>
      unwrap(
        api.POST("/api/v1/bank/file", {
          params: {
            query: {
              label: b.label,
              source_id: b.source_id,
              columns: b.columns ? JSON.stringify(b.columns) : undefined,
              currency: b.currency,
            },
          },
          ...statement(b.file),
        }),
      ),
  );
}

export function useRenameBankSource() {
  return useBankMutation((b: { id: string; label: string }) =>
    unwrap(
      api.PATCH("/api/v1/bank/sources/{id}", { params: { path: { id: b.id } }, body: { label: b.label } }),
    ),
  );
}

export function useSyncBankSource() {
  return useBankMutation((id: string) =>
    unwrap(api.POST("/api/v1/bank/sources/{id}/sync", { params: { path: { id } } })),
  );
}

export function useRemoveBankSource() {
  return useBankMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/bank/sources/{id}", { params: { path: { id } } })),
  );
}

/** Leaves for a service's sign-in page (same tab: it comes back to the app). */
export function goToSignIn(url: string) {
  window.location.assign(url);
}

export const browserKeys = {
  state: (runId: string) => ["runs", runId, "browser"] as const,
};

/** Whether a run has a browser open, and who drives it (BR-002). */
export function useRunBrowser(runId: string, enabled = true) {
  return useQuery({
    queryKey: browserKeys.state(runId),
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}/browser", { params: { path: { id: runId } } })),
    enabled,
    refetchInterval: enabled ? 5_000 : false,
  });
}

export type LinkPreview = Schemas["LinkPreviewDto"];

/** What a link in the answer of a request leads to: null when there is nothing to tell (ADR-0235). */
const linkPreview = (runId: string, url: string) => ({
  queryKey: ["runs", runId, "link", url] as const,
  queryFn: async (): Promise<LinkPreview | null> => {
    try {
      return await unwrap(
        api.GET("/api/v1/runs/{id}/link", { params: { path: { id: runId }, query: { url } } }),
      );
    } catch (err) {
      if (err instanceof ApiError && err.status === 404) return null;
      throw err;
    }
  },
  // The server read the page once, and keeps what it said.
  staleTime: Infinity,
  retry: false,
});

export function useLinkPreview(runId: string, url: string) {
  return useQuery(linkPreview(runId, url));
}

export function useLinkPreviews(runId: string, urls: string[], enabled: boolean) {
  return useQueries({ queries: urls.map((url) => ({ ...linkPreview(runId, url), enabled })) });
}

export type RunSource = Schemas["SourceDto"];

/** The pages a request opened, then the other results of its searches (ADR-0235). */
export function useRunSources(runId: string) {
  return useQuery({
    queryKey: ["runs", runId, "sources"] as const,
    queryFn: () => unwrap(api.GET("/api/v1/runs/{id}/sources", { params: { path: { id: runId } } })),
    staleTime: 30_000,
  });
}

/** What the assistant saw last of the person's own screen, while it works on a request (ADR-0147). */
export function useRunSight(runId: string, enabled: boolean) {
  const qc = useQueryClient();
  const queryKey = ["runs", runId, "sight"] as const;
  return useQuery({
    queryKey,
    queryFn: async () => {
      const last = qc.getQueryData<Schemas["ComputerSight"]>(queryKey);
      const answer = await api.GET("/api/v1/runs/{id}/computer", {
        params: { path: { id: runId }, query: { after: last?.id } },
      });
      // The one that is shown already is still the last.
      return last && answer.response.status === 204 ? last : unwrap(Promise.resolve(answer));
    },
    enabled,
    // Nothing of a screen stays in the memory of the page.
    gcTime: 0,
    refetchInterval: enabled ? 2_000 : false,
  });
}

/** Takes over the page of a run's browser, or gives it back to the assistant. */
export function useBrowserControl(runId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (take: boolean) =>
      unwrap(
        api.POST("/api/v1/runs/{id}/browser/control", { params: { path: { id: runId } }, body: { take } }),
      ),
    onSuccess: (state) => qc.setQueryData(browserKeys.state(runId), state),
  });
}

/** Sends a click, a wheel turn, a key or text to the page (only while the person has control). */
export function sendBrowserInput(runId: string, input: Schemas["BrowserInput"]) {
  return unwrap(
    api.POST("/api/v1/runs/{id}/browser/input", { params: { path: { id: runId } }, body: input }),
  );
}

/** Sends a file of this device to the browser the person drives, with its progress; the page gets it with [`giveBrowserFiles`]. */
export function sendBrowserFile(
  runId: string,
  file: File,
  onProgress?: (fraction: number) => void,
  signal?: AbortSignal,
) {
  const q = new URLSearchParams({ name: file.name, size: String(file.size) });
  return sendFile<Schemas["BrowserFile"]>(
    `/api/v1/runs/${runId}/browser/files?${q.toString()}`,
    file,
    onProgress,
    signal,
  );
}

/** The same with one of the person's Files, which the server reads itself. */
export function sendBrowserStoredFile(runId: string, file_id: string) {
  return unwrap(
    api.POST("/api/v1/runs/{id}/browser/files/stored", {
      params: { path: { id: runId } },
      body: { file_id },
    }),
  );
}

/** Answers the page that asks for files with those that were sent. */
export function giveBrowserFiles(runId: string, body: Schemas["GiveBrowserFiles"]) {
  return unwrap(api.POST("/api/v1/runs/{id}/browser/files/give", { params: { path: { id: runId } }, body }));
}

/** Leaves the page without an answer (`id`), and takes back what was sent for it. */
export function dropBrowserFiles(runId: string, body: Schemas["DropBrowserFiles"]) {
  return unwrap(api.POST("/api/v1/runs/{id}/browser/files/drop", { params: { path: { id: runId } }, body }));
}

export const browserSettingsKey = ["browser", "settings"] as const;

/** Whether pictures of the assistant's browser steps are kept, and for how long (BR-003). */
export function useBrowserSettings() {
  return useQuery({
    queryKey: browserSettingsKey,
    queryFn: () => unwrap(api.GET("/api/v1/browser/settings")),
  });
}

export function useSetBrowserSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["BrowserSettingsUpdate"]) =>
      unwrap(api.PUT("/api/v1/browser/settings", { body })),
    onSuccess: (s) => qc.setQueryData(browserSettingsKey, s),
  });
}

export function useDeleteBrowserRecordings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/browser/recordings")),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: browserSettingsKey });
      void qc.invalidateQueries({ queryKey: fileKeys.all });
    },
  });
}

const browserSitesKey = ["browser", "sites"] as const;
export type BrowserSite = Schemas["BrowserSiteDto"];

/** The sites that remember the person in the assistant's browser, and whether they may (ADR-0152). */
export function useBrowserSites() {
  return useQuery({
    queryKey: browserSitesKey,
    queryFn: () => unwrap(api.GET("/api/v1/browser/sites")),
  });
}

export function useSetBrowserSites() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (keep: boolean) => unwrap(api.PUT("/api/v1/browser/sites", { body: { keep } })),
    onSuccess: (s) => qc.setQueryData(browserSitesKey, s),
  });
}

/** Forgets one site, or all of them (`null`). */
export function useForgetBrowserSites() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: async (id: string | null) => {
      if (id === null) await unwrap(api.DELETE("/api/v1/browser/sites"));
      else await unwrap(api.DELETE("/api/v1/browser/sites/{id}", { params: { path: { id } } }));
    },
    onSettled: () => qc.invalidateQueries({ queryKey: browserSitesKey }),
  });
}

// --- Voice (VO-001) ---

export const voiceKeys = {
  settings: ["voice", "settings"] as const,
  local: ["voice", "local"] as const,
  wake: ["voice", "wake"] as const,
  talk: ["voice", "talk"] as const,
};

export type VoiceSettings = Schemas["VoiceSettingsDto"];
export type LocalVoice = Schemas["LocalVoiceDto"];

export function useVoiceSettings(enabled = true) {
  return useQuery({
    queryKey: voiceKeys.settings,
    queryFn: () => unwrap(api.GET("/api/v1/voice/settings")),
    enabled,
    staleTime: 60_000,
  });
}

export function useSetVoiceSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["VoiceSettings"]) => unwrap(api.PUT("/api/v1/voice/settings", { body })),
    onSuccess: (s) => qc.setQueryData(voiceKeys.settings, s),
  });
}

/** What the person talks with in real time, and what they could (ADR-0203). */
export function useTalk(enabled = true) {
  return useQuery({
    queryKey: voiceKeys.talk,
    queryFn: () => unwrap(api.GET("/api/v1/voice/talk")),
    enabled,
  });
}

export function useSetTalk() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["TalkChoice"]) => unwrap(api.PUT("/api/v1/voice/talk", { body })),
    onSuccess: (talk) => qc.setQueryData(voiceKeys.talk, talk),
  });
}

/** The phrase that wakes Bragnan (ADR-0146). */
export function useWakePhrase() {
  return useQuery({
    queryKey: voiceKeys.wake,
    queryFn: () => unwrap(api.GET("/api/v1/voice/wake")),
    staleTime: 60_000,
  });
}

export function useSetWakePhrase() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["WakePhrase"]) => unwrap(api.PUT("/api/v1/voice/wake", { body })),
    onSuccess: (w) => qc.setQueryData(voiceKeys.wake, w),
  });
}

export function useForgetWakePhrase() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/v1/voice/wake")),
    onSuccess: () => qc.invalidateQueries({ queryKey: voiceKeys.wake }),
  });
}

/** They read what their browser's recognition does with what they say: it is not said again. */
export function useTellSystemVoice() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/voice/system-told")),
    onSuccess: (s) => qc.setQueryData(voiceKeys.settings, s),
  });
}

/** The instance's voice service; checked again every few seconds while a model downloads. */
export function useLocalVoice(enabled = true) {
  return useQuery({
    queryKey: voiceKeys.local,
    queryFn: () => unwrap(api.GET("/api/v1/voice/local")),
    enabled,
    refetchInterval: (q) => {
      const d = q.state.data;
      return d && (d.installing.length > 0 || d.status?.models.some((m) => m.receiving)) ? 3000 : false;
    },
  });
}

export function useInstallVoiceModel() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/voice/local/models/{id}", { params: { path: { id } } })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: voiceKeys.local }),
  });
}

export function useRemoveVoiceModel() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/voice/local/models/{id}", { params: { path: { id } } })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: voiceKeys.local }),
  });
}

export function useBenchmarkVoiceModel() {
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/voice/local/models/{id}/benchmark", { params: { path: { id } } })),
  });
}

/** Turns a recording into text with the caller's voice settings (the audio is not kept). */
export async function transcribeAudio(
  audio: Blob,
  language?: string,
  /**
   * `seconds`: how long it lasts, which a provider's price is counted with. `preview`: it goes on, and its words so
   * far are only looked at.
   */
  { seconds, preview }: { seconds?: number; preview?: boolean } = {},
): Promise<string> {
  const query = { language: language ?? null, seconds: seconds ?? null, preview: preview || undefined };
  const res = await unwrap(
    api.POST("/api/v1/voice/transcribe", {
      params: { query },
      body: audio as unknown as number[],
      bodySerializer: (b: unknown) => b as BodyInit,
      headers: { "content-type": audio.type || "audio/webm" },
    }),
  );
  return res.text;
}

/** Speech for a piece of text with the caller's voice settings. */
export async function speakText(
  text: string,
  { language, onlyLanguage, signal }: { language?: string; onlyLanguage?: boolean; signal?: AbortSignal },
): Promise<Blob> {
  return (await unwrap(
    api.POST("/api/v1/voice/speak", {
      body: { text, language: language ?? null, only_language: onlyLanguage ?? false },
      parseAs: "blob",
      signal,
    }),
  )) as Blob;
}

// ── Drives (ADR-0072) ────────────────────────────────────────────────────────

export type Drive = Schemas["Drive"];
export type DriveKind = Schemas["DriveKind"];
export type DriveEntry = Schemas["DriveEntry"];
export type DriveShare = Schemas["DriveShare"];

export const driveKeys = {
  all: ["drives"] as const,
  list: ["drives", "list"] as const,
  items: (id: string, folder: string) => ["drives", "items", id, folder] as const,
  search: (id: string, q: string) => ["drives", "search", id, q] as const,
  shares: (id: string) => ["drives", "shares", id] as const,
};

/** The caller's drives, those shared with them, and which kinds can be connected. */
export function useDrives() {
  return useQuery({ queryKey: driveKeys.list, queryFn: () => unwrap(api.GET("/api/v1/drives")) });
}

export function useDriveItems(id: string, folder: string) {
  return useQuery({
    queryKey: driveKeys.items(id, folder),
    queryFn: () =>
      unwrap(api.GET("/api/v1/drives/{id}/items", { params: { path: { id }, query: { folder } } })),
    retry: false,
  });
}

/**
 * The names of the folders on the way to an open one, read in the listing of the folder above each:
 * an address only has their ids. A listing already shown is not asked again.
 */
export function useDriveFolderNames(id: string, trail: string[]): Record<string, string> {
  return useQueries({
    queries: trail.map((_, i) => {
      const folder = trail[i - 1] ?? "";
      return {
        queryKey: driveKeys.items(id, folder),
        queryFn: () =>
          unwrap(api.GET("/api/v1/drives/{id}/items", { params: { path: { id }, query: { folder } } })),
        retry: false,
        staleTime: 60_000,
      };
    }),
    combine: (listings) =>
      Object.fromEntries(
        listings.flatMap((l, i) => {
          const name = l.data?.entries.find((e) => e.id === trail[i])?.name;
          return name ? [[trail[i]!, name]] : [];
        }),
      ),
  });
}

export function useDriveSearch(id: string, q: string) {
  return useQuery({
    queryKey: driveKeys.search(id, q),
    enabled: q.length > 0,
    queryFn: () => unwrap(api.GET("/api/v1/drives/{id}/search", { params: { path: { id }, query: { q } } })),
    retry: false,
  });
}

/** Where a drive's file is served (same origin; the type comes from its bytes). */
export function driveContentUrl(id: string, item: string, download = false): string {
  const q = new URLSearchParams({ item });
  if (download) q.set("download", "true");
  return `/api/v1/drives/${id}/content?${q.toString()}`;
}

export function uploadToDrive(
  id: string,
  file: File,
  folder: string,
  onProgress?: (fraction: number) => void,
): Promise<DriveEntry> {
  const q = new URLSearchParams({ folder, name: file.name });
  return sendFile<DriveEntry>(`/api/v1/drives/${id}/upload?${q.toString()}`, file, onProgress);
}

function useDrivesMutation<A, R>(fn: (a: A) => Promise<R>, alsoFiles = false) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: driveKeys.all });
      void qc.invalidateQueries({ queryKey: ["oauth"] });
      if (alsoFiles) void qc.invalidateQueries({ queryKey: fileKeys.all });
    },
  });
}

export function useAddWebDavDrive() {
  return useDrivesMutation((body: Schemas["NewWebDavDrive"]) =>
    unwrap(api.POST("/api/v1/drives/webdav", { body })),
  );
}

export function useAddS3Drive() {
  return useDrivesMutation((body: Schemas["NewS3Drive"]) => unwrap(api.POST("/api/v1/drives/s3", { body })));
}

export function useStartDriveSignIn() {
  return useMutation({
    mutationFn: (body: { kind: DriveKind; label?: string; drive_id?: string | null }) =>
      unwrap(api.POST("/api/v1/drives/oauth", { body: { label: "", ...body } })),
  });
}

export function useRenameDrive() {
  return useDrivesMutation(({ id, label }: { id: string; label: string }) =>
    unwrap(api.PATCH("/api/v1/drives/{id}", { params: { path: { id } }, body: { label } })),
  );
}

export function useRemoveDrive() {
  return useDrivesMutation((id: string) =>
    unwrap(api.DELETE("/api/v1/drives/{id}", { params: { path: { id } } })),
  );
}

export function useTestDrive() {
  return useDrivesMutation((id: string) =>
    unwrap(api.POST("/api/v1/drives/{id}/test", { params: { path: { id } } })),
  );
}

export function useRenameDriveItem() {
  return useDrivesMutation(({ id, item, name }: { id: string; item: string; name: string }) =>
    unwrap(api.POST("/api/v1/drives/{id}/rename", { params: { path: { id } }, body: { item, name } })),
  );
}

export function useDeleteDriveItem() {
  return useDrivesMutation(({ id, item }: { id: string; item: string }) =>
    unwrap(api.DELETE("/api/v1/drives/{id}/items", { params: { path: { id }, query: { item } } })),
  );
}

/** Copies a drive's file into Bragnan's files (counted in the quota, scanned like an upload). */
export function useImportFromDrive() {
  return useDrivesMutation(
    ({ id, item, folder_id }: { id: string; item: string; folder_id?: string | null }) =>
      unwrap(api.POST("/api/v1/drives/{id}/import", { params: { path: { id } }, body: { item, folder_id } })),
    true,
  );
}

/** Copies one of Bragnan's files into a folder of a drive. */
export function useExportToDrive() {
  return useDrivesMutation(({ id, file_id, folder }: { id: string; file_id: string; folder: string }) =>
    unwrap(api.POST("/api/v1/drives/{id}/export", { params: { path: { id } }, body: { file_id, folder } })),
  );
}

export function useDriveShares(id: string, enabled: boolean) {
  return useQuery({
    queryKey: driveKeys.shares(id),
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/drives/{id}/shares", { params: { path: { id } } })),
  });
}

export function useSetDriveShares() {
  return useDrivesMutation(({ id, shares }: { id: string; shares: DriveShare[] }) =>
    unwrap(api.PUT("/api/v1/drives/{id}/shares", { params: { path: { id } }, body: { shares } })),
  );
}

// ---- Addresses on the instance's own domain, through Relaynest (ADR-0074)

export type AddressesAdmin = Schemas["AddressesAdmin"];
export type MailProvider = Schemas["MailProvider"];
export type MailDomain = Schemas["MailDomain"];
export type OwnAddresses = Schemas["OwnAddresses"];
export type OwnAddress = Schemas["OwnAddress"];
export type NewOwnAddress = Schemas["NewOwnAddress"];
export type OwnMessage = Schemas["OwnMessage"];

const addressesAdminKey = ["addresses", "admin"] as const;
const myAddressesKey = ["addresses", "mine"] as const;
const myMessagesKey = ["addresses", "messages"] as const;

export function useAddressesAdmin() {
  return useQuery({
    queryKey: addressesAdminKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/addresses")),
  });
}

export function useSetUpAddressesDomain() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: Schemas["AddressesDomainRequest"]) =>
      unwrap(api.POST("/api/v1/admin/addresses/domain", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: ["addresses"] }),
  });
}

export function useCheckAddressesDomain() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/admin/addresses/check")),
    onSuccess: (domain) =>
      qc.setQueryData<AddressesAdmin>(addressesAdminKey, (old) => (old ? { ...old, domain } : old)),
  });
}

export function useMyAddresses() {
  return useQuery({
    queryKey: myAddressesKey,
    queryFn: () => unwrap(api.GET("/api/v1/me/addresses")),
  });
}

export function useCreateAddress() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: NewOwnAddress) => unwrap(api.POST("/api/v1/me/addresses", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: myAddressesKey }),
  });
}

export function useRemoveAddress() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/me/addresses/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: myAddressesKey }),
  });
}

export function useMyMessages(page: number, enabled: boolean) {
  return useQuery({
    queryKey: [...myMessagesKey, page],
    queryFn: () => unwrap(api.GET("/api/v1/me/addresses/messages", { params: { query: { page } } })),
    enabled,
  });
}

export function useMyMessage(id: string | null) {
  return useQuery({
    queryKey: [...myMessagesKey, "one", id],
    queryFn: () => unwrap(api.GET("/api/v1/me/addresses/messages/{id}", { params: { path: { id: id! } } })),
    enabled: Boolean(id),
  });
}

/** Sends once per `key`: the form keeps one key while it is open, so a second click sends nothing. */
export function useSendFromAddress() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ key, ...body }: Schemas["OwnMessageSend"] & { key: string }) =>
      unwrap(api.POST("/api/v1/me/addresses/messages", { body, headers: { "idempotency-key": key } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: myMessagesKey }),
  });
}

// ── The instance's domains (ADR-0075) ────────────────────────────────────────

export type InstanceDomains = Schemas["InstanceDomains"];
export type InstanceDomain = Schemas["InstanceDomain"];
export type DomainToChange = Schemas["DomainToChange"];
export type DomainRecord = Schemas["DomainRecord"];
export type DomainRecordCheck = Schemas["DomainRecordCheck"];

export type InstanceSubscription = Schemas["InstanceSubscription"];
export type HostedSubscription = Schemas["HostedSubscription"];

/** The subscription of a hosted instance (ADR-0148), read at the service that hosts it. */
export function useInstanceSubscription() {
  return useQuery({
    queryKey: ["hosting", "subscription"],
    queryFn: () => unwrap(api.GET("/api/v1/admin/subscription")),
    // A change of plan is followed until it is done; nothing is asked again otherwise.
    refetchInterval: ({ state }) => (state.data?.subscription?.changing_to ? 30_000 : false),
  });
}

const domainsKey = ["domains"] as const;

export function useInstanceDomains() {
  return useQuery({
    queryKey: domainsKey,
    queryFn: () => unwrap(api.GET("/api/v1/admin/domains")),
  });
}

export function useAddInstanceDomain() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (domain: string) => unwrap(api.POST("/api/v1/admin/domains", { body: { domain } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: domainsKey }),
  });
}

/** Looks the domain's records up now; the answer says, for each one, what the DNS shows. */
export function useCheckInstanceDomain() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/admin/domains/{id}/check", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: domainsKey }),
  });
}

export function useDomainForMail() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/admin/domains/{id}/mail", { params: { path: { id } } })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: domainsKey });
      void qc.invalidateQueries({ queryKey: addressesAdminKey });
    },
  });
}

/** Lets people put a page on the web at a domain, or stops (ADR-0270). */
export function useDomainForPages() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, on }: { id: string; on: boolean }) =>
      unwrap(api.PUT("/api/v1/admin/domains/{id}/pages", { params: { path: { id } }, body: { on } })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: domainsKey });
      // The window that puts a page on the web offers it.
      void qc.invalidateQueries({ queryKey: ["pages"] });
    },
  });
}

export function useMakeDomainMain() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, password }: { id: string; password?: string | null }) =>
      unwrap(api.POST("/api/v1/admin/domains/{id}/main", { params: { path: { id } }, body: { password } })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: domainsKey });
      // Its window opens and starts the job at the same moment: the state may be read for the first time then.
      void readAgain(qc, serverKey);
      // The email domain's form offers the instance's domains.
      void qc.invalidateQueries({ queryKey: addressesAdminKey });
    },
  });
}

/** Everything that knew the former main domain was changed. */
export function useSettleFormerDomain() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/admin/domains/{id}/settled", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: domainsKey }),
  });
}

export function useServeDomainOnPlatform() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/admin/domains/{id}/platform", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: domainsKey }),
  });
}

export function useRemoveInstanceDomain() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE("/api/v1/admin/domains/{id}", { params: { path: { id } } })),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: domainsKey });
      void qc.invalidateQueries({ queryKey: addressesAdminKey });
    },
  });
}

// ── GitHub (ADR-0078) ───────────────────────────────────────────────────────

export type GithubAdmin = Schemas["GithubAdmin"];
export type GithubStatus = Schemas["GithubStatus"];
export type GithubInstallation = Schemas["GithubInstallation"];
export type GithubRepository = Schemas["GithubRepository"];
export type GithubDraftLink = Schemas["GithubDraftLink"];

export const githubKeys = {
  all: ["github"] as const,
  admin: ["github", "admin"] as const,
  status: ["github", "status"] as const,
  repositories: ["github", "repositories"] as const,
  draft: (id: string) => ["github", "draft", id] as const,
};

/** The instance's GitHub App, for administrators. */
export function useGithubAdmin(enabled = true) {
  return useQuery({
    queryKey: githubKeys.admin,
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/admin/github")),
  });
}

/** Where the browser goes to register the app on GitHub (a page of the API that posts the manifest). */
export function githubManifestUrl(
  owner: "personal" | "organization",
  organization: string,
  name: string,
): string {
  const q = new URLSearchParams({ owner, name });
  if (owner === "organization") q.set("organization", organization);
  return `/api/v1/admin/github/manifest?${q.toString()}`;
}

function useGithubMutation<A, R>(fn: (a: A) => Promise<R>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: () => void qc.invalidateQueries({ queryKey: githubKeys.all }),
  });
}

export function useTestGithubApp() {
  return useMutation({ mutationFn: () => unwrap(api.POST("/api/v1/admin/github/test")) });
}

export function useRemoveGithubApp() {
  return useGithubMutation(() => unwrap(api.DELETE("/api/v1/admin/github")));
}

/** GitHub as the signed-in person sees it: the app, their connection and installations. */
export function useGithub(enabled = true) {
  return useQuery({ queryKey: githubKeys.status, enabled, queryFn: () => unwrap(api.GET("/api/v1/github")) });
}

export function useConnectGithub() {
  return useMutation({ mutationFn: () => unwrap(api.POST("/api/v1/github/connect")) });
}

export function useRefreshGithub() {
  return useGithubMutation(() => unwrap(api.POST("/api/v1/github/refresh")));
}

export function useDisconnectGithub() {
  return useGithubMutation(() => unwrap(api.DELETE("/api/v1/github")));
}

export function useGithubRepositories(enabled: boolean) {
  return useQuery({
    queryKey: githubKeys.repositories,
    enabled,
    retry: false,
    queryFn: () => unwrap(api.GET("/api/v1/github/repositories")),
  });
}

/** The branches of a repository, its default one first. */
export function useGithubBranches(repository: string | null) {
  return useQuery({
    queryKey: [...githubKeys.repositories, repository, "branches"],
    enabled: repository !== null,
    retry: false,
    queryFn: () =>
      unwrap(api.GET("/api/v1/github/branches", { params: { query: { repository: repository! } } })),
  });
}

export function useDraftGithub(id: string, enabled = true) {
  return useQuery({
    queryKey: githubKeys.draft(id),
    enabled,
    queryFn: () => unwrap(api.GET("/api/v1/apps/drafts/{id}/github", { params: { path: { id } } })),
  });
}

export function useLinkDraftGithub(id: string) {
  return useGithubMutation((body: Schemas["GithubDraftInput"]) =>
    unwrap(api.PUT("/api/v1/apps/drafts/{id}/github", { params: { path: { id } }, body })),
  );
}

export function useUnlinkDraftGithub(id: string) {
  return useGithubMutation(() =>
    unwrap(api.DELETE("/api/v1/apps/drafts/{id}/github", { params: { path: { id } } })),
  );
}

export function usePushDraftGithub(id: string) {
  return useGithubMutation((anyway: boolean) =>
    unwrap(api.POST("/api/v1/apps/drafts/{id}/github/push", { params: { path: { id } }, body: { anyway } })),
  );
}
