# Email accounts

Your assistant can search, read and sort your mail and write drafts; it sends a message only after
you approve it, and moves an email only after you have seen which. Add a mailbox in **My Bragnan → Email → Add an account**.

## Sorting your mail

Ask in your own words: "archive the newsletters of this month", "put these three in the trash", "move the bills to
Accounts", "mark all of this as read".

- **Before any email moves, you see the list**: the sender and the subject of each. One answer covers all of them.
- **Read or unread** is done without asking.
- **Nothing is deleted for good.** What goes to the trash stays there until your email service empties it. Ask to put
  an email back, and it returns to your inbox.
- With Gmail, archiving takes the email out of the inbox and leaves it in All Mail, and a folder is a label.
- A folder that does not exist is made when you ask for it. If your mailbox does not say which folder is its trash or
  its archive, the assistant looks at the names, and asks when none fits.

## Adding an account

1. Pick your provider in the list. Type to search: a name ("hotmail"), an address
   ("ada@gmx.de") or a former name ("Tutanota") finds it.
2. Read what the provider asks first, shown under the list with a link to its own instructions:
   most want an **app password** rather than your usual one, some want **IMAP access turned on**.
3. Enter your address and password. The servers are filled in from the provider's documentation;
   **Change** shows them, and every value stays editable.
4. **Check and add** connects to both servers with your password before anything is saved. A
   wrong value names the server that refused it.

Outlook.com, Hotmail, Live and Microsoft 365 only accept a sign-in on Microsoft's own page, and
Gmail offers one too: no password is stored, and you can withdraw the access at any time. These
sign-ins work once an administrator registered Bragnan with Google or Microsoft
([Email sign-in](../operations/oauth.md)). Until then the list still shows them, off, with the
reason, and administrators also read where to set them up.

For any other server choose **Other (IMAP/SMTP)** and type its settings. A server on your own
network is reached only if an administrator allowed it, in **Administration → Network and trust**.

## Providers

Every server, port and security mode comes from the provider's own documentation, linked below
(checked in December 2026). "TLS" means encrypted from the first byte, "STARTTLS" a connection
that turns encrypted at once.

