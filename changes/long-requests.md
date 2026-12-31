### Faster answers
- **Fixed:** a long search could take twice the time it needed. Bragnan wrote pages of notes for itself on the way, and one of its helpers
  could start only after the others were done. The notes are now short, and the helpers work at the same time.
- **Fixed:** a request stopped at its limit of tokens much too soon, because the same text was counted again at each step. What the
  model had already read now counts for a tenth.
- **Fixed:** a [deep research](https://docs.bragnan.com/guide/deep-research) could have less room than an ordinary request, when an administrator
  had raised only the limits of the ordinary ones. It never has less now.
- **Fixed:** in an answer that just fits its card, a button could slip away under the click. The card no longer scrolls when all of it shows.

<!-- No picture: nothing changes on the screens. -->
