# Security policy

Tools processes files in the browser and never uploads them. The only server code is a Cloudflare Worker for optional web page capture, which receives a public URL, or HTML in high-fidelity mode.

## Reporting a vulnerability

**Please don't open a public issue.** [Report it privately](https://github.com/c0d3h01/tools/security/advisories/new) with what you found, how to reproduce it and the impact you expect. Only the maintainers can see the report.

We aim to acknowledge it within 3 working days and to share an assessment within 10 working days. With your permission, we'll credit you in the advisory and the release notes. Tools is maintained by volunteers and doesn't offer paid bug bounties.

What is in and out of scope, and our safe harbour for good-faith research, are on the [security page](https://tools.harshalsawant.com/security/).

## Supported versions

Only the live site and the latest commit on `master` get security fixes.

## Things we especially want to hear about

- Ways to bypass the Content Security Policy, or cross-site scripting.
- Anything that sends a processed file, or data from it, off the device.
- Redaction that leaves the covered content recoverable.
- Crafted files that run code, escape a worker or hang the tab.
- Abuse of the Worker at `/api/*` that gets around its rate limits or origin checks.
