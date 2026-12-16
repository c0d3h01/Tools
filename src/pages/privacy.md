---
layout: ../layouts/Legal.astro
title: Privacy policy
description: How Tools handles your documents and personal data. Files are processed in your browser and never uploaded; this policy lists every exception.
summary: Tools is designed so that we never receive your documents. This policy explains the few things that do leave your device, who receives them and why.
---

## The short version

- **Your files are not uploaded.** Every tool except web capture runs entirely in your browser tab. The file is read from your disk into the tab's memory, processed there and handed back to you as a download.
- **No accounts, no analytics, no advertising, no cookies.** We do not profile you and we do not sell or share personal information.
- **One optional feature sends data to a service**, only when you use it: web capture (a web address or HTML). It is described below.
- **Our hosting provider sees basic request data**, such as your IP address, as any website host does. We use it only to run, protect and rate-limit the service.

## Who we are

Tools is an open-source project maintained by Harshal Sawant and contributors. The source code is public at [github.com/c0d3h01/tools](https://github.com/c0d3h01/tools). For the purposes of data protection law, the maintainer is the controller of the limited personal data described in this policy. You can reach us through the contact options at the end of this page.

## What happens to your documents

When you open a tool, your browser downloads Tools' program code (for example pdf.js, pdf-lib, qpdf and Tesseract) from this website. When you choose a file, it is read into your browser's memory and processed by that code on your device. The result is created on your device and offered as a download. **Your document is not transmitted to Tools or to anyone else.**

- **Passwords** you type to open or protect a PDF are used inside the tab and never sent anywhere.
- **Files passed between tools** (for example from one tool's result to the next tool) are stored temporarily in your browser's own storage on your device. They are deleted when the next page reads them, and anything older than ten minutes is ignored and deleted.
- **Closing the tab** discards everything held in memory.

## Data that leaves your device

### Web capture: HTML to PDF

HTML files you choose are converted on your device. If you enter a web address, or ask for high-fidelity rendering, the address or the HTML is sent to Tools' API and to Cloudflare Browser Run, which opens it in a headless browser, prints it to PDF and returns the file. Nothing is kept after the response is sent.

### OCR language data

The first time you use OCR in a language, your browser downloads the language data file from the jsDelivr content delivery network. Your scans are not sent; jsDelivr receives an ordinary request for a public file, including your IP address, under [its own privacy policy](https://www.jsdelivr.com/terms/privacy-policy-jsdelivr-net).

### Hosting and security logs

Tools is served by Cloudflare. Like any web host, Cloudflare processes technical information about each request, including your IP address, the time, the address requested, your browser's user-agent string and the response status, in order to deliver the site and protect it from abuse. For Tools' API we additionally:

- use your IP address, transiently, to apply rate limits so that one visitor cannot exhaust the service for others;
- keep operational logs and error traces (request path, status, timing and error messages) for a short period set by Cloudflare, to diagnose faults. **Request bodies, and therefore the addresses and HTML you send, are not logged.**

## Legal bases (EU and UK)

Where the GDPR or UK GDPR applies, we rely on:

- **performing the service you ask for** (Article 6(1)(b)) when you use web capture;
- **our legitimate interests** (Article 6(1)(f)) in operating a secure, reliable service, for hosting and security logs and rate limiting.

We do not make decisions about you based solely on automated processing.

## Who receives data

| Recipient | What | Why |
| --- | --- | --- |
| Cloudflare, Inc. | Request data; addresses or HTML for web capture | Hosting, security and page rendering |
| jsDelivr | Requests for OCR language files | Delivering public files |

We do not sell personal information, share it for cross-context behavioural advertising, or give it to data brokers.

## International transfers

Cloudflare operates a global network, so request data may be processed outside your country. Cloudflare provides safeguards recognised under data protection law, such as the EU Standard Contractual Clauses and participation in the EU–US Data Privacy Framework.

## How long we keep data

- **Documents:** never received, so never kept.
- **Web-capture inputs:** processed to produce the response, then discarded.
- **Operational logs:** kept only for the short retention period of Cloudflare's logging service, then deleted automatically.

## Your rights

Depending on where you live, you may have the right to access, correct, delete or receive a copy of your personal data, to object to or restrict its processing, and to complain to your data protection authority. This includes rights under the GDPR and UK GDPR, the California Consumer Privacy Act as amended by the CPRA, and India's Digital Personal Data Protection Act, 2023.

Because Tools has no accounts and keeps no documents, we usually hold nothing that can be linked to you beyond short-lived logs. If you would like to exercise a right, contact us and we will respond within the time the law requires. We will not discriminate against you for exercising your rights.

## Children

Tools is a general-purpose tool and is not directed at children under 13, or under the age of digital consent where you live. We do not knowingly collect personal data from children.

## Security

Tools is built so that the most sensitive data, your documents, never reaches a server. The site uses HTTPS everywhere, a strict Content Security Policy, no third-party scripts and no tracking. See [Security](/security/) for details and for how to report a vulnerability.

## Changes to this policy

If we change how Tools handles data, we will update this page and the date at the top. Substantial changes are also recorded in the project's [release notes](https://github.com/c0d3h01/tools/releases) on GitHub.

## Contact

- General questions: [open an issue](https://github.com/c0d3h01/tools/issues/new/choose) on GitHub.
- Anything private or sensitive, including data protection requests: submit a [private report](https://github.com/c0d3h01/tools/security/advisories/new), which only the maintainers can read.
