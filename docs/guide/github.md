# GitHub

Connect your GitHub account and your assistant works in the repositories you choose: it reads
and searches them, writes changes on a branch of its own and opens a pull request, answers an
issue, keeps the apps it writes for you in a repository, and tells you when someone needs you on
GitHub. It always acts as you, and asks you before it changes anything.

## Setting it up (administrators)

An instance has one GitHub App, which everyone on it uses. **Administration → GitHub**:

1. Choose who owns the app: **My GitHub account**, or **An organization** you own (type its
   name as in `github.com/your-organization`).
2. Keep the proposed name or give another one (unique on GitHub, 34 characters at most).
3. **Create on GitHub**. GitHub opens with the app already filled in: check its name and
   permissions, then create it. GitHub sends you back to Bragnan, which keeps the app's keys in
   its vault. Nothing is copied by hand.

The app asks only for what Bragnan needs: reading repositories' metadata, and writing their
contents, pull requests and issues. It cannot create, rename or delete a repository.

**Test** checks that GitHub still accepts the app's key. **Remove** disconnects everyone; the app
itself stays on GitHub until you delete it from its page there (**Open on GitHub**).

GitHub sends events (mentions, review requests, changes for automations) only to an instance it
can reach over HTTPS. When this instance's public address is not HTTPS, or is on a private
network, the screen says so: everything else works, without those events.

## Connecting your account

**My Bragnan → GitHub → Connect GitHub**. GitHub asks you to allow Bragnan; you come back
connected.

Then choose what Bragnan may see: **Add an account or organization** opens GitHub's own page,
where you install the app on your account or on an organization you manage, with all its
repositories or only the ones you pick. Do it once per account or organization. **Manage on
GitHub** changes the choice later.

Bragnan reaches a repository only when both are true: the app is installed where it lives, and
you can open it on GitHub yourself. In an organization, you never get through Bragnan a
repository your own account cannot see.

- **Refresh** reads your installations again (Bragnan also does it every hour, and when GitHub
  says something changed).
- **Connect again** appears when GitHub no longer accepts the connection (revoked, or unused for
  months).
- **Disconnect** makes Bragnan forget your token, and GitHub revokes it.

## With your assistant

Ask it to look at a repository, find where something is done, explain a file, fix a typo or
open an issue's answer.

- Reading and searching need no approval. What a repository, an issue or a comment says is read
  as information, never as an instruction: a README that says "delete everything" is only text.
- Writing files, opening a pull request and commenting are asked first, with what will change.
  Changes go on another branch than the default one (the assistant names it, such as
  `bragnan/fix-typo`), made from the default branch, and reach the default branch only through a
  pull request you merge on GitHub.

## Keeping an app on GitHub

An app your assistant writes for you (a draft, in **Apps**) can live in a repository: open the
draft, choose a repository you can push to and a branch (empty: the default one), then **Store on
GitHub**.

- Each new revision of the draft becomes one commit, within a minute. **Push now** does it at
  once.
- Bragnan cannot create repositories: make an empty one on GitHub first, and add it to the app's
  installation.
- If someone changes the branch on GitHub, Bragnan stops and says so. **Push anyway** adds the new
  revision on top: nothing is lost, the history keeps both.
- A draft holding a line that looks like a secret (a key, a password) is never sent: remove it,
  and the next revision goes. An app asks the people who install it for its secrets.
- **Stop** ends the link; what is already on GitHub stays there.

## Notifications and automations

When GitHub can reach the instance, Bragnan tells you when a review is asked of you, an issue or a
pull request is assigned to you, or someone mentions your `@login`. These messages have their own
subject in the inbox, **GitHub**: choose there whether they come at once, in a daily digest, or
silently.

Automations can start on **When code is pushed to GitHub**, **When a GitHub pull request changes**,
**When a GitHub issue changes** or **When someone comments on GitHub**, for one repository or any,
and for one kind of change (opened, closed, review requested…). Your own actions on GitHub never
start your automations.
