# Security

## Reporting a problem

Please report security problems privately: open the [Security tab](https://github.com/Alyaqdhans/LANlah/security/advisories/new) and choose **Report a vulnerability**. You'll get an answer within a week. Please wait until a fix is published before you talk about it in public.

Only the latest release gets security fixes.

## What LANlah protects, and what it doesn't

| Protected | How |
|---|---|
| Everything on its way | QUIC with TLS 1.3, and a key exchange that's designed to resist quantum computers |
| Who you're talking to | Everyone proves that they own the key behind their ID. If it matters, compare your IDs in person |
| What passes through someone else | If two people are in different networks, someone who's in both can connect them. The encryption goes from one end to the other, so whoever is in the middle can neither read nor change anything |
| Group history | Every message is signed by its author, so members who pass it on can't change it |
| Files | Every part is checked against what the sender signed, no matter who delivers it. Only members can get a file, and only if it was sent while they were in the group |
| Your computer, when you open a video | Videos come from others and in many formats, so they're opened in a process of its own. It can't reach your files, the network or other programs, and if a video breaks it, only that video ends. [How that works](docs/architecture.md#videos) |
| The past | Every message also names the ones before it, so anything that's changed, left out or slipped in later no longer fits. [How that works](docs/protocol.md#the-chain) |
| What you move to another computer | The file only opens with your password. It uses the [age](https://c2sp.org/age) format, and every guess at the password takes 256 MB of memory |
| What you do in other programs | For shortcuts that work in any program, LANlah asks the system about the keys you've chosen, and never about any others |

| Not protected | Why |
|---|---|
| What's inside a file | A program that someone sends you can do whatever programs can do. LANlah asks before it opens one, and tells the system that it came from someone else |
| History and files on your disk | They aren't encrypted. If you need that, use the disk encryption of your system. **Check everything** in the details of a conversation shows you whether a message has been changed |
| Conversations you've exported | Anyone can open them. That's what they're for |
| That you use LANlah | Others on the network can see its announcements with your ID. Turn off "Visible to people nearby" to stop them |
| Your address | Everyone who's connected to you knows it, because that's how direct connections work. GitHub sees it too if you let LANlah check for new versions, which is off at first |
| That you're connected through someone | Whoever is in the middle knows that the two of you are connected, since when, and how much passes between you. They agreed to it, and either of you can see who it is |
| Members of a group | Anyone who can read a message can copy it. Deleting a message asks the other clients to forget it, but can't force them |

Anything that breaks the first table is a vulnerability, and so is every way to run code on someone else's client or to crash it.
