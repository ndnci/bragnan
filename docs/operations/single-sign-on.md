# Single sign-on

People can sign in to Bragnan with the account they already have at an OpenID Connect provider:
Keycloak, Authentik, Microsoft Entra, Google Workspace and others. Their password stays there.
For SAML, LDAP, roles from groups and accounts made by a directory, see [A company directory](company-directory.md).
Design: [ADR-0051](../architecture/adr/0051-accounts-from-the-sign-in-provider.md).

## Set it up

1. At your provider, register Bragnan as a **confidential web client** with the authorization code
   flow. Give it this redirect URI:

   ```
   <BRAGNAN_PUBLIC_URL>/api/v1/auth/oidc/callback
   ```

2. In **Administration → Single sign-on**, enter the issuer's address, the client ID and the client
   secret. The address to copy is there too. Bragnan reads the provider's configuration and checks
   the client before it saves anything.

The sign-in page then has a **Continue with …** button, at once. The issuer must be `https://`.

## Who gets in

By default, nobody new: people who have an account link it to the provider in **My Bragnan →
Security**, then sign in either way. Two choices change that:

- **Recognize people by their email address.** The first time, someone whose verified address is the
  one of an account here signs in to that account. Turn it on only if your provider checks
  addresses: otherwise anyone who writes someone else's address there takes over their account.
- **Create accounts for new people.** Anyone the provider lets in gets a regular account at their
  first sign-in, with the first and last names the provider gives. Turn it on only for a provider that
  itself limits who may use this client.

Signing in with a password keeps working for those who have one, so a provider that is down, or a
mistake here, locks nobody out.

## From the environment

The same settings as variables, for both the API and the worker. They win over the app
([Settings](settings.md)):

```
BRAGNAN_OIDC_ISSUER=https://id.example.com/realms/home
BRAGNAN_OIDC_CLIENT_ID=bragnan
BRAGNAN_OIDC_CLIENT_SECRET_FILE=/run/secrets/bragnan/oidc-secret
BRAGNAN_OIDC_NAME=Example ID
BRAGNAN_OIDC_SCOPES=openid email profile
BRAGNAN_OIDC_GROUPS_CLAIM=groups
BRAGNAN_OIDC_LINK_BY_EMAIL=false
BRAGNAN_OIDC_CREATE_ACCOUNTS=false
```

One setting exists only there: `BRAGNAN_OIDC_OWNER_SUBJECT`, the provider's subject (`sub`) of the
person a new instance is for. While nobody is set up, their first sign-in creates the first
administrator, without a setup link.

## When you host Bragnan for others

A service that runs instances for its customers signs them in with its own accounts, and sets the page of
those accounts where a customer finds their subscription (ADR-0148):

```env
BRAGNAN_CLOUD_ACCOUNT_URL=https://hosting.example.com/account
```

- The owner of the instance has the line **Subscription and account** in the menu of their picture, which leads
  to that page. Nobody else sees it.
- Add the two settings below, and that line opens **Administration → Subscription** instead: the plan, its price, the
  next payment, the people and the disk used, the credit left for the models you supply, and the larger plans.
- The sign-in page offers **Continue with** your service first, above the email address and the password.

```env
BRAGNAN_CLOUD_SUBSCRIPTION_URL=https://hosting.example.com/v1/subscription
BRAGNAN_CLOUD_SUBSCRIPTION_KEY_FILE=/run/secrets/bragnan/subscription.key
```

Your service answers a `GET` at that address with the JSON of
`contracts/cloud/v1/subscription.schema.json`. The key, at least 32 characters, arrives as `Authorization: Bearer …`: give
each instance its own, and let it do nothing but read. Every link in the answer must have the same origin as the page of
the account, or Bragnan drops it. A payment or a change of plan is always confirmed on your pages, never in Bragnan.

The page of the account is an `https://` address, without anything after `?` or `#`. Without it nothing shows, which is the case of every
instance people host themselves. The phone app does not show the line: the stores do not allow an app to lead to a
subscription sold elsewhere.
