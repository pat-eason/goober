# Installing Goober

There is no download yet. You build the app yourself, for the Mac you build it
on. It needs a Mac with Apple silicon and macOS 13 or newer.

## Build it

You need what [README.md](../README.md#develop) lists for development. Then:

```sh
pnpm install --frozen-lockfile
pnpm package
```

The first time takes a few minutes. It makes two things and installs neither:

- `dist/mac-arm64/Goober.app`, the app
- `dist/Goober.dmg`, the same app in a disk image

Open the disk image and drag Goober to Applications. The app has its own engine
inside and needs nothing else from the repository.

## The first start

Open Goober with a double click. It asks what you are working on. Before an agent
can answer, it asks for three things, one after the other: your code, where your
agents get their models, and the limits for what they may cost. What you wrote
stays until you start, and no model gets a word of it before you have chosen the
limits. To run a coding tool in a project you need none of the last two.

The app is signed, as macOS asks of every program, but not with a certificate
from Apple: it says that nothing was changed since you built it, and not who you
are. What follows from that:

- **On the Mac that built it**, it opens without a question.
- **Copied to another Mac**, by AirDrop or a download, macOS says that Apple
  could not check it for malicious software, and doesn't open it. Choose Done, go
  to System Settings, Privacy & Security, and choose Open Anyway at the bottom.
  macOS asks for your password once.
- **Keychain.** Your API keys are in your login keychain, and macOS lets only the
  program in that wrote them. After an update that changes the engine it is
  another program, so macOS asks whether `goober-engine` may use "app.goober.secrets".
  Type the password of your Mac and choose **Always Allow**, once for each key.
  "Allow", which is chosen at first, holds only until the engine starts again. The
  question is from macOS. Goober itself never asks for this password.
- **Folders and notifications.** macOS can ask again after an update whether
  Goober may look into Documents or Desktop, or show notifications.

A certificate would end all of these. That is planned for a later version.

## Update it

1. Build the new version.
2. Quit Goober with Command Q. If you open the new one while the old one runs,
   macOS only shows the old one.
3. Drag the new Goober to Applications and replace the old one.
4. Open it.

The engine goes on when you quit the app, and your terminals with it. So at the
first start after an update the old engine is usually still running, and Goober
asks:

- **Restart the engine** ends what runs in your terminals, and replies and
  workspace setups that are not finished. Everything that Goober has stored
  stays. Finish or save what you are doing in a terminal first.
- **Not now** leaves everything as it is. You can go on with the old engine, some
  new things may not work with it, and Goober asks again at the next start.

If the engine of the new version is the same as the old one, Goober doesn't ask.

An engine that is newer than your data brings them up to date, and makes a backup
of its database before. There is no way back with the same data: an older engine
doesn't open a newer database, and changes nothing in it.

## Where things are

| What | Where |
|---|---|
| The app and its engine | `Goober.app` |
| Everything you wrote and everything agents answered, settings, logs | `~/Library/Application Support/Goober` |
| Workspaces that Goober made from your repositories | `~/Goober/workspaces`, or where you chose in Settings |
| API keys | Your login keychain, entries with the name `app.goober.secrets` |
| A few settings of the window | `~/Library/Preferences/app.goober.desktop.plist` |

Goober starts nothing when you log in, and leaves nothing in `/Library`.

## Remove it

Throwing the app away keeps all of the above, so you can install it again and go
on. To delete everything:

1. In Goober, remove your keys in Settings, Models and keys. If you use LiteLLM,
   open it there and choose "Stop using LiteLLM". Move every workspace
   that you don't need to the Trash, on the page of its project. Goober shows you
   what is in it that exists nowhere else, and tells git that it is gone.
2. Quit Goober with Command Q.
3. The engine is still running. Open Activity Monitor, look for `goober-engine`
   and quit it. This ends what runs in your terminals.
4. Move `Goober.app` to the Trash.
5. Move `~/Library/Application Support/Goober` to the Trash. In the Finder,
   choose Go, Go to Folder, to get there. This is everything you wrote in Goober.
6. Look into `~/Goober/workspaces`. What is there can have changes that exist
   nowhere else. Then move it to the Trash.
7. If you skipped the first step, look for `app.goober.secrets` in Keychain Access
   and delete each entry.
8. Delete `~/Library/Preferences/app.goober.desktop.plist` if you want to.

Branches that Goober made stay in your repositories. Their names begin with
`goober/`. Backups of your Mac can have copies of all of this.

## What is in the app

`scripts/check-bundle.sh dist/mac-arm64/Goober.app` looks into an app without
starting it, and `pnpm package` ends with it. It fails when one of these isn't so:

- Electron's switches are off that would let others in: the app can't be used as
  Node, takes no options for Node, and opens to no debugger. It runs only the code
  that it was built with.
- The engine is the one that talks to real providers. There is no source map, no
  developer tool, no scripted provider and no name of your home folder in it.
- No environment variable moves your data or puts another engine in place of the
  one inside.
- The licences of everything in it are in `Contents/Resources/licenses`.

`pnpm package:test` builds another app, "Goober Test", and starts that one to see
the same at work. It has an id of its own and works in a temporary directory. The
only thing it leaves on your Mac is
`~/Library/Preferences/app.goober.desktop.test.plist`, which macOS writes and which
has three settings of the window system in it.
