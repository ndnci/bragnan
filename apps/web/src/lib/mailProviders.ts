/**
 * Email providers offered in My Bragnan → Email → Add an account: one list for the combobox, its
 * search and the logo of each account. Every server, port and security mode below comes from the
 * provider's own documentation, at the `docs` address next to it (checked in December 2026). A
 * provider whose documentation could not be read is left out rather than guessed. The server does
 * not check these values: it checks the servers themselves when the account is added.
 *
 * Logos are tiles built from Simple Icons 16.39.0 (CC0-1.0) and live in `public/mail-providers/`.
 * Names and marks belong to their owners and are only used to identify their services; a provider
 * Simple Icons does not carry gets a letter badge, never a made-up logo.
 */

export type Security = "tls" | "starttls";

export interface MailServer {
  host: string;
  port: number;
  security: Security;
}

/** What a mailbox needs before another app can use it, each said in the form. */
export type Need = "appPassword" | "enableImap";

interface Base {
  id: string;
  /** The service's own name: not translated. */
  name: string;
  /** Addresses or other names people search for. */
  keywords: string[];
  /** File in `public/mail-providers/` (without `.svg`), or none for a letter badge. */
  logo?: string;
  /** The provider's page these values come from. */
  docs: string;
}

/** Signs in with a password (an app password at most providers). */
export interface PasswordProvider extends Base {
  kind: "password";
  imap: MailServer;
  smtp: MailServer;
  needs: Need[];
  /** The provider's page explaining what `needs` asks for, when it is another page than `docs`. */
  help?: string;
  /** Also signs in with OAuth when the instance is set up for it. */
  oauth?: "google";
  /** Something else to know, in `mail.providerNotes.<id>`. */
  note?: boolean;
}

/** Only signs in with OAuth: its servers refuse passwords from other apps. */
export interface OAuthProvider extends Base {
  kind: "oauth";
  oauth: "microsoft";
}

/** No IMAP of its own: an app the person runs gives one (Proton Mail Bridge). */
export interface BridgeProvider extends Base {
  kind: "bridge";
  /** The app's default ports, from `portsDocs`; its address and security are read in the app. */
  ports: { imap: number; smtp: number };
  portsDocs: string;
}

/** Offers no IMAP at all: shown, off, with the reason in `mail.unsupported.<id>`. */
export interface UnsupportedProvider extends Base {
  kind: "unsupported";
}

export type MailProvider = PasswordProvider | OAuthProvider | BridgeProvider | UnsupportedProvider;

const tls = (host: string, port: number): MailServer => ({ host, port, security: "tls" });
const starttls = (host: string, port: number): MailServer => ({ host, port, security: "starttls" });

