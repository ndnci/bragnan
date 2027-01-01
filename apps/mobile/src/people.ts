/** Who is in the shared spaces, the invitations into them, and what is set for everybody there (ADR-0302): as on the web. */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LIVE_REREAD_MS } from "@bragnan/client/changes";
import { unwrap, type Schemas } from "@bragnan/sdk";
import { useApi, useApp } from "./state";

export type Member = Schemas["WorkspaceMember"];
export type Invitation = Schemas["Invitation"];
export type NewInvitation = Schemas["NewInvitation"];
export type FoundPerson = Schemas["FoundPerson"];

type Api = ReturnType<typeof useApi>;

/** One thing read from the instance, under `people`: what changes among them reads all of it again. */
function usePeople<T>(key: (string | undefined)[], read: (api: Api) => Promise<T>) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["people", instance?.id, ...key],
    refetchInterval: LIVE_REREAD_MS,
    queryFn: () => read(api),
  });
}

export const useMembers = (space: string) =>
  usePeople(["members", space], (api) =>
    unwrap(api.GET("/api/v1/workspaces/{id}/members", { params: { path: { id: space } } })),
  );

/** Those that wait for an answer, among the ones the person may see. */
export const useSentInvitations = () => usePeople(["sent"], (api) => unwrap(api.GET("/api/v1/invitations")));

/** Those that wait for the answer of the person. */
export const useMyInvitations = () => usePeople(["mine"], (api) => unwrap(api.GET("/api/v1/me/invitations")));

/** Who can be invited into a space by name: the instance decides whom it finds. */
export function useFoundPeople(space: string, q: string) {
  const api = useApi();
  const { instance } = useApp();
  return useQuery({
    queryKey: ["people", instance?.id, "found", space, q],
    placeholderData: (before: FoundPerson[] | undefined) => before,
    queryFn: () =>
      unwrap(api.GET("/api/v1/workspaces/{id}/findable", { params: { path: { id: space }, query: { q } } })),
  });
}

function useChange<T, R>(change: (api: Api, given: T) => Promise<R>) {
  const api = useApi();
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (given: T) => change(api, given),
    onSettled: () =>
      Promise.all([
        qc.invalidateQueries({ queryKey: ["people"] }),
        // The spaces of the person, and their role in each.
        qc.invalidateQueries({ queryKey: ["me"] }),
      ]),
  });
}

export const useInvitePerson = (space: string) =>
  useChange((api, body: Schemas["InvitePerson"]) =>
    unwrap(api.POST("/api/v1/workspaces/{id}/invitations", { params: { path: { id: space } }, body })),
  );

export const useInviteByEmail = () =>
  useChange((api, body: Schemas["CreateInvitation"]) => unwrap(api.POST("/api/v1/invitations", { body })));

/** Takes back one that was sent, or declines one that was received. */
export const useEndInvitation = () =>
  useChange((api, id: string) =>
    unwrap(api.DELETE("/api/v1/invitations/{id}", { params: { path: { id } } })),
  );

export const useAcceptInvitation = () =>
  useChange((api, id: string) => unwrap(api.POST("/api/v1/me/invitations/accept", { body: { id } })));

export const useSetMemberRole = (space: string) =>
  useChange((api, { user, role }: { user: string; role: string }) =>
    unwrap(
      api.PATCH("/api/v1/workspaces/{id}/members/{user_id}", {
        params: { path: { id: space, user_id: user } },
        body: { role },
      }),
    ),
  );

export const useRemoveMember = (space: string) =>
  useChange((api, user: string) =>
    unwrap(
      api.DELETE("/api/v1/workspaces/{id}/members/{user_id}", {
        params: { path: { id: space, user_id: user } },
      }),
    ),
  );

export const useSpaceModelChoice = (space: string) =>
  usePeople(["model-choice", space], (api) =>
    unwrap(api.GET("/api/v1/workspaces/{id}/model-choice", { params: { path: { id: space } } })),
  );

export const useSetSpaceModelChoice = (space: string) =>
  useChange((api, body: Schemas["ModelChoicePolicyDto"]) =>
    unwrap(api.PUT("/api/v1/workspaces/{id}/model-choice", { params: { path: { id: space } }, body })),
  );
