# Project history

Record each completed Monkey Commander enhancement or security fix in the Unreleased section of [CHANGELOG.md](CHANGELOG.md) with the change that implements it. When cutting a release, move those entries under its version and keep the upstream release history below the fork's entries.

## Disabled buttons

Give every disabled or unavailable button a tooltip explaining why it is unavailable and, where possible, how to enable it. Keep the tooltip available while the button is disabled.

## Roadmap labels

Keep development phase numbers in design workshops and the roadmap only. Use the names of features and actions in the application, user guide and changelog. When implementing an approved preview, omit its development labels.

## Commit attribution

When Codex contributes to a Monkey Commander change, keep the human author and add this trailer once at the end of the commit message, after a blank line:

```text
Co-authored-by: Codex <199175422+chatgpt-codex-connector[bot]@users.noreply.github.com>
```
