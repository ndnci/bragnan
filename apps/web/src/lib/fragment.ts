/** Fragments already read: a refresh of the router (a change of language) may put one back. */
const taken = new Set<string>();

/**
 * Reads an outcome a service sent the person back with (`#<key>=…&section=…`) once per page: the
 * fragment leaves the address, and the same fragment is not handled twice even if the router puts
 * it back. Returns its parameters, or null.
 */
export function takeFragment(key: string, location: { hash: string; pathname: string } = window.location) {
  const hash = location.hash;
  const params = new URLSearchParams(hash.slice(1));
  if (!params.get(key)) return null;
  if (typeof window !== "undefined") window.history.replaceState(null, "", location.pathname);
  if (taken.has(hash)) return null;
  taken.add(hash);
  return params;
}
