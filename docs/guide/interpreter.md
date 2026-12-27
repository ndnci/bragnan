# Interpreter

Talk with somebody whose language you do not speak: a neighbour, a shopkeeper, a doctor abroad. One computer or one phone is enough.

Open it from the **+** menu of your message, **Interpreter**. In the phone app, it is under **More**.

1. **Choose the two languages**, yours on your side, theirs on the other. Each name is also written the way its speakers write it.
2. **Press the microphone of your side and speak.** Bragnan writes what you said, then says it in the other language.
3. **The other person does the same** on their side.

You can type instead, with the keyboard beside each microphone.

- **Read aloud** says each translation. Off, you show the screen.
- **Take turns without touching anything**: once a translation was read, the other person is listened to by itself.
- **Face to face**, on a phone: the other side is turned round, for a phone lying on the table between you.
- **Start over** forgets what was said, for somebody else.

## Which languages

Writing works with the 183 languages of the list. How well depends on your model: very well for the languages many people write, less for
the others. Listening and reading aloud depend on your voice, chosen in **My Bragnan → Voice**: your browser or your phone, the voices
installed on your server, or a provider. When no voice speaks a language, Bragnan says so and you show the screen: it is never read
with the accent of another.

## What it knows and keeps

- **It is private.** The assistant knows nothing of you here, not even your name, has no tool, and remembers nothing. The talk is deleted
  like any [private request](private-requests.md).
- **It only translates.** A question said to it is translated, not answered.
- **The provider of your model receives the words**, and that of your voice the sound, as for any request. With a model and a voice on
  your own server, nothing leaves it.
- Each thing said costs as much as a short message, and counts in your budgets.

A translation can be wrong. For a contract, an operation or the police, ask for a person whose work it is.

## In a terminal

```sh
bragnan interpret --to polish "Where is the station?"
bragnan interpret --from polish --to english       # a line at a time, until an empty one
```

An administrator turns it off for everyone in **Administration → Features**.
