# Native Data API 1

The shared library exports the declarations in `include/sonatry_data.h`.
`sonatry_data_call` accepts a null-terminated UTF-8 JSON object and returns an
allocated null-terminated UTF-8 JSON response. Release it with
`sonatry_data_free`, including error responses. Native buffers passed to audio
functions remain caller-owned. Calls may block for storage IO; language bindings
must run them away from the UI/JavaScript event loop.

Responses are `{ "ok": true, "data": ... }` or
`{ "ok": false, "error": { "code": "...", "message": "..." } }`.
All names below are JSON names. Every operation except `store.open` includes
`storeId`. Request JSON is limited to 8 MiB; payloads/text are limited to 1 MiB
each, and pages to 500 items. IDs for sessions, segments and artifacts use
lowercase hyphenated UUID strings.
Generic document IDs and track IDs are strings. Times in segments are signed
64-bit microseconds relative to the session, bounded to 0–9007199254740991 for
exact .NET/JavaScript representation. Audio ranges use whole PCM frames.
Store handles remain within JavaScript's safe integer range (1–9007199254740991).
Positive revisions, artifact versions and payload schema versions are bounded by
2147483647 for all language bindings. CAS expected revision 0 means an absent key.
Audio frame/byte counts are also bounded to exact JavaScript integers.

## Stores and sessions

| Operation | Input in addition to `op` | Response `data` |
| --- | --- | --- |
| `store.open` | `path`, optional `audioDirectory` | `{storeId,schemaVersion:1,version,recovery}` |
| `store.info` | `storeId` | schema/version/capabilities/recovery |
| `store.close` | `storeId` | `null` |
| `session.put` | `session`, optional/null `expectedRevision` | saved Session |
| `session.get` | `sessionId` | Session |
| `session.list` | optional `offset:0`, `limit:100` | Page of Session |
| `session.delete` | `sessionId` | `null` |
| `track.put` | `track` | saved Track |
| `track.list` | `sessionId` | Track array |

Session: `{id,title,state,createdAt,finishedAt,metadata,revision}`. `state` defaults
to `created`; `createdAt` is generated when omitted. `metadata` is arbitrary JSON
and can hold the host's complete session snapshot. A null `expectedRevision`
allows an owner-controlled upsert; a number enforces CAS (`0` creates). Identical
repeated session content is idempotent. A store has one active owner; another
open of the same database returns `store_in_use`. Opening an incompatible database
returns `incompatible_schema` and leaves its schema unchanged.
Timestamps use RFC3339 and are normalized to UTC before persistence. UTC calendar
years must be 0001–9999, matching .NET DateTimeOffset.

Track: `{sessionId,id,label,sampleRate,channels,metadata}`. The audio format is
PCM16 little-endian interleaved; sampleRate is 1–384000 and channels 1–8. Metadata
can retain the host's original track input. The format cannot change after audio
has been appended.

## Atomic writes and reads

`batch.commit` accepts arrays `segments`, `artifacts` and `documents`; omitted
arrays are empty. The entire batch, source links, FTS and change feed commit in
one transaction. A rejected revision/source rolls all changes back.

- Segment write: `{segment,expectedRevision}`. Segment is
  `{segmentId,sessionId,trackId,startUs,endUs,text,language,revision,isFinal,speakerId}`.
  The next revision is expectedRevision + 1. Original revisions remain readable.
- Artifact write: `{artifact,expectedVersion}`. Null/omitted expectedVersion is an
  append with immutable ID. A number compares the latest version of the same
  session/scope/kind, and the new version is expectedVersion + 1.
- Document write: `{document,expectedRevision}`. Document is
  `{id,kind,sessionId,scopeId,revision,payload}`. `sessionId` may be null. Its key is
  scopeId/kind/id, and the next revision is expectedRevision + 1.

Artifact is the portable DerivedArtifact envelope:
`{id,sessionId,scopeId,kind,version,sourceHash,sources,provider,createdAt,content,needsReview,processorId,processorVersion,configurationHash,payloadSchemaVersion}`.
Provider/content are arbitrary JSON. Optional metadata fields default to empty
strings; payloadSchemaVersion defaults to 1. Sources are
`{segmentId,revision,role}`, where role defaults to `primary` and can be `context`.
Each exact source must exist in the artifact's session. An artifact can reference
multiple segments and historical revisions.

