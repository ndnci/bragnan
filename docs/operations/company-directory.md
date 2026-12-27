# A company directory

When a company already keeps its people somewhere, Bragnan can follow it:

- people sign in with their account there, by **SAML** or with their password of an **LDAP** directory;
- the **groups** they are in give them a role;
- the directory makes their accounts here and closes them, by **SCIM**.

Each one works without the others, and all are off until an administrator sets them up. For a provider that speaks OpenID
Connect, start with [single sign-on](single-sign-on.md): it is simpler than SAML, and groups work there too.
Design: [ADR-0208](../architecture/adr/0208-company-directories.md).

Signing in with a Bragnan password keeps working for those who have one. Keep one for an administrator: a provider that is
down, or a mistake here, then locks nobody out.

## SAML

In **Administration → Single sign-on → SAML provider**:

1. At your provider (Microsoft Entra, Okta, Google Workspace, Keycloak, ADFS…), make a SAML 2.0 application. If it reads a
   file or an address, give it this one, which holds everything:

   ```
   <BRAGNAN_PUBLIC_URL>/api/v1/auth/saml/metadata
   ```

   Otherwise, that address is the **identifier** (entity ID), and answers go to:

   ```
   <BRAGNAN_PUBLIC_URL>/api/v1/auth/saml/acs
   ```

2. Have it send the email address, the first name, the last name and, for roles, the groups. The names that these providers use
   are known; so are `email`, `firstName`, `lastName` and `groups`.
3. Give Bragnan the address of the provider's metadata, or paste the XML. With the address, a new certificate is followed by itself.

The sign-in page then has **Continue with …**, and people link an account they already have in **My Bragnan → Security**.

| What | How Bragnan does it |
|---|---|
| Signatures | The answer or what it says must be signed, never with SHA-1 |
| Who asked | Only an answer to a request of Bragnan, in the browser that started it, once, within ten minutes |
| A sign-in started from the provider's page of applications | Refused: people start from Bragnan. Give that page the address `<BRAGNAN_PUBLIC_URL>/api/v1/auth/saml/start` |
| Encrypted assertions | Not read: turn encryption off for this application. The answer travels over HTTPS |
| Signed requests | Not sent: turn off the option that requires them. Keycloak has it on, even after it read the file above: **Client signature required**, in the **Keys** of the client |
| Signing out | Of Bragnan only |

## LDAP

People type their name and password of the directory on the sign-in page of Bragnan, which asks the directory. Bragnan does not
keep that password, and never writes in the directory.

In **Administration → Single sign-on → LDAP directory**:

| Field | Example |
|---|---|
| Address | `ldaps://directory.example.com`, or `ldap://` for StartTLS |
| Where people are | `ou=people,dc=example,dc=com` |
| Account that looks people up | `cn=bragnan,ou=services,dc=example,dc=com`, which only needs to read |
| How somebody is found | the default finds a `uid`, a `sAMAccountName`, a `userPrincipalName` or a `mail` |
| Certificate of your authority | in PEM, when a public authority did not sign the one of the directory |

- **To limit who gets in**, write it in how somebody is found. For Active Directory:
  `(&(sAMAccountName={login})(memberOf=cn=bragnan,ou=groups,dc=example,dc=com))`.
- **Without encryption**, only a directory on a private network is accepted: passwords go by in clear.
- **Groups inside groups are not followed**: list the group somebody is directly in.
- **The phone app, the terminal and the extension** are paired with a code as usual.

## Who gets in

As with single sign-on, nobody new by default: people who have an account here link it in **My Bragnan → Security**. Two choices, for each
of SAML and LDAP, change that:

- **Recognize people by their email address.** Turn it on only if people cannot change their own address at the provider or in the
  directory: otherwise anyone could write someone else's there, and take over their account.
- **Create accounts for new people.** Anyone the provider lets in, or the search finds, gets the account of a member at
  their first sign-in.

Somebody who has turned on the second step in Bragnan is still asked for it.

## Roles from groups

In **Administration → Members → Company directory**, list groups and the [role](../guide/roles.md) that each gives.

