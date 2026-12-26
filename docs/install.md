# Install a release

Each [GitHub release](https://github.com/apkg-ai/shepherd/releases) has one archive per platform and a `SHA256SUMS` file:

| Archive | Platform |
|---|---|
| `shepherd-<version>-aarch64-apple-darwin.tar.gz` | macOS 11 or later, Apple silicon |
| `shepherd-<version>-x86_64-apple-darwin.tar.gz` | macOS 11 or later, Intel |
| `shepherd-<version>-x86_64-unknown-linux-gnu.tar.gz` | Linux x86_64 with glibc 2.39 or later (Ubuntu 24.04 or later) |

Release builds are tested on macOS 15 and Ubuntu 24.04.

## Verify and extract

```sh
grep " shepherd-<version>-<platform>.tar.gz$" SHA256SUMS | shasum -a 256 -c -   # Linux: sha256sum -c -
tar -xzf shepherd-<version>-<platform>.tar.gz
```

The archive unpacks to `shepherd-<version>-<platform>/`: `bin/` holds `shepherd-server` (the daemon), `shepherd` (the CLI) and `shepherd-mcp` (the MCP server), `share/shepherd/ui/` the web UI, and `version.json` the application, schema and export versions and source commit. Keep `bin/` and `share/` together: the daemon serves the UI from `share/shepherd/ui` beside its own `bin/`, wherever it is launched from, and refuses to start if that UI is missing. Put `bin/` on your `PATH`, or symlink the binaries into a directory that is.

The archives are not signed or notarized. If macOS refuses to open a binary because its developer cannot be verified, clear the quarantine attribute once:

```sh
xattr -dr com.apple.quarantine shepherd-<version>-<platform>
```

## Run

```sh
shepherd-server serve
```

The first start creates the data directory (`~/Library/Application Support/Shepherd/v1` on macOS, `${XDG_DATA_HOME:-~/.local/share}/shepherd/v1` on Linux, or `--data-dir`) and prints its path. Open http://127.0.0.1:7437 (`--port` to change it) and sign in with the token in `<data-dir>/owner-token`. To give agents access, see the [agent guide](https://github.com/apkg-ai/shepherd/blob/main/docs/agent-guide.md).

## Back up and upgrade

Backup runs whether or not the daemon is running; restore needs the daemon stopped.

```sh
shepherd-server backup --output <new-dir>
shepherd-server restore --from <backup-dir>
```

To upgrade, stop the daemon, take a backup, replace the extracted directory with the new release's, and start it again.

## Uninstall

Stop the daemon and delete the extracted directory. Your data stays in the data directory until you delete it.
