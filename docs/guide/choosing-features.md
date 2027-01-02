# The features you use

Bragnan can do many things, and nobody needs all of them. **Features** decides what is in your menus.

## Everything this Bragnan can do

**My Bragnan → Features** lists everything, with a search. Each one says what it does, and whether it is on.

- **Hide** takes the screens of a feature out of **your** menus. It keeps working, nothing is deleted, and nobody else sees a change. **Show** puts them back.
- **Ask for it** sends a request to the administrators, with your reason if you like. You are told of their answer.
- **Ask to turn it off** does the same for something that is on for everybody.

A feature without a screen in the menus has nothing to hide.

You can also simply ask Bragnan. When you look for something you hid, it says so and shows a card: **Show it in my menus** puts it back. When it is off for
everybody, the card turns it on if you are an administrator, and sends your request to them if you are not.

## For administrators

**Administration → Features** has the switches, for everybody at once, and what people asked for is above them: one press answers everyone who asked.

These are off on a new instance, because they answer precise needs: training, GitHub, local models, science kits, ways out, bank accounts, health data,
virtual cards, single sign-on, company directory and roles of your own. An instance that already used one keeps it on when it is updated.

While a feature is off, its screens are in no menu and nothing new can be made with it. What people already have can still be read and deleted.

Two are not turned off while they are used: **single sign-on** that is set up, since people would be locked out, and **ways out** that exist, since
Bragnan would go out by the server's own address without saying so. Remove what uses them first.

## Finding a screen

The search (Ctrl K, or the magnifying glass) finds words. When you do not know what a thing is called, write it as you would say it and choose
**Search with Bragnan**: it looks in the screens, the settings, your requests, tasks, files, tables, automations and memory, and gives links. It uses your
model, like any other request.

## In a terminal

```sh
bragnan features                       # everything, and whether it is on
bragnan features ask training For my robotics class
bragnan features hide contacts
bragnan features show contacts
bragnan requests find --everywhere no messages at night
```

See also: [settings of the instance](../operations/settings.md), and why it works this way
([ADR-0238](../architecture/adr/0238-menus-that-hold-what-is-used.md)).
