# Release scope and validation

The 0.6.0 candidate packages the incoming-work Inbox and ownership contracts
against published SDK 0.4.0. Source builds do not establish published availability.
CI verifies the exact SDK tag, downloads its crate and validates its checksum
before qualification can succeed. Each Linux/macOS archive rehearsal also runs
Inbox import/list/accept against its extracted executable before upload. Windows
checks Inbox command availability and the documented refusal to create a local
Unix-permission store; remote HTTPS intake remains its supported path. See GitHub Releases for published binaries.

## Supported scope

Local observation supports Codex, Claude Code, Cursor, OpenCode, Devin CLI,
Grok CLI and Hermes through the CLI. Consult the CLI compatibility matrix for
storage formats, tested tool versions and the distinction between import and live updates.
Local observation is read-only; provider actions require a separately connected provider.

## Outstanding work

- Voice capture/playback is deferred. The helper voice command deliberately returns
  `not_implemented`; endpoint configuration is not microphone or streaming-audio support.
- Full conversational chat-panel acceptance is distinct from the working model-backed
  Explain path. Do not mark all chat milestones complete based on explanation demos.
- Keep platform-specific acceptance explicit: physical Android, Windows local observation,
  fractional scaling, large fleets and hidden/reduced-motion performance need their own evidence.
- Marketplace approval and AUR availability require external confirmation; a public
  repository or GitHub release does not establish a store listing.
- Homebrew publication proposes a formula PR after qualification; required tap
  checks and maintainer review remain necessary before availability. Configure
  the scoped credential described in [Homebrew publishing](homebrew-publishing.md).

## Documentation authority

README and docs describe supported installation and operation. `.specify/specs`
retains design requirements; `.specify/evidence` records dated test results.
Old candidate plans and unchecked prelaunch checklists are historical, not current
release blockers or proof of missing implementation. Do not erase recorded test
limitations or treat screenshots as exhaustive platform certification.
