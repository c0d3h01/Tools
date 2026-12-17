# Security policy

Tools processes PDFs in the browser. Files are never uploaded to a Tools
server. The only server code is a Cloudflare Worker that handles optional web
page capture (it receives a public URL, or HTML in high-fidelity mode). The full write-up, including what is in and out of scope and our
safe harbour for good-faith research, is on the site at
[/security/](https://tools.harshalsawant.com/security/) and in
[`src/pages/security.md`](src/pages/security.md).

## Reporting a vulnerability

**Please don't open a public issue.** Report it privately instead:

1. Go to [Security → Report a vulnerability](https://github.com/c0d3h01/tools/security/advisories/new).
2. Describe what you found, how to reproduce it and the impact you expect.
   A proof of concept helps.

Only the maintainers can see the report. We aim to acknowledge it within
3 working days and to share an assessment within 10 working days. With your
permission, we'll credit you in the advisory and in the release notes.
Tools is maintained by volunteers and doesn't offer paid bug bounties.

## Supported versions

Only the live site and the latest commit on `main` get security fixes.

| Version | Supported |
| --- | --- |
| 2.x (current site) | Yes |
| 1.x (Go server) | No. It was replaced by the client-side rewrite. |

## Things we especially want to hear about

- Ways to bypass the Content Security Policy, or cross-site scripting.
- Anything that sends a processed file, or data from it, off the device.
- Redaction that leaves the covered content recoverable.
- Crafted PDFs that run code, escape a worker or hang the tab.
- Abuse of the Worker at `/api/*` that gets around its rate limits or
  origin checks.
