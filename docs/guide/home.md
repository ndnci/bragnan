# Home

Your lights, shutters, heating, locks, music and sensors, room by room, as they are now. You command them from Bragnan, on the web, in the phone app or in a terminal, and you let in the people you live with.

Home is available on every instance, and waits out of your menu until you want it: turn it on in **My Bragnan → Features**. An administrator can turn it off for everyone, in Administration.

## Connect your home

1. Open **Home** and press **Connect my home**.
2. Choose its system, then give its address and a key. The key stays in your vault.
3. Leave **Let it change things** on to command your devices. Off, this home only shows how they are.

If you had already connected your system among your APIs, it is in the list: one press adds it.

**The devices come by themselves**, with their names and their rooms, and so does the one you add to your system tomorrow. There is nothing to type for each of them. A device that your system does not know is added there.

| System | Where its key is | Good to know |
|---|---|---|
| [Home Assistant](https://www.home-assistant.io/) | In your profile there, under **Security** | It commands the most kinds of devices |
| [openHAB](https://www.openhab.org/) | An API token, in the profile of an administrator | Locks, and switches on a door, are only shown: openHAB does not say whether “on” opens them or closes them |
| [Jeedom](https://jeedom.com/) | The API key in the profile of your user | It shows the equipment whose commands have a generic type |
| [Homey Pro](https://homey.app/), 2023 or later | [my.homey.app](https://my.homey.app), **Settings → API Keys**, with the rights on devices, zones and moods | A garage opened by a simple relay is only shown |
| [Hubitat Elevation](https://hubitat.com/) | The **Maker API** app, where you choose your devices. Give the address it shows, which ends with the number after `apps/api/` (leave out what follows it), and its access token | Only the devices you chose there are in Bragnan |

If your home is on a private network, as most are, an administrator has to [allow its address](../operations/settings.md) first: Bragnan does not call private addresses otherwise.

### What you command elsewhere

Apple Home, Google Home and most brands have no open door for a server such as yours. Home Assistant brings their devices together instead: Philips Hue, Sonos, Matter and hundreds of others. What you add there is in Bragnan too.

## Use it

- **Press a light, a socket, a lock or a scene** to use it. A slider sets how bright a light is or how far a shutter is open, and two buttons set the heating.
- **Unlocking, and opening a garage, a door or a gate, asks you first**, every time. A lock that wants a code is commanded in its own system.
- **The search field** finds a device by its name or its room.
- **Sensors that matter less**, such as the level of a battery, are folded at the end of each room.

Bragnan looks at your home every few seconds while you look at it, and not at all otherwise.

## Arrange it

Press **Arrange**, then a device: give it another name or another room, or hide it. This is only how Bragnan shows it, for everyone who opens this home. Nothing changes in its own system.

## Several homes, several systems

- **You can have several homes**: the flat, the house by the lake, your parents' house. Choose **Another home** in the list at the top.
- **One home can gather several systems**, for example yours and the one in a garden shed: **Settings → Systems**.

## Let people in

**Settings → People** opens a home to somebody you share a space with, or to everyone in a space. They receive a notification, and find the home beside their own.

| Role | What they do |
|---|---|
| See | They see how the devices are, and command nothing |
| Command | They also turn on, open, heat and lock |
| Manage | They also connect systems, arrange the devices and let people in |

- **Nobody sees the keys.** Each system is asked with the key of whoever connected it.
- **Somebody who leaves takes their systems with them.** The same happens when you close the home to them, or when they no longer manage it.
- **Only whoever made a home** deletes it, or chooses who manages it.

## On a page

The widget **Connected home** puts the devices you choose on a [page](pages.md#a-connected-home). On a page you share, only those your home is open to see them.

## With your assistant

Ask it what you want to know, or to change something: “Is the garage closed?”, “How warm is it upstairs?”, “Turn off the living room”. It works in the homes that are open to you, with what you may do there.

- **It asks you before it changes anything**, with the name of each device. To stop being asked for your lights, allow **Command the home** in **My Bragnan → Permissions**.
- **Unlocking, and opening a garage, a door or a gate, asks you every time**, whatever you allowed. So does a cover whose system does not say what it is.
- **Mind your scenes, scripts and buttons**: Bragnan does not know what each of them does in your system. If one opens your gate, keep being asked.
- It cannot connect a system by itself, arrange your home, nor let anybody in.

## In a terminal

```sh
bragnan home                                   # your homes
bragnan home show --search kitchen             # how its devices are now
bragnan home press "Hallway light" on
bragnan home arrange "Hallway light" --room Downstairs
bragnan home share Nora --as command           # see, command, manage, or none to close it
```
