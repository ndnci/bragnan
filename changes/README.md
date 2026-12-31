# What the next version changes

One file per pull request that people notice, `changes/<topic>.md`: its part of the changelog, written for who uses
Bragnan, with its pictures. `scripts/release-prepare.sh` gathers them into [CHANGELOG.md](../CHANGELOG.md) and
deletes them. Nobody writes in `CHANGELOG.md` by hand, so two pull requests never meet there.

```markdown
### Your home screen
- **What changed, in a few words**: what they can do now, and where.
  ([Its page](https://github.com/ndnci/bragnan/blob/main/docs/guide/features.md))

  <picture>…</picture>
```

The lines of a picture come from `scripts/release-pictures.py upload`. When a change of the interface has nothing to show, the
file says why: `<!-- No picture: the reason -->`. The rules are in [AGENTS.md](../AGENTS.md#pictures-of-a-version).
