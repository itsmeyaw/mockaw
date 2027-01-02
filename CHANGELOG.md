# Changelog

What a user of Mockaw notices, newest first ([how it is made](docs/releasing.md)).

## [0.1.1](https://github.com/itsmeyaw/mockaw/compare/v0.1.0...v0.1.1) - 2027-01-02

### Fixed

- desktop: install the mockaw command with the app ([#73](https://github.com/itsmeyaw/mockaw/pull/73))
- server: name the first Route that may answer
- desktop: find duplicates once typing a path pauses
- never wait for a pipe in the place of a file
- core: read no more of a file than is expected
- desktop: ask about Quit over what is open
- desktop: give a true reason for a late file
- desktop: look at the file after a failed first write
- desktop: offer a server command only when it can act
- desktop: say what keeps requests from a Route as served
- desktop: never write over a file that opened late
- desktop: send an edit written early on Keep mine
- desktop: name ways round a refused dialog that work
- desktop: say why a late file was not used
- desktop: say what an OpenAPI import left out
- desktop: close every menu with a command
- show a body that reads like the mark of a file
- desktop: let every dialog hold back commands and drops
- desktop: say to start a server only when it can
- desktop: remember what a reimport selects
- desktop: drop a file chosen for a closed dialog
- desktop: explain a file dialog that cannot open
- desktop: start a stopping Mock Server to record
- desktop: keep a closed list of repairs closed
- desktop: remember Folders that open by themselves
- desktop: remember what opening an open file selects
- desktop: send an edit made before Keep mine
- core: check for a regular file in one place
- core: tell a twin of an allowed folder in another case apart
- core: open nothing on Linux before it is known to be the file
- read only the file that was checked, and read it once
- cli: say what was left out or replaced in a file
- server: report statuses and headers that cannot be sent
- server: count a text for uniqueArray before splitting it
- server: move file names with many extensions
- server: name a FALLBACK Route that may answer first
- server: move Helpers that are asked for much
- server: keep the Admin API token from proxy targets
- server: do not record //mockoon-admin requests
- server: keep short loops on their worker
- server: end a broadcast that a change replaced
- server: read the path as a broadcast starts
- server: record requests and Callbacks the same way
- server: keep the host of a Callback URL with a later @
- server: keep one broadcast when a Route changes
- server: show the query parameters Templates saw
- server: bound how deep mixed form fields nest
- server: hide unescaped passwords in Callback URLs
- server: answer 500 for an unsendable status in a file
- mcp: know a link by every spelling of its path
- mcp: refuse a link that leads elsewhere since read
- mcp: name the argument that is negative
- mcp: name the argument that has a fraction
- mcp: refuse decimals that may not be exact
- mcp: take whole numbers written as decimals
- mcp: refuse arguments that a tool does not have

### Faster

- server: decode only segments with a percent sign
- server: share the head between replies that wait
- mcp: do not copy the arguments of a call

## [0.1.0](https://github.com/itsmeyaw/mockaw/releases/tag/v0.1.0) - 2027-01-02

The first release of Mockaw: mock HTTP APIs on your own computer. Compatible with Mockoon.

- A desktop app for macOS, Windows and Linux to edit environments, run mock servers and read their logs.
- The `mockaw` command to start, check, import and export environments, and to make a container image.
- Templates, rules, data buckets, CRUD routes, callbacks, WebSocket and streaming routes, proxy mode
  and TLS, as in Mockoon 9.12.0. What differs is in docs/known-differences.md.
- Import and export of OpenAPI files, with import again from a newer file.
- For coding agents: `mockaw mcp` and `mockaw skill`.
