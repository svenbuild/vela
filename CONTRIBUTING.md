# Contributing

Please open an issue before you start on a larger change, so we can agree on it
first.

## Setup

See the build section in [README.md](README.md). On NixOS, `nix-shell` gives
you every tool you need.

## Before you open a pull request

```
npm run lint:check
npm run ts
npm run test:unit:run
cd src-tauri && cargo test
```

Work on a branch and open a pull request to `main`. CI must be green before
merge. Product decisions are in [docs/DECISIONS.md](docs/DECISIONS.md), the
status per feature in [docs/ROADMAP.md](docs/ROADMAP.md).
