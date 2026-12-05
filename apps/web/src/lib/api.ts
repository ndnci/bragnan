"use client";

import { ApiError, createBragnanClient, unwrap } from "@bragnan/sdk";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

/** Same-origin client: the web app is served behind the same origin as the API. */
export const api = createBragnanClient();

export const keys = {
  me: ["me"] as const,
  setup: ["setup-status"] as const,
  sessions: ["sessions"] as const,
};

export function useSetupStatus() {
  return useQuery({
    queryKey: keys.setup,
    queryFn: () => unwrap(api.GET("/api/v1/setup/status")),
    staleTime: 30_000,
  });
}

export function useMe() {
  return useQuery({
    queryKey: keys.me,
    queryFn: () => unwrap(api.GET("/api/v1/me")),
    retry: (count, err) => !(err instanceof ApiError && err.status === 401) && count < 2,
  });
}

export type MeUpdate = {
  display_name?: string;
  locale?: string;
  theme?: string;
  timezone?: string;
  agent_name?: string;
  onboarding_done?: boolean;
};

export function useUpdateMe() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: MeUpdate) => unwrap(api.PATCH("/api/v1/me", { body })),
    onSuccess: (me) => qc.setQueryData(keys.me, me),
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
  return useMutation({
    mutationFn: () => unwrap(api.POST("/api/v1/auth/logout")),
    onSettled: () => qc.clear(),
  });
}

// ── Model providers ──────────────────────────────────────────────────────────

export const providerKeys = {
  list: ["providers"] as const,
  catalog: ["providers", "catalog"] as const,
};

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

export type NewProvider = {
  kind: string;
  label?: string;
  api_key?: string;
  base_url?: string;
  shared?: boolean;
  allow_private?: boolean;
};

export function useCreateProvider() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (body: NewProvider) => unwrap(api.POST("/api/v1/providers", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: providerKeys.list }),
  });
}

export type ProviderPatch = {
  label?: string;
  api_key?: string;
  default_model?: string | null;
  enabled?: boolean;
  is_default?: boolean;
};

export function useUpdateProvider() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ id, body }: { id: string; body: ProviderPatch }) =>
      unwrap(api.PATCH("/api/v1/providers/{id}", { params: { path: { id } }, body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: providerKeys.list }),
  });
}

export function useDeleteProvider() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/v1/providers/{id}", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: providerKeys.list }),
  });
}

export function useRefreshModels() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      unwrap(api.POST("/api/v1/providers/{id}/models", { params: { path: { id } } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: providerKeys.list }),
  });
}

/**
 * Whether a request can be sent: an enabled provider with a model, or the offline model that the
 * server provides in test/demo mode (listed in the catalog only in those modes).
 */
export function useAgentReady() {
  const providers = useProviders();
  const catalog = useProviderCatalog();
  const usable = (providers.data ?? []).some((p) => p.enabled && (p.default_model || p.models.length > 0));
  const offline = (catalog.data ?? []).some((c) => c.kind === "fake");
  return { ready: usable || offline, loading: providers.isLoading || catalog.isLoading };
}

// ── Runs ─────────────────────────────────────────────────────────────────────

export function useStartRun() {
  return useMutation({
    mutationFn: (body: { text: string; new_topic?: boolean; conversation_id?: string }) =>
      unwrap(api.POST("/api/v1/runs", { body })),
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

export function useSteerRun() {
  return useMutation({
    mutationFn: ({ id, text }: { id: string; text: string }) =>
      unwrap(api.POST("/api/v1/runs/{id}/steer", { params: { path: { id } }, body: { text } })),
  });
}

// ── Tools, permissions and approvals ─────────────────────────────────────────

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

export function useDecideApproval() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({
      id,
      approve,
      remember,
    }: {
      id: string;
      approve: boolean;
      remember?: "once" | "day" | "always";
    }) =>
      unwrap(
        api.POST("/api/v1/approvals/{id}/decide", { params: { path: { id } }, body: { approve, remember } }),
      ),
    onSuccess: () => qc.invalidateQueries({ queryKey: toolKeys.list }),
  });
}

// ── Profiles, prices, budgets and usage ──────────────────────────────────────

export const billingKeys = {
  profiles: ["models", "profiles"] as const,
  prices: ["models", "prices"] as const,
  budgets: ["budgets"] as const,
  usage: (days: number) => ["usage", days] as const,
};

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
    onSuccess: (data) => qc.setQueryData(billingKeys.profiles, data),
  });
}

export function useSetModelRoutes() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({
      profile,
      models,
    }: {
      profile: string;
      models: { provider_id: string; model: string }[];
    }) =>
      unwrap(
        api.PUT("/api/v1/models/profiles/{profile}/routes", {
          params: { path: { profile } },
          body: { models },
        }),
      ),
    onSuccess: (data) => qc.setQueryData(billingKeys.profiles, data),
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
    queryFn: () => unwrap(api.GET("/api/v1/usage", { params: { query: { days } } })),
  });
}
