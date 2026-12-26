/** What another app shares opens the conversation, which reads it (src/incoming.ts). Any other link goes where it says. */
export function redirectSystemPath({ path }: { path: string; initial: boolean }): string {
  return /^([a-z][a-z0-9+.-]*:\/)?\/expo-sharing([/?#]|$)/i.test(path) ? "/chat" : path;
}
