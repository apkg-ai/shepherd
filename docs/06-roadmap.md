# 06 — Roadmap and release

Stable v1 is built: every step of the [implementation handbook](../plan/steps/README.md) is complete with its checks recorded, and `plan/validate.py` fails if one is not. Progress is tracked in [#12 Stable v1 implementation roadmap](https://github.com/apkg-ai/shepherd/issues/12) and the [v1 milestone](https://github.com/apkg-ai/shepherd/milestone/2).

## Release checklist

1. Set `version` under `[workspace.package]` in `core/Cargo.toml` to the release, for example `1.0.0`, build so `core/Cargo.lock` follows, and merge that change: the release workflow refuses a tag that differs from `v` + that version.
2. On that merge commit, check that the Quality Gates, Dependency Scan and SAST workflows passed (they run on every push to `main`), then start Performance by hand (`workflow_dispatch`) on `main` and check that it passes: it does not run on pushes.
3. Publish a GitHub release tagged `v1.0.0` from that commit. The Release workflow builds the three archives, smoke-tests each from an unrelated directory, and attaches them with `SHA256SUMS`.
4. Download one archive, verify it against `SHA256SUMS` and follow [install.md](install.md) from a clean machine or user.
5. Close [#79 v1 028 Documentation and release readiness](https://github.com/apkg-ai/shepherd/issues/79), [#12](https://github.com/apkg-ai/shepherd/issues/12) and the milestone.

## Compatibility

- **Storage.** v1 starts from fresh storage in `…/shepherd/v1`. It never reads or converts the MVP database: it refuses `~/.shepherd/shepherd.db` and any nonempty non-v1 file and leaves them untouched, so MVP data stays available as an archive.
- **Schema.** The database is schema version 1. A binary refuses a database whose schema identity it does not know, including one written by a newer release. Take a backup before every upgrade; to downgrade, restore the backup taken with the older release.
- **Export.** Project exports use format 2.0.0 ([schema](../plan/contracts/export.schema.json)); v1 imports exactly that version.
- **API.** The REST API lives under `/api/v1` and is described by [openapi/shepherd.yaml](../openapi/shepherd.yaml). It is not compatible with the MVP API.
- **Credentials.** Tokens belong to one data directory. A full restore keeps them valid; an imported project's agents come back revoked.
- **Platforms.** macOS 11 or later on Apple silicon and Intel, and Linux x86_64 with glibc 2.39 or later. Archives are not signed or notarized, and there is no automatic updater or package-manager formula.

## After v1

| Issue | Impact |
|---|---|
| [#15 F3: Native app (Tauri)](https://github.com/apkg-ai/shepherd/issues/15) | A desktop app embedding `shepherd-core` and reusing the UI. |
| [#16 F4: Token auth for remote reachability](https://github.com/apkg-ai/shepherd/issues/16) | Reaching the hub from other machines; v1 listens on loopback only. |
| [#95 Content-addressed file store for large agent traces](https://github.com/apkg-ai/shepherd/issues/95) | Storing traces larger than a 65,536-character document revision. |
| [#97 Portable export/import and backup enhancements](https://github.com/apkg-ai/shepherd/issues/97) | The backup and portability improvements still listed there. |
| [#121 Move timestamps from chrono to time](https://github.com/apkg-ai/shepherd/issues/121) | Clears the RUSTSEC-2026-0543 unmaintained-crate advisory. |
| [#103 Split openapi/shepherd.yaml into modular files](https://github.com/apkg-ai/shepherd/issues/103) | Easier contract review, with no change to the API. |
| [#29 Evaluate Spectral replacement](https://github.com/apkg-ai/shepherd/issues/29) | Keeps contract linting on a maintained tool. |