- The group is written as the directory writes it: a name (`Research`), a path of Keycloak (`/staff/research`), the identifier that Microsoft
  Entra sends (`8d3f…`), or a whole LDAP address. For LDAP, the short name works too.
- **When somebody is in several, the first in the list counts.**
- The role is given at the next sign-in, and at once for the groups that a directory keeps by SCIM.
- It replaces a role given by hand in **Members**. Somebody who is in none of these groups keeps the role that an administrator gave them; one that a group
  had given goes back to **Member**.
- **Owners are never changed**, and no group makes one.
- You cannot list a role that allows more than yours.

With OpenID Connect, groups are read from the claim `groups`, or another that you name in **Single sign-on**. Many providers only send it
once it is added to the application.

## Accounts kept by the directory

With SCIM, the directory calls Bragnan by itself when somebody arrives, changes name or group, or leaves.

1. Turn on **Accounts kept by a company directory** in **Administration → Features**.
2. In **Administration → Members → Company directory**, make a key.
3. Give the directory the address `<BRAGNAN_PUBLIC_URL>/api/v1/scim/v2` and that key as the token.

| The directory says | Bragnan does |
|---|---|
| Somebody new | Makes the account of a member, without a password: they sign in by SAML, OpenID Connect or LDAP, which find it by its address |
| Somebody who has an account here | Answers that it exists. The directory then usually takes it as its own |
| A name changed | Changes it, for the accounts it made |
| An address changed | Keeps the one here: the address decides who signs in |
| Inactive, or deleted | [Closes the account](../guide/roles.md): signed out everywhere, tokens and links stopped, nothing runs. **Nothing is deleted** |
| The same person again | Opens the account again, with everything in it |
| Groups | Keeps who is in them, and gives their roles |

The key opens nothing but these accounts and groups. It does what the administrator who made it may do, and stops when they no longer
manage people: make it from an account that stays. It never changes an owner, nor somebody who may do more than that administrator.

Bragnan is called from outside: the directory must reach it over HTTPS. Filters on `userName`, `externalId`, `emails`, `id` and `displayName` with
`eq` are supported; bulk operations, sorting and passwords are not.

## From the environment

For both the API and the worker. These win over the app ([Settings](settings.md)):

```env
BRAGNAN_SAML_METADATA_URL=https://id.example.com/app/metadata
# or the file itself: BRAGNAN_SAML_METADATA_FILE=/run/secrets/bragnan/saml.xml
BRAGNAN_SAML_NAME=Example ID
BRAGNAN_SAML_LINK_BY_EMAIL=false
BRAGNAN_SAML_CREATE_ACCOUNTS=false

BRAGNAN_LDAP_URL=ldaps://directory.example.com
BRAGNAN_LDAP_ENCRYPTION=tls
BRAGNAN_LDAP_BASE_DN=ou=people,dc=example,dc=com
BRAGNAN_LDAP_BIND_DN=cn=bragnan,ou=services,dc=example,dc=com
BRAGNAN_LDAP_BIND_PASSWORD_FILE=/run/secrets/bragnan/ldap-password
BRAGNAN_LDAP_CA_CERTIFICATE_FILE=/run/secrets/bragnan/ldap-ca.pem
BRAGNAN_LDAP_NAME=Example
BRAGNAN_LDAP_LINK_BY_EMAIL=false
BRAGNAN_LDAP_CREATE_ACCOUNTS=false

BRAGNAN_FEATURE_SCIM=off
```

## When it does not work

- **"No account here is linked to that sign-in."** The provider knows them and Bragnan does not: they link their account, or you allow one of
  the two choices above.
- **"Signing in with the provider did not work."** The log of the API says why, under `bragnan::saml`: a signature, a date, an address. The
  clocks of both servers must be right.
- **"The company directory does not answer."** Look under `bragnan::ldap`. People who have a Bragnan password still get in.
- **A group gives no role.** Compare its name with what the directory sends, whole. With Microsoft Entra, it is an identifier. Somebody in very
  many groups there is sent without them: assign only the useful groups to the application.
