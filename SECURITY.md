# Security

## Reporting a problem

Please report security problems in private: open the [Security tab](https://github.com/Alyaqdhans/LANlah/security/advisories/new) and choose **Report a vulnerability**. You will get an answer within a week. Please give us the time to publish a fix before you talk about it in public.

The latest release is the only one that gets fixes.

## What LANlah protects, and what it does not

| Protected | How |
|---|---|
| Content on the way | QUIC with TLS 1.3 and a key exchange that is meant to resist quantum computers |
| Who you talk to | Everybody proves that they own the key that is their ID. Compare IDs in person if it matters |
| History in groups | Every message is signed by its author, so members who pass it on cannot change it |
| Files | Every part is checked against what the sender has signed, no matter who hands it over. Only members get a file, and only what was sent while they were there |
| The past | Every message also names those before it, so whatever is changed, left out or slipped in later does not fit any more. [How that works](docs/protocol.md#the-chain) |
| What you take along to another computer | The file only opens with your password. It has the format of [age](https://c2sp.org/age), and finding out the password takes 256 MB of memory for every guess |
| What you do in other programs | For keys that work whatever is in front, LANlah asks the system about those that you have chosen, and never about any other |

| Not protected | Why |
|---|---|
| Against what is in a file | A program that somebody sends you can do whatever programs can do. LANlah asks before it opens one, and tells the system that it comes from somebody else |
| History and files on your disk | They are not encrypted. Use the encryption of your system if you need that. **Check everything** in the details of a conversation finds out whether somebody has changed a message |
| Conversations that you have saved as a file | Anybody can open them, that is what they are for |
| That you use LANlah | Others on the network can see its beacons with your ID. Switch off "Visible to people nearby" to stop them |
| Your address | Whoever is connected to you knows it, that is how direct connections work. GitHub learns it as well if you let LANlah ask for new versions, which it does not do by itself |
| Against members of a group | Whoever may read a message can copy it. Deleting asks other clients to forget it, but cannot force them |

Anything that breaks the first table is a vulnerability, and so is every way to run code on or crash somebody else's client.
