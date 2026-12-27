# Trying things on GitHub's machines

GitHub lends you computers with Windows, macOS and Linux. You describe in a file what should happen, push it, and a moment later a fresh machine does it. Afterwards the machine is thrown away, so nothing you do there can break anything.

That is how LANlah is tested on systems that nobody here has on their desk. This page explains how to do it yourself, in this project or in any other.

- [What you need](#what-you-need)
- [The first run](#the-first-run)
- [Which machines there are](#which-machines-there-are)
- [See what is on the screen](#see-what-is-on-the-screen)
- [Press keys and buttons](#press-keys-and-buttons)
- [Choose a machine and a command every time](#choose-a-machine-and-a-command-every-time)
- [What it costs, and the limits](#what-it-costs-and-the-limits)
- [What these machines do not have](#what-these-machines-do-not-have)
- [When something does not work](#when-something-does-not-work)
- [Clean up](#clean-up)
- [What LANlah does with them already](#what-lanlah-does-with-them-already)

## What you need

- A repository on GitHub that you may push to.
- [Git](https://git-scm.com) and the [command line tool of GitHub](https://cli.github.com). On Windows: `winget install Git.Git`, then `winget install GitHub.cli`
- Once: `gh auth login`

## The first run

Work on a branch of its own. Its name begins with `try/`, and the file below only listens to such branches. Nothing else in the repository notices it.

```sh
git switch -c try/first
```

Save this as `.github/workflows/try.yml`. The part that matters is the last line: put there whatever you want to know.

<!-- example: try.yml -->
```yaml
name: Try

on:
  push:
    branches: ["try/**"]

permissions:
  contents: read

jobs:
  try:
    name: Try on ${{ matrix.os }}
    runs-on: ${{ matrix.os }}
    timeout-minutes: 15
    strategy:
      fail-fast: false
      matrix:
        os: [windows-2025, macos-26, ubuntu-24.04]
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      - run: cargo test -p lanlah-store
```

| Line | What it does |
|---|---|
| `on: push: branches` | Starts by itself after every push to a branch that begins with `try/` |
| `permissions` | The machines may read the repository, but change nothing in it |
| `matrix: os` | One machine for each name in the list, all at the same time |
| `fail-fast: false` | If one of them fails, the others go on |
| `timeout-minutes` | Stops a program that hangs. Without this line, that takes six hours |
| `actions/checkout` | Copies your branch onto the machine |
| `run` | Any command. Several lines are possible, see below |

Push it, and watch:

```sh
git add .github/workflows/try.yml
git commit -m "Try it on all systems"
git push -u origin try/first

gh run watch                # pick the run, and follow it
gh run view --log           # read everything afterwards
gh run view --log-failed    # or only what went wrong
```

The same is on the page of the repository, under **Actions**. To try something else, change the file and push again.

## Which machines there are

| `runs-on` | What it is | Good for |
|---|---|---|
| `windows-2022` | Windows Server 2022, build 20348 | The closest there is to Windows 10 |
| `windows-2025` | Windows Server 2025, build 26100 | Built like Windows 11 24H2 and looks like it |
| `windows-11-arm` | Windows 11 25H2 itself, build 26200, on an ARM processor | The real Windows 11. Programs for ordinary PCs run there too, but slower |
| `macos-15`, `macos-26` | macOS on an Apple processor | |
| `macos-15-intel`, `macos-26-intel` | macOS on an Intel processor | |
| `ubuntu-24.04`, `ubuntu-26.04` | Ubuntu, without a desktop | Everything without a window, and [windows on a pretended screen](#see-what-is-on-the-screen) |
| `ubuntu-24.04-arm` | The same on an ARM processor | |

There are also names that end in `-latest`. They move to a new version one day, and then something fails although you have changed nothing. The [current list](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) says what is there, and [what is installed on each of them](https://github.com/actions/runner-images#available-images): compilers, browsers, Python, Rust and much more.

You are an administrator on all of them: `sudo` asks for no password, and Windows does not ask whether you are sure.

## See what is on the screen

Nobody sits in front of these machines, but Windows and macOS have a screen with 1024 × 768 pixels all the same. Linux gets a pretended one. This starts a program on each of them, types something, and takes a picture. Save it as `.github/workflows/try-pictures.yml`:

<!-- example: try-pictures.yml -->
```yaml
name: Try with pictures

on:
  push:
    branches: ["try/**"]

permissions:
  contents: read

jobs:
  look:
    name: Look at ${{ matrix.os }}
    runs-on: ${{ matrix.os }}
    timeout-minutes: 10
    strategy:
      fail-fast: false
      matrix:
        os: [windows-2022, windows-2025, windows-11-arm, macos-26, ubuntu-24.04]
    steps:
      - run: mkdir shots

      - name: Windows
        if: runner.os == 'Windows'
        run: |
          Add-Type -AssemblyName System.Windows.Forms, System.Drawing
          # Only Windows 11 itself: close the page about privacy and the start menu.
          if (Get-Process WWAHost -ErrorAction SilentlyContinue) {
            Stop-Process -Name WWAHost -Force
            Start-Sleep 4
            [System.Windows.Forms.SendKeys]::SendWait("{ESC}")
          }

          Start-Process notepad
          Start-Sleep 5
          [System.Windows.Forms.SendKeys]::SendWait("Hello from Windows")
          Start-Sleep 1

          $screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
          $picture = New-Object System.Drawing.Bitmap $screen.Width, $screen.Height
          $canvas = [System.Drawing.Graphics]::FromImage($picture)
          $canvas.CopyFromScreen($screen.Location, [System.Drawing.Point]::Empty, $screen.Size)
          $picture.Save("$PWD\shots\screen.png")

      - name: macOS
        if: runner.os == 'macOS'
        run: |
          touch hello.txt
          open -a TextEdit hello.txt
          sleep 5
          osascript -e 'tell application "System Events" to keystroke "Hello from a Mac"'
          sleep 1
          screencapture -x shots/screen.png

      - name: Linux
        if: runner.os == 'Linux'
        run: |
          sudo apt-get update -qq
          sudo apt-get install -yqq xvfb xterm xdotool imagemagick
          Xvfb :9 -screen 0 1024x768x24 &
          export DISPLAY=:9
          sleep 2
          xterm -fa Monospace -fs 14 &
          sleep 2
          xdotool type "echo Hello from Linux"
          xdotool key Return
          sleep 1
          import -window root shots/screen.png

      # Also when something went wrong before, because then the pictures are interesting.
      - uses: actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9 # v7.0.2
        if: always()
        with:
          name: shots-${{ matrix.os }}
          path: shots
          retention-days: 3
```

Fetch the pictures when it is done. Each machine gets a folder:

```sh
gh run list --branch try/first      # the number of the run is in this list
gh run download <number> --dir shots
```

A picture is not always necessary. If a program can print what you want to know, for instance the colour of a pixel or the time something took, you can read it in the log right away.

## Press keys and buttons

| | How |
|---|---|
| **Windows** | `[System.Windows.Forms.SendKeys]::SendWait("^s")` types, here Ctrl + S. For a key that stays down, call `keybd_event` or `SendInput` |
| **macOS** | `osascript -e 'tell application "System Events" to key code 36'` presses Enter. `click menu item … of process …` presses anything that has a name |
| **Linux** | `xdotool key ctrl+s`, `xdotool mousemove 100 200 click 1`, `xdotool keydown shift` |

A program needs a moment until it is there. Waiting for a few seconds is simple. Better is to ask in a loop whether its window exists, and to give up after a while.

## Choose a machine and a command every time

This one starts when you ask for it, and asks what to do. GitHub only offers it if the file is in the main branch, so it has to be merged once.

<!-- example: ask.yml -->
```yaml
name: Ask

on:
  workflow_dispatch:
    inputs:
      machine:
        description: Machine
        type: choice
        options: [windows-2022, windows-2025, windows-11-arm, macos-15, macos-26, ubuntu-24.04]
      command:
        description: Command
        type: string
        required: true

permissions:
  contents: read

jobs:
  ask:
    name: ${{ inputs.machine }}
    runs-on: ${{ inputs.machine }}
    timeout-minutes: 30
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false
      - name: The command
        shell: bash
        env:
          COMMAND: ${{ inputs.command }}
        run: bash -c "$COMMAND"
```

From then on, a line is enough:

```sh
gh workflow run ask.yml -f machine=windows-2022 -f command="cargo test -p lanlah-desktop"
gh workflow run ask.yml --ref my-branch -f machine=macos-26 -f command="sw_vers"
```

On the page of the repository, there is a button for it under **Actions**. Only people who may push to the repository can press it.

## What it costs, and the limits

**Public repositories pay nothing**, for as many minutes as they want. Private ones have an allowance every month, and what comes after that costs money.

| | Per minute | Free every month without a paid plan |
|---|---|---|
| Linux | $0.006 | 2,000 minutes |
| Windows | $0.010 | 1,200 minutes |
| macOS | $0.062 | 193 minutes |

These three share one allowance of $12. Every machine counts by itself, and every started minute counts as a whole one.

- A machine works for six hours at most.
- 20 machines at the same time, and 5 of them with macOS. The others wait in line.
- 14 GB of disk are promised. Usually, there is a lot more.

These numbers are from December 2026. GitHub keeps the current ones in [prices](https://docs.github.com/en/billing/reference/actions-runner-pricing) and [limits](https://docs.github.com/en/actions/reference/limits). The machines are meant for testing and publishing what is in the repository, and not for anything else.

> [!IMPORTANT]
> In a public repository, everybody with an account can read the logs and fetch the pictures. Never print a password, and have nothing private on the screen.

## What these machines do not have

- **A graphics card.** Windows and Linux draw with the processor. It looks right, but says nothing about speed.
- **Real sound.** Windows and Linux have neither a microphone nor speakers, and macOS only pretends to have them.
- **Neighbours.** Several machines cannot see each other. Start two programs on the same one instead, or connect them with a [virtual network](https://github.com/tailscale/github-action).
- **You.** Nobody can answer a question on the screen, so whatever asks something waits forever.

Whoever needs one of these needs a real computer.

## When something does not work

| What you see | Why, and what to do |
|---|---|
| Nothing starts after a push | The name of the branch does not begin with `try/`, or the file is not in `.github/workflows` |
| `AppleEvent timed out` on macOS | A script talks to a program directly, and macOS asks somebody for permission. Talk to `System Events` instead |
| A page about privacy covers everything on `windows-11-arm` | It is the first start of Windows 11. Close it as in the example above |
| Works at home on Windows, but not there | Every step runs in PowerShell. Write `shell: bash` below `run` to have the same shell everywhere |
| A script fails with strange line ends on Windows | Git changes them there. Put `*.sh text eol=lf` into `.gitattributes` |
| `No space left on device` | Delete what you do not need any more between two steps, or build less |
| The run hangs | Something waits for an answer. Press **Cancel**, or `gh run cancel <number>`, and take a picture right before that place |
| It takes too long | Build only the part you need, `cargo build -p one-crate` for instance. [`Swatinem/rust-cache`](https://github.com/Swatinem/rust-cache) keeps what was built the last time |

## Clean up

```sh
git switch main
git branch -D try/first
git push origin --delete try/first
```

The file was only in that branch, so it is gone as well. Pictures disappear after the days in `retention-days`, logs after 90 days, and `gh run delete <number>` removes both at once.

## What LANlah does with them already

- [`checks.yml`](../.github/workflows/checks.yml) formats, lints and tests every pull request on all three systems.
- [`release.yml`](../.github/workflows/release.yml) builds the packages. `gh workflow run release.yml --ref <branch>` does everything except for publishing them, and installs and starts each package once. It is a rehearsal for a release.
