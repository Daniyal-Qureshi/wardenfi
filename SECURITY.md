# Security policy

WardenFi logs in to your router with its admin password and can block devices
on your network, so security problems matter. Thank you for reporting them
responsibly.

## Reporting a vulnerability

**Please don't open a public issue.** Report it privately instead:

1. Go to the repository's **Security** tab.
2. Click **Report a vulnerability**.
3. Describe the problem, how to reproduce it and what an attacker could do.

Please don't include your real router password, session cookies or your
network's MAC or IP addresses. Made-up values are enough.

This is a volunteer project, so there's no fixed response time. Expect a first
reply within about a week. Once a fix is released, you'll be credited in the
release notes unless you'd rather not be.

## Supported versions

Only the latest release gets security fixes.

## What counts

Examples of what to report:

- The router password leaking: into logs, files, the UI or anywhere other
  than the system password store
- A device name, or anything else that comes from the router or the network,
  running code in the app's windows
- Ways for someone on the network, or a web page, to make the app block or
  unblock devices
- The app talking to anything other than the router you logged in to
- Problems in the release builds or the workflow that produces them

Not in scope:

- Weaknesses of the router itself, such as its admin page using plain HTTP or
  its default passwords. Report those to the router's maker.
- The warning macOS and Windows show because releases aren't signed yet. This
  is known; see the release notes.
- Someone who already controls your user account reading the app's settings.

## How WardenFi protects you

- The router password is kept in the system password store (macOS Keychain,
  Windows Credential Manager or the Linux Secret Service), never in a file.
- The app sends nothing anywhere except to your router: no accounts, no
  analytics, no update checks.
- Everything the router or a device reports, including device names, is
  escaped before it's shown. Tests check this.
- The windows can only load the app's own files (Content Security Policy).
- No `unsafe` Rust is allowed in the code.
- Releases are built by GitHub Actions from the public source code, with a
  `SHA256SUMS.txt` to check downloads against.