| Operation | Input | Response `data` |
| --- | --- | --- |
| `batch.commit` | write arrays | `null` |
| `import.commit` | write arrays, expectedRevision 0 for segments/documents | `null`; seeds absent keys at their actual positive revision |
| `segment.get` | `sessionId`, `segmentId`, optional `revision` | Segment; omitted revision reads current |
| `segment.list` | `sessionId`, optional `trackId`,`startUs`,`endUs`,`offset`,`limit` | Page of current Segment ordered by time/track/ID |
| `artifact.latest` | `sessionId`,`scopeId`,`kind` | Artifact or null |
| `artifact.list` | `scopeId`, optional `sessionId`,`kind`,`sources`,`offset`,`limit` | Page of Artifact |
| `artifact.delete-session` | `sessionId` | `null`; original transcript and documents stay |
| `document.get` | `scopeId`,`kind`,`id` | Document |
| `document.list` | `scopeId`, optional `kind`,`sessionId`,`offset`,`limit` | Page of Document |
| `document.delete-session` | `sessionId`,`scopeId`, optional `kind` | `null`; clears scoped documents only |
| `changes.list` | optional `after:0`,`limit:100` | Change array |
| `search.query` | `query`, optional `sessionId`,`offset`,`limit` | Page of SearchHit |

Page: `{items,nextOffset}`; nextOffset is null on the final page. Scope/session
and exact source filtering happens before pagination. Source queries match only
primary links, never context-only links. With a source filter, the latest artifact
for each exact source/kind/processor is selected before pagination. Without a
source filter, artifact history is returned. Current segment text is indexed with
SQLite FTS5 Unicode61; query uses FTS5 syntax. SearchHit is
`{segment,snippet,rank}`; snippet is plain text, without generated HTML. A Change
is `{sequence,kind,sessionId,payload}` and is visible only after commit.

`import.commit` is an explicit migration operation. It permits an initial segment
or document revision greater than 1, requires an absent key and expectedRevision
0, and preserves its exact revision. It does not invent missing historical text.
All source references must still resolve to an exact stored revision in the same
session; missing history fails the transaction. Normal `batch.commit` still
requires revisions to advance by exactly one.

## Audio

| Operation | Input | Response `data` |
| --- | --- | --- |
| `audio.import` | `sessionId`,`trackId`,`path` | AudioInfo; imports RIFF/WAVE PCM16 |
| `audio.info` | `sessionId`,`trackId` | AudioInfo |
| `audio.list` | `sessionId` | AudioInfo array |

AudioInfo: `{sessionId,trackId,sampleRate,channels,frameCount,byteLength,format}`.
The format value is `pcm_s16le`. Audio is stored in immutable chunks independently
of ASR segment boundaries. `audio.import` reads a trusted local file path; remote
hosts must enforce their managed-import/file-access policy before calling it.

`sonatry_data_audio_append(requestJson,pcm,byteLength)` takes
`{storeId,sessionId,trackId,expectedFrames?}` and returns AudioInfo. Bytes must
contain complete interleaved frames and fit 8 MiB. Supplying expectedFrames gives
CAS and idempotence for an identical repeated chunk at that position.

`sonatry_data_audio_read(requestJson,output,capacity)` takes
`{storeId,sessionId,trackId,startFrame,frameCount}`. The caller allocates at least
frameCount * channels * 2 bytes, at most 8 MiB. Response data is
`{sampleRate,channels,startFrame,frameCount,byteLength}`, and output contains the
PCM bytes. Insufficient capacity returns `buffer_too_small`; requesting a range
beyond committed audio returns `range_unavailable`.

Chunks are flushed before their index is committed, so an active recording can
be read up to its published frame count. On open, owned orphan chunks/partial
files are removed; missing/damaged committed audio is reported in recovery and
fails its read without discarding transcript data.

Common errors include `invalid_input`, `not_found`, `revision_conflict`,
`incompatible_schema`, `store_in_use`, `store_closed`, `audio_corrupt`,
`range_unavailable`, `buffer_too_small`, `storage_error` and `audio_io_error`.
No request values, transcript content or credentials are logged by the library.
