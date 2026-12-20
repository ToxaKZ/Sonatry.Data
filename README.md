# Sonatry.Data

[Sonatry](https://github.com/ToxaKZ/Sonatry#readme) / [Build and run](#build-and-run) · [Native ABI](ABI.md) · [MIT](LICENSE)

Embeddable Rust storage for audio sessions, transcript revisions and results linked
to exact source revisions. Version `0.2.0-alpha.1`, native ABI `1`, MIT license.

The first backend uses SQLite through SeaORM 2, FTS5 for current transcript text,
and immutable PCM16 files for audio. To transcribe new audio, use [Sonatry.Core](https://github.com/ToxaKZ/Sonatry.Core).
Data works independently. An app can reopen a meeting, search its transcript
and play audio without starting a recognizer. Both [.NET](https://github.com/ToxaKZ/Sonatry.Net#embed-data)
and [Node.js](https://github.com/ToxaKZ/Sonatry.Node#save-results-and-read-audio) expose the storage API.

## Build and run

Install the Rust version in `rust-toolchain.toml`, then run:

```sh
cargo fmt --all --check
cargo test --all-targets --locked
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo build --release --locked
cargo run --locked --example archive -- "$(mktemp -d)/archive.db"
```

Look for `"reopened":true`, `"searchHits":1` and `"frameCount":1600` in the output. No speech model or microphone is needed.

The example saves a Russian transcript and synthetic PCM, closes the database,
reopens it, searches the transcript and verifies an exact audio range. Native
output is `target/release/libsonatry_data.dylib` on macOS, `.so` on Linux or
`sonatry_data.dll` on Windows. See [ABI.md](ABI.md) and the
[C header](include/sonatry_data.h) for .NET, Node.js and other bindings.

## Storage contract

Rust consumers depend on `DataRepository`, `AudioStore` and `SearchIndex`.
`SqliteRepository` implements these contracts. Another backend can implement the
same traits; no other database provider is included in this release.

- Sessions retain arbitrary host metadata. Tracks retain their own audio format.
- Segment revisions are immutable. Timeline reads and FTS return current text.
- Artifacts have explicit scopes and primary/context references to exact segment
  revisions. Source queries select latest results for each source and processor;
  context-only references do not match a selected source.
- Generic versioned documents hold application data without adding Notes types
  to the storage engine. A batch writes segments, artifacts, documents, search
  indexes and the change feed in one transaction. Revisions use compare-and-swap.
  Explicit migration imports can seed an absent key at its known revision without
  creating fictitious earlier text; normal updates still advance by one.
- Binary PCM is stored in chunks independent of transcript boundaries. Reads can
  span chunks while recording continues, up to the committed frame count.

One active owner is allowed per database. Native handles synchronize close with
in-flight operations. Responses and audio buffers have explicit ownership;
storage calls block and must run away from a UI or JavaScript event loop.

Audio files are flushed before their index is committed. Reopen removes owned
orphan/partial files and reports missing or damaged committed chunks. Transcript
data remains readable when audio is unavailable. Data rejects incompatible database
schemas without modifying them. Use a separate database for each archive.

## Limits and verification

Pages contain at most 500 items, atomic batches at most 500 writes, and a binary
append/read at most 8 MiB. WAV import supports PCM16 integer RIFF/WAVE files;
compressed audio needs a source/decoder adapter before storage. FTS uses SQLite's
Unicode61 tokenizer and FTS5 query syntax; it does not provide Russian stemming.

Tests exercise persistence, revision history, rollback including FTS/change-feed,
scope/source filtering before pagination, context references, audio ranges during
append, idempotent WAV import, recovery, exclusive ownership, rejection of
incompatible schemas and the C ABI's caller-owned buffers. Database and audio files contain
user data; the embedding host controls filesystem access, permissions, retention
and encryption. The library does not log requests or content.