export const mailProviders: MailProvider[] = [
  {
    id: "aol",
    name: "AOL Mail",
    keywords: ["aol.com", "aim.com"],
    kind: "password",
    imap: tls("imap.aol.com", 993),
    smtp: tls("smtp.aol.com", 465),
    needs: ["appPassword"],
    docs: "https://help.aol.com/articles/how-do-i-use-other-email-applications-to-send-and-receive-my-aol-mail",
    help: "https://help.aol.com/articles/create-and-manage-app-password",
  },
  {
    id: "fastmail",
    name: "Fastmail",
    keywords: ["fastmail.com", "fastmail.fm"],
    kind: "password",
    imap: tls("imap.fastmail.com", 993),
    smtp: tls("smtp.fastmail.com", 465),
    needs: ["appPassword"],
    docs: "https://www.fastmail.com/help/articles/1500000278342",
    help: "https://www.fastmail.com/help/articles/360058752854",
  },
  {
    id: "free",
    name: "Free",
    keywords: ["free.fr", "zimbra"],
    kind: "password",
    imap: tls("imap.free.fr", 993),
    smtp: starttls("smtp.free.fr", 587),
    needs: [],
    docs: "https://assistance.free.fr/articles/609",
  },
  {
    id: "gmail",
    name: "Gmail",
    keywords: ["gmail.com", "googlemail.com", "google", "google workspace", "g suite"],
    logo: "gmail",
    kind: "password",
    imap: tls("imap.gmail.com", 993),
    smtp: tls("smtp.gmail.com", 465),
    needs: ["appPassword"],
    oauth: "google",
    note: true,
    docs: "https://developers.google.com/workspace/gmail/imap/imap-smtp",
    help: "https://support.google.com/accounts/answer/185833",
  },
  {
    id: "gmx-com",
    name: "GMX (gmx.com)",
    keywords: ["gmx.com", "gmx.us", "gmx.co.uk", "gmx.fr", "gmx.es"],
    logo: "gmx",
    kind: "password",
    imap: tls("imap.gmx.com", 993),
    smtp: tls("mail.gmx.com", 465),
    needs: ["enableImap"],
    docs: "https://support.gmx.com/pop-imap/imap/server.html",
    help: "https://support.gmx.com/pop-imap/toggle.html",
  },
  {
    id: "gmx-net",
    name: "GMX (gmx.net, gmx.de)",
    keywords: ["gmx.net", "gmx.de", "gmx.at", "gmx.ch"],
    logo: "gmx",
    kind: "password",
    imap: tls("imap.gmx.net", 993),
    smtp: starttls("mail.gmx.net", 587),
    needs: ["enableImap"],
    docs: "https://hilfe.gmx.net/pop-imap/imap/imap-serverdaten.html",
    help: "https://hilfe.gmx.net/pop-imap/einschalten.html",
  },
  {
    id: "icloud",
    name: "iCloud Mail",
    keywords: ["icloud.com", "me.com", "mac.com", "apple"],
    logo: "icloud",
    kind: "password",
    imap: tls("imap.mail.me.com", 993),
    smtp: starttls("smtp.mail.me.com", 587),
    needs: ["appPassword"],
    note: true,
    docs: "https://support.apple.com/en-us/102525",
    help: "https://support.apple.com/en-us/102654",
  },
  {
    id: "infomaniak",
    name: "Infomaniak",
    keywords: ["ik.me", "ikmail.com", "etik.com"],
    logo: "infomaniak",
    kind: "password",
    imap: tls("mail.infomaniak.com", 993),
    smtp: tls("mail.infomaniak.com", 465),
    needs: [],
    docs: "https://www.infomaniak.com/en/support/faq/468/understanding-mail-ports-and-protocols",
  },
  {
    id: "ionos",
    name: "IONOS",
    keywords: ["1&1", "1and1", "ionos.com"],
    logo: "ionos",
    kind: "password",
    imap: tls("imap.ionos.com", 993),
    smtp: tls("smtp.ionos.com", 465),
    needs: [],
    note: true,
    docs: "https://www.ionos.com/help/email/general-topics/ionos-mail-server-details-for-imap-pop3-and-smtp/",
  },
  {
    id: "libero",
    name: "Libero Mail",
    keywords: ["libero.it", "iol.it", "blu.it", "inwind.it", "italiaonline"],
    kind: "password",
    imap: tls("imapmail.libero.it", 993),
    smtp: tls("smtp.libero.it", 465),
    needs: [],
    docs: "https://aiuto.libero.it/articolo/mail/configurare-libero-mail-con-client-di-posta-imap-e-smtp/",
  },
  {
    id: "mail-com",
    name: "mail.com",
    keywords: ["mail.com", "email.com", "usa.com", "post.com"],
    logo: "mailcom",
    kind: "password",
    imap: tls("imap.mail.com", 993),
    smtp: starttls("smtp.mail.com", 587),
    needs: ["enableImap"],
    note: true,
    docs: "https://support.mail.com/pop-imap/setup-emailprogram-fails.html",
    help: "https://support.mail.com/pop-imap/toggle.html",
  },
  {
    id: "mailbox-org",
    name: "mailbox.org",
    keywords: ["mailbox.org", "mailbox"],
    logo: "mailboxorg",
    kind: "password",
    imap: tls("imap.mailbox.org", 993),
    smtp: tls("smtp.mailbox.org", 465),
    needs: [],
    docs: "https://kb.mailbox.org/en/private/e-mail/e-mail-configuration/",
  },
  {
    id: "mail-ru",
    name: "Mail.ru",
    keywords: ["mail.ru", "inbox.ru", "list.ru", "bk.ru", "vk"],
    logo: "mailru",
    kind: "password",
    imap: tls("imap.mail.ru", 993),
    smtp: tls("smtp.mail.ru", 465),
    needs: ["appPassword"],
    docs: "https://help.mail.ru/mail/mailer/popsmtp",
  },
  {
    id: "microsoft-365",
    name: "Microsoft 365",
    keywords: ["office 365", "exchange online", "work", "school", "outlook"],
    kind: "oauth",
    oauth: "microsoft",
    docs: "https://learn.microsoft.com/en-us/exchange/clients-and-mobile-in-exchange-online/deprecation-of-basic-authentication-exchange-online",
  },
  {
    id: "outlook",
    name: "Outlook.com, Hotmail, Live",
    keywords: ["outlook.com", "hotmail.com", "live.com", "msn.com", "microsoft"],
    kind: "oauth",
    oauth: "microsoft",
    docs: "https://support.microsoft.com/en-us/office/pop-imap-and-smtp-settings-for-outlook-com-d088b986-291d-42b8-9564-9c414e2aa040",
  },
  {
    id: "ovh",
    name: "OVHcloud (MX Plan)",
    keywords: ["ovh", "mx plan"],
    logo: "ovh",
    kind: "password",
    imap: tls("imap.mail.ovh.net", 993),
    smtp: tls("smtp.mail.ovh.net", 465),
    needs: [],
    docs: "https://docs.ovhcloud.com/en/guides/web-cloud/email-and-collaborative-solutions/mx-plan/email-generalities",
  },
  {
    id: "posteo",
    name: "Posteo",
    keywords: ["posteo.de", "posteo.net", "posteo.com"],
    kind: "password",
    imap: tls("posteo.de", 993),
    smtp: tls("posteo.de", 465),
    needs: ["appPassword"],
    docs: "https://posteo.de/en/help/how-do-i-set-up-posteo-in-an-email-client-pop3-imap-and-smtp",
  },
  {
    id: "proton",
    name: "Proton Mail",
    keywords: ["proton.me", "protonmail.com", "pm.me", "bridge"],
    logo: "protonmail",
    kind: "bridge",
    ports: { imap: 1143, smtp: 1025 },
    portsDocs: "https://proton.me/support/port-already-occupied-error",
    docs: "https://proton.me/support/protonmail-bridge-clients-windows-thunderbird",
  },
  {
    id: "telekom",
    name: "Telekom Mail (t-online.de)",
    keywords: ["t-online.de", "magenta.de", "telekom"],
    logo: "telekom",
    kind: "password",
    imap: tls("secureimap.t-online.de", 993),
    smtp: tls("securesmtp.t-online.de", 465),
    needs: [],
    note: true,
    docs: "https://www.telekom.de/hilfe/apps-dienste/e-mail/posteingang-postausgang-server",
  },
  {
    id: "tuta",
    name: "Tuta",
    keywords: ["tutanota", "tuta.com", "tuta.io", "tutanota.com"],
    logo: "tuta",
    kind: "unsupported",
    docs: "https://tuta.com/security",
  },
  {
    id: "virgilio",
    name: "Virgilio Mail",
    keywords: ["virgilio.it", "italiaonline"],
    kind: "password",
    imap: tls("in.virgilio.it", 993),
    smtp: tls("out.virgilio.it", 465),
    needs: [],
    docs: "https://aiuto.virgilio.it/articolo/mail/configurare-virgilio-mail-con-client-di-posta-imap-e-smtp/",
  },
  {
    id: "web-de",
    name: "WEB.DE",
    keywords: ["web.de"],
    logo: "webde",
    kind: "password",
    imap: tls("imap.web.de", 993),
    smtp: starttls("smtp.web.de", 587),
    needs: ["enableImap"],
    docs: "https://hilfe.web.de/pop-imap/imap/imap-serverdaten.html",
    help: "https://hilfe.web.de/pop-imap/einschalten.html",
  },
  {
    id: "yahoo",
    name: "Yahoo Mail",
    keywords: ["yahoo.com", "ymail.com", "rocketmail.com", "yahoo.fr", "yahoo.co.uk"],
    kind: "password",
    imap: tls("imap.mail.yahoo.com", 993),
    smtp: tls("smtp.mail.yahoo.com", 465),
    needs: ["appPassword"],
    docs: "https://help.yahoo.com/kb/SLN4075.html",
    help: "https://help.yahoo.com/kb/SLN15241.html",
  },
  {
    id: "yandex",
    name: "Yandex Mail",
    keywords: ["yandex.com", "yandex.ru", "ya.ru"],
    kind: "password",
    imap: tls("imap.yandex.com", 993),
    smtp: tls("smtp.yandex.com", 465),
    needs: ["enableImap", "appPassword"],
    docs: "https://yandex.com/support/mail/mail-clients/others.html",
    help: "https://yandex.com/support/id/authorization/app-passwords.html",
  },
  {
    id: "zoho",
    name: "Zoho Mail",
    keywords: ["zoho.com", "zohomail.com", "zoho.eu"],
    logo: "zoho",
    kind: "password",
    imap: tls("imap.zoho.com", 993),
    smtp: tls("smtp.zoho.com", 465),
    needs: ["enableImap"],
    note: true,
    docs: "https://www.zoho.com/mail/help/imap-access.html",
  },
  {
    id: "zoho-pro",
    name: "Zoho Mail (paid organization)",
    keywords: ["zoho", "workplace", "custom domain"],
    logo: "zoho",
    kind: "password",
    imap: tls("imappro.zoho.com", 993),
    smtp: tls("smtppro.zoho.com", 465),
    needs: ["enableImap"],
    note: true,
    docs: "https://www.zoho.com/mail/help/imap-access.html",
  },
];

/** The choice for any other server: every field is typed in. */
export const OTHER = "other";

export function findProvider(id: string): MailProvider | undefined {
  return mailProviders.find((p) => p.id === id);
}

const fold = (s: string) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase().trim();

/** Whether a provider answers a search: its name, an address of it or another name it goes by. */
export function matchesProvider(p: MailProvider, search: string): boolean {
  const q = fold(search).replace(/^.*@/, "");
  if (!q) return true;
  return [p.name, ...p.keywords].some((k) => fold(k).includes(q));
}

/** The provider an account is with, read from its incoming server or its OAuth connection. */
export function providerOfAccount(account: {
  imap_host: string;
  oauth_provider?: string | null;
}): MailProvider | undefined {
  if (account.oauth_provider === "google") return findProvider("gmail");
  const host = account.imap_host.trim().toLowerCase();
  if (account.oauth_provider === "microsoft" || host === "outlook.office365.com")
    return findProvider("outlook");
  return mailProviders.find((p) => p.kind === "password" && p.imap.host === host);
}
