# ADR-0208: Company directories: SAML, LDAP, SCIM, and groups that give roles

- Status: Accepted (2026-12-26)
- Completes: [ADR-0051](0051-accounts-from-the-sign-in-provider.md) (accounts from the sign-in provider), ADR-0096 (roles)
- Uses: [ADR-0083](0083-settings-of-the-instance-in-the-app.md) (settings in the app), ADR-0140 (what the assistant may propose), ADR-0157 (the list of features)

## Context

Bragnan signs people in with an OpenID Connect provider. Many companies only offer SAML, or an LDAP directory. All of them want two more things: that the group of
somebody decides what they may do, and that an account closes by itself when somebody leaves.

## Decision

**One door for every way in.** OpenID Connect, SAML and LDAP each prove who somebody is, then hand the same description to the same code
(`crates/identity/src/directory.rs`), which finds the linked account, links or makes one if the administrators allow it, gives the role of the groups, and asks for the second step. A
rule that holds for one holds for all.

**Nobody new by default, and no link by address by default**, for each way apart, as in ADR-0051.

**SAML is checked by a library** (`samael`), in Rust, without the C library of XML signatures. On top of it: answers only to a request of ours, used once, within
ten minutes. An answer comes by POST from another site, so without our cookie. What it says waits under a ticket used once, and the browser comes back with its cookie to take it:
an answer stolen or pushed into another browser opens nothing. Sign-ins that start at the provider are refused, since nothing ties them to a browser. Encrypted assertions and signed requests are not done: both need a
key of ours to keep and renew, and HTTPS already carries the answer.

**LDAP asks the directory at each sign-in.** One entry must be found, exactly one; its password is then tried there. An empty password is never sent, since a directory says yes to it. The password is neither kept nor
logged. In clear, only to a private address. The Bragnan password of an account is tried first, so an administrator gets in while the directory is down.

**A list of groups gives roles**, in an order the administrators choose; the first that somebody is in counts. The database refuses to list or take away a role that allows more than the one of who asks (ADR-0096), and
never lists the one of owner: who runs the instance is not decided elsewhere. The account remembers that a group gave its role, so that leaving the group takes it back, while a role given by hand stays when no group has a say.

**SCIM has a key of its own**, not an API token: a token never carries the rights of administration (C-004), and a directory needs exactly two of them, accounts and groups. The key acts for the administrator who made
it, checked at each call: it stops with their right, and cannot touch who is above them. One key for the instance, shown once, kept as a hash.

**Deleting closes.** A directory deletes people by mistake, or thirty days after they left. What somebody keeps in Bragnan is theirs or their team's: the account is deactivated and hidden from the directory, and opens again if it
sends the same person.

**SCIM never changes an address**, and changes a name only on an account that it made. The address is what a first sign-in may be recognized by: whoever holds the key could otherwise take over an account.

**An account that SCIM made is recognized by its address** at the first SAML, OpenID Connect or LDAP sign-in, even without the choice above: it has no other owner than the directory.

**The assistant never proposes nor fills in** SAML and LDAP: a page that it read must not suggest who signs in.

## Not done

- Groups inside groups of an LDAP directory. Each directory has its own way, and the direct group is always there.
- Signing out of Bragnan when the provider signs out: sessions end by themselves, and SCIM closes them at once.
- Several providers of the same kind.
