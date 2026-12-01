# Contributing

Thanks for helping! Musictify is a community project.

1. Open an issue first for larger changes so we can agree on the approach.
2. Fork, create a branch, and keep pull requests focused.
3. Run the checks in [DEVELOPMENT.md](DEVELOPMENT.md) (`cargo fmt`, `clippy -D warnings`, tests, `pnpm lint`, `pnpm typecheck`).
4. Add tests for new behaviour. Do not mark features as done in ROADMAP.md unless they are tested.

## Ground rules

- No telemetry, ads, or tracking. Network access must be opt-in and documented.
- No fake functionality: buttons must work, recommendations and stats must come from real data.
- No DRM circumvention and no integrations with services whose terms forbid downloading
  (see [PROVIDERS.md](PROVIDERS.md)).
- Never commit secrets, credentials or copyrighted audio. Test fixtures are generated at test time.
- New dependencies must have licences compatible with MIT distribution; add them to THIRD_PARTY_NOTICES.md.

By contributing you agree your contributions are licensed under the MIT License and that you follow the
[Code of Conduct](CODE_OF_CONDUCT.md).
