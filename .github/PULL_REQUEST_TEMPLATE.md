## Summary

<!-- Describe what changed and why. Include design decisions or invariants if relevant. -->

## Related Issue

<!-- Closes # -->

## Checklist

- [ ] `mise run check` passed locally (or relevant `check:rust` / `check:ui` + `fmt:check`)
- [ ] `mise run types` ran if `crates/fxg-protocol` changed
- [ ] `mise run sqlx:prepare` ran if `crates/fxg-db/migrations` or `sqlx::query!` changed
- [ ] State docs (`docs/01`–`07`, `development.md`, `troubleshooting.md`) updated if invariants, CLI commands, or API boundaries changed
