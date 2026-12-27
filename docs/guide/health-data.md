# Health data

::: warning Experimental
Reading the health app of a phone was tested with made-up days, not yet with real phones and watches. Compare what Bragnan says with your
phone, and tell us what differs.
:::

Let your phone tell Bragnan how you sleep, walk and train, and ask about it: "how did I sleep this week?", "do I walk more than in
November?", "how often did I run last month?".

Bragnan is not a doctor. It says what the figures show, not what illness they would mean. For a worry, see a doctor.

## Turning it on

1. An administrator turns it on in **Administration → Features**. It is off at first.
2. In the Bragnan app of your phone, open **More → Settings → Health data**, and turn on **Send my health data**.
3. Your phone asks what Bragnan may read. Choose what you want: each kind is asked apart.

On an iPhone, Bragnan reads **Health**. On Android, it reads **Health Connect**, which is part of Android 14 and an app to install before
that. Your watch or your fitness app has to write there: most of them have a setting for it.

The app needs to be one that was built, from a store or by you. [Expo Go](../operations/mobile.md) cannot read health data.

## What leaves your phone

One line for each day: steps, minutes asleep, heart rate (lowest, highest, average, at rest), weight, and the kind and length of each workout. Never each
measure, never where you ran, nothing else of your health app.

It goes to your own Bragnan, when you open the app, once an hour at most. Bragnan does not read your health app while the app is closed. The
first time, it sends the last 30 days, then the last 7, since a watch often tells its days later.

A night belongs to the day it ends. What a watch and an app both say of the same night counts once.

## Who reads it

Your assistant reads it with a model, and a model can be far away. So:

| Your models | What your assistant reads |
|---|---|
| All on your own network | everything |
| One of them online | nothing |
| One of them online, and you allowed it in **My Bragnan → Health data** | what comes from an Android phone; never what comes from an iPhone |

"One of them" also means a model that would only take over when the first fails. The page names the online services that would get it.

What comes from an iPhone stays out of online models even when you allow them: Apple's rules do not let an app pass health data on to a company that is not
a health service.

Three things to know:

- An answer stays in its conversation. If you then ask an online model something there, it reads the answers that are already in it.
- An answer read aloud by an online voice goes to that voice.
- Nobody else on your instance sees your health data: not an administrator in the app, nor the members of a shared space. Whoever runs the server can
  reach its database, as for all the rest.

Other apps connected to Bragnan do not get it. Your assistant can tell you where the setting is, but cannot allow online models by itself.

## Seeing and deleting it

**My Bragnan → Health data** shows your phones and your last 30 days. **Delete my health data** takes all of it out of Bragnan. Your phone
keeps its own, and goes on sending until you turn it off there: the button of the phone app does both.

In a terminal:

| Command | What it does |
|---|---|
| `bragnan health-data` | your last 30 days (`--from`, `--to`) |
| `bragnan health-data remove` | deletes all of it from Bragnan |

## When nothing arrives

- **On an iPhone**, an app is never told that it was refused: it only looks as if there were nothing. In the Health app, open **Sharing**, then
  **Apps**, and look at what Bragnan may read.
- **On Android**, check that your watch or your fitness app writes to Health Connect, and that Bragnan may read it: **Choose what Bragnan may read**
  opens that page. Android gives nothing older than 30 days before you said yes.
