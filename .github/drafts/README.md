# Drafts

This folder holds the drafted CI, release, and Dependabot setup: `workflows/`,
`dependabot.yml`, and the release-please config and manifest.

It's off on purpose until the repository is public. GitHub ignores this folder,
so nothing here runs.

To switch it on, move `workflows/*` to `.github/workflows/`, and
`dependabot.yml` and both `release-please-*.json` files to `.github/`. Then
update the checks and pull request sections of `CONTRIBUTING.md`.
