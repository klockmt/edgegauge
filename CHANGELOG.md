# Changelog

All notable changes to this project are written here, in the form of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [SemVer](https://semver.org/).

## [Unreleased]

### Added

- The `edgegauge.plugin/v1` format, with daily sums a plugin declares.
- The series ids of the history.
- The types of the API: status, history and capabilities.
- History queries by period or by range, with strict checking.
- An optional TOML configuration file, with an example in `config/`.
- Empty places for reading the machine, judging its state, the history file and the plugins.
- The figures of a sample under their series ids.
- Daily sums of plugin figures: energy and time above a limit, per local day.
- JSON Schemas of the API and the plugin format in `schema/`, written by `edgegauge schema`.
- The server: the API and the embedded page, `GET` and `HEAD` only, for the machine's own names.
- The agent samples every 10 s, keeps the latest figures and answers the server from them.
- Made-up figures of every situation in `fixtures/`.
- Answers from the fixtures, for building the page without a machine.
- `edgegauge serve`: loopback by default, never a wildcard address, the history flushed on SIGTERM.
- A guide for development, with who owns which file, in `docs/DEVELOPMENT.md`.
- The plugin schema states the id and `ttl_s` limits the agent checks.
- Reports in `metrics.d`, valid for their `ttl_s`, read only from files nobody but root and the agent can write.
- Exec plugins: the executables of `plugins.d` run at each sample, together, each in its own process group, for at most 3 s and 64 KiB of output.
- A guide for writing plugins, in `docs/PLUGINS.md`.
