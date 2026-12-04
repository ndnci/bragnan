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
