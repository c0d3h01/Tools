---
layout: ../layouts/Legal.astro
title: Security
description: How Tools protects your files, and how to report a security problem to the maintainers.
summary: Our best protection is the design itself. Your files are processed in your browser tab and are never sent to a Tools server. This page covers what that protects you from, what it doesn't, and how to report a problem.
---

## How Tools is built

- **Processing on your device.** Every PDF tool runs in your browser tab. PDF.js, pdf-lib, qpdf (compiled to WebAssembly) and Tesseract run in web workers loaded from this site's own origin. The file is read from your disk into memory, and the result is offered to you as a download. It is never uploaded.
- **A static site.** The website is a set of static files served by Cloudflare. It has no accounts, no database and no stored user content.
- **One small server.** A Cloudflare Worker answers only the one optional feature that needs a server: web page capture, which receives a public URL, or the HTML you choose when you ask for high-fidelity rendering. It stores nothing it is sent, and it limits how many requests each IP address can make.

## Protections in the browser

- **Content Security Policy.** Every page carries a strict, hash-based policy. Scripts can load only from Tools itself, and network requests may go only to Tools and jsDelivr (for OCR language data). Plugins, frames and embedding by other sites are blocked.
- **Security headers.** These include HTTPS everywhere with HSTS, `X-Content-Type-Options: nosniff`, a strict referrer policy, a cross-origin opener policy, and a permissions policy that turns off camera, microphone, location, payment and USB access.
- **Reading untrusted PDFs.** Tools never loads PDF.js's scripting sandbox, so JavaScript embedded in a PDF never runs, and the Content Security Policy forbids `eval`. Files are parsed in workers, away from the page.
- **No tracking.** There are no cookies, no analytics and no third-party advertising scripts. See [Cookies and storage](/cookies/).
- **Redaction that removes content.** Every page that contains a redaction is rebuilt as an image. The covered text and graphics are gone from the output file, not just hidden under a box.

## What this does not protect against

- **A compromised device.** If your device or browser is compromised, by malware or a malicious extension, files you open anywhere can be read. Tools cannot protect against that.
- **Features that use a server.** Web capture sends the address you enter, or your HTML when you ask for high-fidelity rendering, to Cloudflare Browser Run. Use it only for pages you're comfortable sending.
- **Password strength.** Protecting a PDF uses AES-256, but a weak password can still be guessed.
- **Signatures.** Tools adds a visible signature image. It is not a cryptographic digital signature and does not prove who signed or that the file is unchanged.

## Reporting a vulnerability

Please report security problems privately, through a GitHub security advisory:

- **[Open a private vulnerability report](https://github.com/c0d3h01/tools/security/advisories/new).** Only the maintainers can see it.
- Include what you found, the steps to reproduce it, and the impact you expect. A proof of concept helps.
- Please don't open a public issue, pull request or discussion for an unfixed vulnerability.

We aim to acknowledge a report within 3 working days and to share an assessment within 10 working days. We'll keep you updated until it's fixed, and with your permission we'll credit you in the advisory and the release notes. Tools is maintained by volunteers and does not offer paid bug bounties.

### In scope

- The website and its client-side code, and the Worker at `/api/*`.
- This repository's code, build scripts and continuous integration.
- Content Security Policy bypasses, cross-site scripting, data exfiltration from a processed file, redaction that leaves recoverable content, and injection through crafted PDFs.

### Out of scope

- Findings that need a compromised device, browser or extension.
- Reports from automated scanners with no demonstrated impact, missing best-practice headers with no exploit, or clickjacking on pages with no sensitive actions.
- Denial of service through traffic volume, social engineering, or physical attacks.
- Bugs in upstream projects such as PDF.js or Tesseract. Please report those to the project first, then tell us if Tools needs to update.

## Safe harbour

We won't pursue legal action, or ask anyone else to, for security research that:

- is done in good faith to find and report vulnerabilities;
- avoids privacy violations, data destruction and service disruption, and uses only accounts and data you own;
- stops as soon as it confirms a problem, and doesn't keep or share any data it reached;
- gives us reasonable time to fix the problem before you publish anything.

If you're unsure whether something is allowed, ask in a private report first. This safe harbour covers only Tools. It cannot authorise testing of Cloudflare, jsDelivr or any other company's systems.

## Supported versions

Only the version running at the live site and the latest commit on the `main` branch get security fixes. Tools is a website and has no older releases to patch.

## Machine-readable contact

Our contact details are also published as a [`security.txt`](/.well-known/security.txt) file, following RFC 9116.
