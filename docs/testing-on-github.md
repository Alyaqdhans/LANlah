# Testing on GitHub

GitHub lends you computers with Windows, macOS and Linux. You describe in a file what should happen, push it, and a moment later a fresh machine does it. Afterwards the machine is deleted, so you can't break anything.

That's how LANlah gets tested on systems that aren't on anyone's desk here. This page shows you how to do it yourself, in this project or any other.

- [What you need](#what-you-need)
- [The first run](#the-first-run)
- [Which machines you can use](#which-machines-you-can-use)
- [See what's on the screen](#see-whats-on-the-screen)
- [Press keys and buttons](#press-keys-and-buttons)
- [Pick a machine and a command each time](#pick-a-machine-and-a-command-each-time)
- [Costs and limits](#costs-and-limits)
- [What these machines don't have](#what-these-machines-dont-have)
- [Troubleshooting](#troubleshooting)
- [Clean up](#clean-up)
- [What LANlah already uses them for](#what-lanlah-already-uses-them-for)

## What you need

- A repository on GitHub that you can push to.
- [Git](https://git-scm.com) and [GitHub's command line tool](https://cli.github.com). On Windows: `winget install Git.Git`, then `winget install GitHub.cli`
- To sign in once: `gh auth login`

## The first run

Use a separate branch whose name starts with `try/`. The file below only runs for branches like that, so nothing else in the repository is affected.

```sh
git switch -c try/first
```

Save this as `.github/workflows/try.yml`. The last line is the important one: put any command there.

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
| `on: push: branches` | Starts automatically after every push to a branch that begins with `try/` |
| `permissions` | The machines can read the repository but can't change anything in it |
| `matrix: os` | One machine for each name in the list, all at once |
| `fail-fast: false` | If one of them fails, the others keep going |
| `timeout-minutes` | Stops a program that hangs. Without this, it would run for six hours |
| `actions/checkout` | Copies your branch onto the machine |
| `run` | Any command. It can have several lines, see below |

Push it and watch:

```sh
git add .github/workflows/try.yml
git commit -m "Try it on all systems"
git push -u origin try/first

gh run watch                # pick the run and follow it
gh run view --log           # read everything afterwards
gh run view --log-failed    # or only the parts that failed
```

You'll find the same on GitHub, under **Actions**. To try something else, change the file and push again.

## Which machines you can use

| `runs-on` | What it is | Good for |
|---|---|---|
| `windows-2022` | Windows Server 2022, build 20348 | The closest you can get to Windows 10 |
| `windows-2025` | Windows Server 2025, build 26100 | Based on Windows 11 24H2 and looks like it |
| `windows-11-arm` | Windows 11 25H2 itself, build 26200, on an ARM processor | The real Windows 11. Programs for normal PCs run there too, just more slowly |
| `macos-15`, `macos-26` | macOS on an Apple processor | |
| `macos-15-intel`, `macos-26-intel` | macOS on an Intel processor | |
| `ubuntu-24.04`, `ubuntu-26.04` | Ubuntu, without a desktop | Everything without a window, and [windows on a virtual screen](#see-whats-on-the-screen) |
| `ubuntu-24.04-arm` | The same on an ARM processor | |

There are also names that end in `-latest`. One day they switch to a new version, and something fails even though you haven't changed anything. GitHub has a [current list](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) of the machines and of [what's installed on each of them](https://github.com/actions/runner-images#available-images): compilers, browsers, Python, Rust and much more.

You're an administrator on all of them: `sudo` doesn't ask for a password, and Windows doesn't ask for confirmation.

## See what's on the screen

Nobody sits in front of these machines, but Windows and macOS still have a screen with 1024 × 768 pixels. Linux gets a virtual one. This starts a program on each of them, types something and takes a screenshot. Save it as `.github/workflows/try-pictures.yml`:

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

Download the pictures when it's done. Each machine has its own folder:

```sh
gh run list --branch try/first      # shows the number of the run
gh run download <number> --dir shots
```

You don't always need a picture. If a program can print what you want to know, such as the colour of a pixel or how long something took, you can read it in the log right away.

## Press keys and buttons

| | How |
|---|---|
| **Windows** | `[System.Windows.Forms.SendKeys]::SendWait("^s")` types Ctrl + S. To hold a key down, call `keybd_event` or `SendInput` |
| **macOS** | `osascript -e 'tell application "System Events" to key code 36'` presses Enter. `click menu item … of process …` presses anything that has a name |
| **Linux** | `xdotool key ctrl+s`, `xdotool mousemove 100 200 click 1`, `xdotool keydown shift` |

A program needs a moment to start. The simple way is to wait a few seconds. It's better to check in a loop whether its window exists, and to give up after a while.

## Pick a machine and a command each time

This one starts when you want it to, and asks what to do. GitHub only offers it if the file is on the main branch, so you have to merge it once.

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

From then on, one line is enough:

```sh
gh workflow run ask.yml -f machine=windows-2022 -f command="cargo test -p lanlah-desktop"
gh workflow run ask.yml --ref my-branch -f machine=macos-26 -f command="sw_vers"
```

On GitHub, there's also a button for it under **Actions**. Only people who can push to the repository can use it.

## Costs and limits

**Public repositories are free**, with unlimited minutes. Private ones have a monthly allowance, and everything beyond that costs money.

| | Per minute | Free every month without a paid plan |
|---|---|---|
| Linux | $0.006 | 2,000 minutes |
| Windows | $0.010 | 1,200 minutes |
| macOS | $0.062 | 193 minutes |

These three share one allowance of $12. Every machine counts separately, and every started minute counts in full.

- A machine can run for up to six hours.
- You can use 20 machines at once, 5 of them with macOS. The others wait in a queue.
- You're guaranteed 14 GB of disk space. Usually there's a lot more.

These numbers are from December 2026. GitHub keeps the current ones in [prices](https://docs.github.com/en/billing/reference/actions-runner-pricing) and [limits](https://docs.github.com/en/actions/reference/limits). The machines are meant for testing and publishing what's in the repository, and nothing else.

> [!IMPORTANT]
> In a public repository, anyone with an account can read the logs and download the pictures. Never print a password, and keep anything private off the screen.

## What these machines don't have

- **A graphics card.** Windows and Linux draw with the processor. It looks right, but tells you nothing about speed.
- **Real sound.** Windows and Linux have no microphone and no speakers, and macOS only simulates them.
- **Neighbours.** The machines can't see each other. Start two programs on the same one instead, or connect them with a [virtual network](https://github.com/tailscale/github-action).
- **You.** Nobody can answer a question on the screen, so a program that asks something waits forever.

If you need one of these, you need a real computer. [`pair.py`](../scripts/pair.py) measures LANlah between two of them, and [`adapters.py`](../scripts/adapters.py) finds out what the graphics card of a Linux computer can do with video.

## Troubleshooting

| What you see | Why, and what to do |
|---|---|
| Nothing starts after a push | The name of the branch doesn't begin with `try/`, or the file isn't in `.github/workflows` |
| `AppleEvent timed out` on macOS | A script talks to a program directly, and macOS asks for permission. Talk to `System Events` instead |
| A page about privacy covers everything on `windows-11-arm` | Windows 11 is starting for the first time. Close it as in the example above |
| It works on your own Windows, but not there | Every step runs in PowerShell. Write `shell: bash` below `run` to use the same shell everywhere |
| A script fails with strange line endings on Windows | Git changes them there. Put `*.sh text eol=lf` into `.gitattributes` |
| `No space left on device` | Delete what you no longer need between two steps, or build less |
| The run hangs | Something is waiting for an answer. Press **Cancel** or run `gh run cancel <number>`, and take a picture right before that step |
| A Windows machine vanishes in the middle of it, without a log, and not even the time limit ends the run | An installer has closed GitHub's own program. Windows closes everyone who has a file open that is about to be replaced, and GitHub looks into each program that uses the network. Wait until nobody has it open, as `Wait-Calm` in [`try.ps1`](../packaging/windows/try.ps1) does. To end such a run: `gh api -X POST repos/<owner>/<repository>/actions/runs/<number>/force-cancel` |
| It takes too long | Only build the part you need, for example with `cargo build -p one-crate`. [`Swatinem/rust-cache`](https://github.com/Swatinem/rust-cache) keeps what was built last time |

## Clean up

```sh
git switch main
git branch -D try/first
git push origin --delete try/first
```

The file was only on that branch, so it's gone too. Pictures are deleted after the number of days in `retention-days`, logs after 90 days, and `gh run delete <number>` deletes both right away.

## What LANlah already uses them for

- [`checks.yml`](../.github/workflows/checks.yml) formats, lints and tests every pull request on all three systems.
- [`release.yml`](../.github/workflows/release.yml) builds the packages. `gh workflow run release.yml --ref <branch>` does everything except publishing them, and installs and starts each package once. It's a rehearsal for a release.
- [`try-layer.sh`](../packaging/linux/try-layer.sh) is part of that. The Linux machines can run another computer inside of them, so it starts Fedora CoreOS there, which works like Bazzite and Silverblue. LANlah is installed, replaces itself with a newer version, and has to survive three restarts.
