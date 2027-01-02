<h1 align="center">
  <img src="packaging/brand/banner.svg" alt="Mockaw" width="100%">
</h1>

<div align="center">

**Mock HTTP APIs on your own computer.**<br>
A desktop app and a `mockaw` command, written in Rust.<br>
Compatible with [Mockoon](https://mockoon.com).

[**Download**](https://github.com/itsmeyaw/mockaw/releases) &nbsp;·&nbsp; [Features](#features) &nbsp;·&nbsp; [Install](#install) &nbsp;·&nbsp; [Command line](#command-line) &nbsp;·&nbsp; [Coding agents](#use-with-a-coding-agent) &nbsp;·&nbsp; [Report an issue](https://github.com/itsmeyaw/mockaw/issues/new)

</div>

The API you need is not ready, costs money, or never fails when you want it to. Describe it in a
file, press **Start**, and your code gets its answers from your own computer: the good ones, the slow
ones and the broken ones. There is no account and no cloud, and the file is plain JSON that you can
commit.

## Small and fast

Mockaw next to Mockoon 9.12.0, both with the same files:

| Desktop app on a Mac | Mockaw | Mockoon | Mockaw is |
|---|--:|--:|---|
| Download | **20 MB** | 131 MB | 6.5× smaller |
| Opens Stripe's API and answers the first request | **0.7 s** | 2.7 s | 4× faster |
| Memory with Stripe's API open | **179 MB** | 657 MB | 3.7× lighter |
| Memory with a small mock open | **47 MB** | 225 MB | 4.8× lighter |
| Processor at 200 requests a second | **13%** of a core | 143% of a core | 11× less |

| Command on Linux | Mockaw | Mockoon | Mockaw is |
|---|--:|--:|---|
| Starts and answers the first request | **4 ms** | 448 ms | 100× faster |
| Memory when idle | **7 MB** | 102 MB | 15× lighter |
| Requests a second, fixed answer | **277,000** | 3,400 | 80× faster |
| Requests a second, answer with Templates | **47,700** | 1,200 | 39× faster |
| Container image to download | **6 MB** | 101 MB | 18× smaller |

<details>
<summary>How this was measured</summary>

January 2027, with Mockaw 0.1.0. All values are medians, and both programs gave the same answers.

- **Desktop app:** Apple M1 Pro with 16 GB, other apps open, a Mock Server running. 10 starts, and 3
  runs for memory and processor. Stripe's API is its OpenAPI file, imported once: 612 Routes. Memory is
  the footprint of all processes of the app after 30 seconds. Processor use is with Stripe's API open.
- **Command:** Intel Xeon 8488C. Each program had 4 cores, and the load of 64 connections came from
  others. 20 starts, 5 runs for memory and 3 for requests. Mockoon ran on Node.js 24.
- **On one core** Mockaw answered 27 times as many requests with Templates and 42 times as many with a
  fixed answer. This was measured after 0.1.0, with 5 runs and Node.js 22. Mockoon does most of its
  work on one core, and Mockaw uses all of them.

</details>

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screens/rules.webp" alt="The Route POST /orders with four Responses, and the two Rules that select Out of stock." width="100%"><br>
      <b>Many answers for one Route</b><br>
      Rules on the body, query, headers, cookies or path select the Response that fits, and the list says in words when each one is sent. Responses can also take turns or come at random.
    </td>
    <td width="50%" valign="top">
      <img src="docs/screens/templates.webp" alt="The body of the Response Order placed, with Templates for the id, the customer and each item." width="100%"><br>
      <b>Answers made from the request</b><br>
      Templates fill in values from the request, fake data, dates and your own stored data. Afterwards, a Callback can tell another service what happened.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screens/crud.webp" alt="The CRUD Route /authors with its Data Bucket and the nine operations it offers." width="100%"><br>
      <b>A REST API from a list</b><br>
      Point a CRUD Route at a Data Bucket, and it lists, adds, changes and deletes the items. Changes stay in memory until the Mock Server stops.
    </td>
    <td width="50%" valign="top">
      <img src="docs/screens/streaming.webp" alt="The WebSocket Route /orders/live, which sends two messages in turn to all clients every 2000 ms." width="100%"><br>
      <b>WebSockets and streams</b><br>
      A WebSocket Route answers messages, or sends its own to one client or to all of them at an interval. An HTTP Route can stream too, such as server-sent events.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/screens/logs.webp" alt="The Logs of a Mock Server, with the body that was sent for POST /orders." width="100%"><br>
      <b>Every request in sight</b><br>
      Logs show what was asked, what was answered and by which Response. Copy a request as cURL, export it as HAR, or turn it into a Route. In Proxy Mode, what no Route matches goes on to the real API.
    </td>
    <td width="50%" valign="top">
      <img src="docs/screens/openapi.webp" alt="The dialog Reimport OpenAPI, which lists three new Routes and one new Response." width="100%"><br>
      <b>Start from OpenAPI</b><br>
      Import a specification from a file or URL. When it changes, import it again: Mockaw lists what is new and leaves what you have as it is.
    </td>
  </tr>
</table>

<table>
  <tr><td><b>Opens</b></td><td>Its own files, environments from Mockoon, and Swagger 2 and OpenAPI 3 in JSON or YAML</td></tr>
  <tr><td><b>Exports</b></td><td>OpenAPI 3, HAR, and a Dockerfile for your mock</td></tr>
  <tr><td><b>Serves</b></td><td>HTTP, HTTPS, WebSockets and server-sent events, with CORS, latency and a proxy</td></tr>
  <tr><td><b>Runs on</b></td><td>macOS, Windows and Linux, in a terminal, and as a container</td></tr>
</table>

## Install

**macOS** 13 or later on Apple Silicon, and **Linux** on x64 or arm64:

```sh
curl -fsSL https://mockaw.itsmeyaw.id/install.sh | sh
```

**Windows** 10 or later on x64, in PowerShell:

```powershell
irm https://mockaw.itsmeyaw.id/install.ps1 | iex
```

The script installs the desktop app and the `mockaw` command from the latest release, and checks each
download against its `SHA256SUMS`. Run it again to update.

| System | Desktop app | `mockaw` command |
|---|---|---|
| macOS | `/Applications`, or `~/Applications` if you cannot write there | `/usr/local/bin/mockaw`, with your password if that folder needs it |
| Windows | For your user, without administrator rights | On your `Path` |
| Linux, x64 | `~/Applications/Mockaw.AppImage`, with a menu entry | `~/.local/bin/mockaw` |
| Linux, arm64 | None | `~/.local/bin/mockaw` |

For only the command:

```sh
curl -fsSL https://mockaw.itsmeyaw.id/install.sh | MOCKAW_CLI_ONLY=1 sh
```

```powershell
$env:MOCKAW_CLI_ONLY = 1; irm https://mockaw.itsmeyaw.id/install.ps1 | iex
```

On Linux the app uses the libraries of your system: glibc 2.35 or later, `libxkbcommon0`,
`libxkbcommon-x11-0`, `libwayland-client0`, `libx11-6` and `libfontconfig1`.

### Homebrew and Scoop

Use these if you keep your programs with them. The script leaves an app that they installed alone.

**macOS**, with [Homebrew](https://github.com/itsmeyaw/homebrew-tap):

```sh
brew install --cask itsmeyaw/tap/mockaw         # the desktop app and the mockaw command
brew install itsmeyaw/tap/mockaw-cli            # or only the command
```

**Windows**, with [Scoop](https://github.com/itsmeyaw/scoop-bucket):

```powershell
scoop bucket add itsmeyaw https://github.com/itsmeyaw/scoop-bucket
scoop install itsmeyaw/mockaw                   # the desktop app
scoop install itsmeyaw/mockaw-cli               # the mockaw command
```

**Linux**: Homebrew has only the command.

```sh
brew install itsmeyaw/tap/mockaw-cli            # x64 and arm64
```

### Download

Everything is also on the [releases page](https://github.com/itsmeyaw/mockaw/releases):

| System | Desktop app | `mockaw` command |
|---|---|---|
| macOS, Apple Silicon | `.dmg` (20 MB) | `.tar.gz` (4 MB) |
| Windows, x64 | Setup (31 MB) or portable `.zip` (25 MB) | `.zip` (5 MB) |
| Linux, x64 | `.deb` (22 MB) or AppImage (25 MB) | `.tar.gz` (5 MB) |
| Linux, arm64 | None | `.tar.gz` (4 MB) |

Some downloads of the app bring the `mockaw` command too, so you need no second one:

- **Windows setup file**: yes. Open a new terminal after Mockaw has started.
- **Linux `.deb`**: yes.
- **macOS `.dmg`**: move Mockaw to Applications, then choose **Mockaw > Install the mockaw Command…**.
  macOS may ask for an administrator's password. If you delete the app, remove the link with
  `sudo rm /usr/local/bin/mockaw`.
- **Portable `.zip` and AppImage**: no.

> [!IMPORTANT]
> The packages are not signed, so macOS and Windows warn at the first start of a file that you
> downloaded in a browser. The release notes say what to do. The script, Homebrew and Scoop skip that
> check.

### Updates

The desktop app looks for a new version at the start and once a day, which **Settings** can switch
off. It installs one only after you agree. If it came from Homebrew, Scoop, a `.deb` or the portable
`.zip`, it tells you how to update instead.

The app that the script installed updates itself. On macOS and Windows the command is inside the app
and updates with it. On Linux, run the script again to update the command.

## First use

1. In the app, open an environment file (`.json`), or make a new one or the example.
2. Press **Start**. The header shows the address.
3. Call it from your code, and watch the requests arrive in **Logs**.

If you have Mockoon, the app offers to copy its environments. Your Mockoon files are not changed.

## Command line

Make a small working mock, check it and serve it:

```sh
mockaw init mock.json
mockaw validate --data mock.json
mockaw start --data mock.json                   # Ctrl+C stops it
```

Then, in another terminal:

```sh
curl http://127.0.0.1:3000/users
```

There is more:

```sh
mockaw start --data mock.json --watch           # load the file again when it changes
mockaw import --input openapi.yaml --output from-openapi.json
mockaw export --input mock.json --output openapi.json
mockaw dockerize --data mock.json --port 3000 --output ./build/Dockerfile
mockaw --help                                   # everything else
```

> [!WARNING]
> `import` and `export` overwrite the output file.

## Use with a coding agent

`mockaw mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server. With it, an agent
can make a mock, start it, change its Responses and read the requests it received. Most clients take
this configuration:

```json
{
  "mcpServers": {
    "mockaw": {
      "command": "mockaw",
      "args": ["mcp"]
    }
  }
}
```

It reads and writes only the app's data folder. Add `"--data-dir"` and a folder to `args` to allow
another one.

Without MCP, `mockaw skill` prints a guide to making and testing a mock. To install it as an
[Agent Skill](https://agentskills.io), with `mockaw` on your `PATH` (Claude Code reads
`~/.claude/skills/` instead):

```sh
mkdir -p .agents/skills/mockaw && mockaw skill > .agents/skills/mockaw/SKILL.md
```

## Docker

```sh
docker run -p 3000:3000 -v "$PWD/mock.json:/data/mock.json:ro" \
  ghcr.io/itsmeyaw/mockaw --data /data/mock.json --hostname 0.0.0.0
```

`--hostname 0.0.0.0` makes the mock reachable from outside the container, whatever its file says.

## Mockaw and Mockoon

Mockaw is an independent project, **not affiliated with Mockoon**. It is compatible with Mockoon, so you
can bring the environments you have, and most of them work the same way. Parts are derived from Mockoon
and other projects: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Build from source

Rust comes from `rust-toolchain.toml`. On Linux the desktop app also needs `libxkbcommon-dev` and
`libwayland-dev`.

```sh
cargo run --release -p mockaw-cli -- start --data ./mock.json
cargo run --release -p mockaw-desktop
```

```text
crates/
  core/       environment files, migrations and OpenAPI
  server/     the mock server
  cli/        the mockaw command
  desktop/    the desktop app, built with Rune
skills/       the guide that `mockaw skill` prints
```

`scripts/quality.sh` is the check every change passes. `scripts/package.sh` builds the release
packages of the system it runs on.
