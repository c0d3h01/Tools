# Contributing to Tools

Thanks for helping. Tools makes one promise: your files stay on your device. Every change is judged against that first.

## Before you start

- **Bugs:** open an issue with the tool, the browser and what you expected. Don't attach documents that contain personal information; describe the file or make a small one that shows the problem.
- **New tools or large changes:** open an issue first so we can agree on the shape before you write code.
- **Security problems:** report them privately, as described in [SECURITY.md](SECURITY.md).

## Set up

You need Node 22 or later.

```sh
npm ci
npm run dev        # copies engine assets, then serves http://localhost:4321
```

Changing the Rust core in `core/` also needs [rustup](https://rustup.rs). See [core/README.md](core/README.md).

## Make the change

[AGENTS.md](AGENTS.md) has the commands, the code layout and the project's rules. They apply to everyone, not only coding agents. It links to the guides for the engine, new tools and visual work.

Keep pull requests focused. A fix and an unrelated refactor are two pull requests.

## Check it

```sh
npm run check      # types, Svelte and the design-token lint
npm test           # unit tests
npm run verify     # everything: the above, the build, every tool in Chromium and the npm package
```

GitHub only lints a pull request, so run `npm run verify` yourself and say in the pull request that it passed.

The first full run needs a browser: `npx playwright install chromium`.

For visual changes, include before and after screenshots at desktop and phone widths in the pull request.

## Licence

By contributing you agree your work is released under the [Apache License 2.0](LICENSE).
