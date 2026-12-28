/**
 * The addresses of the app's screens (ADR-0081), for the links an answer has to them (ADR-0111). The list is
 * `contracts/app-routes.json`, written from the web app's own table; the server reads it too
 * (`bragnan_core::app_links`), and says the same.
 */
import contract from "../../../contracts/app-routes.json";

const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
/** What stands for the id of something. */
const IDS = ["{id}", "{row}", "{view}", "{helper}"];
const APP = /^[a-z0-9-]{1,63}(\.[a-z0-9-]{1,63}){1,7}$/;
const WORD = /^[a-z0-9-]{1,64}$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;

const PATTERNS = contract.paths.map((path) => path.split("/"));

/** Whether `path` is a screen of the app: `/files`, `/tasks/{id}`… Without a query or a fragment. */
export function isAppAddress(path: string): boolean {
  if (!path.startsWith("/")) return false;
  const parts = path.split("/");
  return PATTERNS.some((pattern) => {
    const trail = pattern[pattern.length - 1] === "{trail...}";
    if (trail ? parts.length < pattern.length : parts.length !== pattern.length) return false;
    return pattern.every((want, i) => {
      const part = parts[i]!;
      if (IDS.includes(want)) return UUID.test(part);
      if (want === "{app}") return APP.test(part);
      if (want === "{word}") return WORD.test(part);
      if (want === "{date}") return DATE.test(part);
      if (want === "{trail...}") return part !== "";
      return want === part;
    });
  });
}
