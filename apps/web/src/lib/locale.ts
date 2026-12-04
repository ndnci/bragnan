/** Mirrors the user's language preference in a cookie read by the server for SSR (src/i18n/request.ts). */
export const LOCALE_COOKIE = "bragnan_locale";

export function setLocaleCookie(locale: string) {
  document.cookie = `${LOCALE_COOKIE}=${encodeURIComponent(locale)}; Path=/; Max-Age=31536000; SameSite=Lax`;
}