| Provider | Incoming (IMAP) | Outgoing (SMTP) | Before you start | Source |
|---|---|---|---|---|
| AOL Mail | imap.aol.com 993 TLS | smtp.aol.com 465 TLS | app password | [AOL](https://help.aol.com/articles/how-do-i-use-other-email-applications-to-send-and-receive-my-aol-mail) |
| Fastmail | imap.fastmail.com 993 TLS | smtp.fastmail.com 465 TLS | app password | [Fastmail](https://www.fastmail.com/help/articles/1500000278342) |
| Free | imap.free.fr 993 TLS | smtp.free.fr 587 STARTTLS | | [Free](https://assistance.free.fr/articles/609) |
| Gmail | imap.gmail.com 993 TLS | smtp.gmail.com 465 TLS | sign in with Google, or an app password (needs 2-Step Verification) | [Google](https://developers.google.com/workspace/gmail/imap/imap-smtp) |
| GMX (gmx.com) | imap.gmx.com 993 TLS | mail.gmx.com 465 TLS | turn on IMAP | [GMX](https://support.gmx.com/pop-imap/imap/server.html) |
| GMX (gmx.net, gmx.de) | imap.gmx.net 993 TLS | mail.gmx.net 587 STARTTLS | turn on IMAP | [GMX](https://hilfe.gmx.net/pop-imap/imap/imap-serverdaten.html) |
| iCloud Mail | imap.mail.me.com 993 TLS | smtp.mail.me.com 587 STARTTLS | app-specific password (needs two-factor authentication) | [Apple](https://support.apple.com/en-us/102525) |
| Infomaniak | mail.infomaniak.com 993 TLS | mail.infomaniak.com 465 TLS | | [Infomaniak](https://www.infomaniak.com/en/support/faq/468/understanding-mail-ports-and-protocols) |
| IONOS | imap.ionos.com 993 TLS | smtp.ionos.com 465 TLS | | [IONOS](https://www.ionos.com/help/email/general-topics/ionos-mail-server-details-for-imap-pop3-and-smtp/) |
| Libero Mail | imapmail.libero.it 993 TLS | smtp.libero.it 465 TLS | | [Libero](https://aiuto.libero.it/articolo/mail/configurare-libero-mail-con-client-di-posta-imap-e-smtp/) |
| mail.com | imap.mail.com 993 TLS | smtp.mail.com 587 STARTTLS | Premium only; turn on IMAP | [mail.com](https://support.mail.com/pop-imap/setup-emailprogram-fails.html) |
| mailbox.org | imap.mailbox.org 993 TLS | smtp.mailbox.org 465 TLS | | [mailbox.org](https://kb.mailbox.org/en/private/e-mail/e-mail-configuration/) |
| Mail.ru | imap.mail.ru 993 TLS | smtp.mail.ru 465 TLS | password for external apps | [Mail.ru](https://help.mail.ru/mail/mailer/popsmtp) |
| Microsoft 365 | Microsoft sign-in only | | an administrator sets up Microsoft sign-in | [Microsoft](https://learn.microsoft.com/en-us/exchange/clients-and-mobile-in-exchange-online/deprecation-of-basic-authentication-exchange-online) |
| Outlook.com, Hotmail, Live | Microsoft sign-in only | | an administrator sets up Microsoft sign-in | [Microsoft](https://support.microsoft.com/en-us/office/pop-imap-and-smtp-settings-for-outlook-com-d088b986-291d-42b8-9564-9c414e2aa040) |
| OVHcloud (MX Plan) | imap.mail.ovh.net 993 TLS | smtp.mail.ovh.net 465 TLS | | [OVHcloud](https://docs.ovhcloud.com/en/guides/web-cloud/email-and-collaborative-solutions/mx-plan/email-generalities) |
| Posteo | posteo.de 993 TLS | posteo.de 465 TLS | app password | [Posteo](https://posteo.de/en/help/how-do-i-set-up-posteo-in-an-email-client-pop3-imap-and-smtp) |
| Proton Mail | from Proton Mail Bridge (port 1143 by default) | from Proton Mail Bridge (port 1025 by default) | paid plan; Bridge reachable by the server | [Proton](https://proton.me/support/protonmail-bridge-clients-windows-thunderbird), [ports](https://proton.me/support/port-already-occupied-error) |
| Telekom Mail (t-online.de) | secureimap.t-online.de 993 TLS | securesmtp.t-online.de 465 TLS | password for email programs | [Telekom](https://www.telekom.de/hilfe/apps-dienste/e-mail/posteingang-postausgang-server) |
| Tuta | not possible | | Tuta offers no IMAP | [Tuta](https://tuta.com/security) |
| Virgilio Mail | in.virgilio.it 993 TLS | out.virgilio.it 465 TLS | | [Virgilio](https://aiuto.virgilio.it/articolo/mail/configurare-virgilio-mail-con-client-di-posta-imap-e-smtp/) |
| WEB.DE | imap.web.de 993 TLS | smtp.web.de 587 STARTTLS | turn on IMAP | [WEB.DE](https://hilfe.web.de/pop-imap/imap/imap-serverdaten.html) |
| Yahoo Mail | imap.mail.yahoo.com 993 TLS | smtp.mail.yahoo.com 465 TLS | app password | [Yahoo](https://help.yahoo.com/kb/SLN4075.html) |
| Yandex Mail | imap.yandex.com 993 TLS | smtp.yandex.com 465 TLS | turn on IMAP; app password | [Yandex](https://yandex.com/support/mail/mail-clients/others.html) |
| Zoho Mail | imap.zoho.com 993 TLS | smtp.zoho.com 465 TLS | turn on IMAP; app-specific password with two-factor authentication | [Zoho](https://www.zoho.com/mail/help/imap-access.html) |
| Zoho Mail (paid organization) | imappro.zoho.com 993 TLS | smtppro.zoho.com 465 TLS | turn on IMAP; app-specific password with two-factor authentication | [Zoho](https://www.zoho.com/mail/help/imap-access.html) |

A few notes:

- **Zoho** accounts in another region use that region's servers: Zoho shows the exact ones in its
  settings, under Mail Accounts.
- **IONOS** values come from its international help; if the IONOS help of your country gives
  other servers, use those.
- **Telekom** says that abroad, mail only works in its own app and E-Mail Center.
- **Proton Mail** has no IMAP of its own. Proton Mail Bridge, an app for paid plans, gives one on
  the computer it runs on: it must run where the Bragnan server can reach it. Copy the server,
  port, security, user name and password from the mailbox details in Bridge. Its address is on a
  private network, so an administrator must allow it (**Administration → Network and trust**), and the
  server must trust Bridge's own certificate (Bridge can export it).
- **Tuta** keeps mail end-to-end encrypted and offers no IMAP, so Bragnan cannot read it.

Not in the list yet, because their documentation could not be read or did not give a clear
value: Orange, SFR and La Poste (laposte.net, whose help gives port 587 with "SSL/TLS"). Use
**Other (IMAP/SMTP)** with the settings your provider gives you.

## Logos

The marks in the list come from [Simple Icons](https://simpleicons.org) 16.39.0 (CC0-1.0), drawn
in a tile of the brand's color. Names and marks belong to their owners and are used only to
identify their services. A provider that Simple Icons does not carry shows its first letter.
