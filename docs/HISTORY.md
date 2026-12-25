# The history file

The code is `src/history/`; the decisions it follows are in [`DESIGN.md`](DESIGN.md). This is format version 1.

## Levels

| Level | A point covers | A file is removed when its newest point is older than | A file spans at most | Written |
|---|---|---|---|---|
| 0 | one sample (10 s) | 7 days | 1 day | every 5 minutes |
| 1 | 1 min | 30 days | 5 days | every hour |
| 2 | 15 min | 365 days | 30 days | every 6 hours |
| 3 | 1 h | never | 90 days | every day |

All four are filled from the samples as they arrive, so a mean is always taken over samples. Each point of levels 1 to 3
keeps the mean, minimum, maximum and the number of samples, which is what keeps a mean of means right across holes, and
the time from its first sample to its last. Its time is that of the first sample, and it never holds a pause: a series
with more than 15 s between two samples (the agent stopped, a figure that could not be read) ends one point and starts
another, so a minute, a quarter or an hour can have several.
Because ageing removes whole files, a level holds up to one file span more than its age.

## The directory

One file, `lock`, locked for as long as an agent runs (a second agent gets an error and runs without history), and the
data files `s<sequence, 10 digits>-l<level>.egh`. A directory the history creates has mode 0700 (one made by systemd
keeps the mode it was given), and the files have 0600.

`open` does not wait for the lock. A restart by systemd starts the new agent once the old one and its plugins are gone,
and a plugin started while the history opens cannot hold a lock that was not yet taken.

A data file is only ever appended to, or removed whole. There are no rewrites and no compaction, so each byte is written
once per level.

A new file of a level is started when the block does not begin after the file's last point, in a later minute, quarter
or hour for levels 1 to 3, or begins more than one point and 5 minutes after it, when the file has spanned its time, when it has reached 1/32 of the limit (between 64 KiB and
512 KiB), or when it is not whole. So **no file has a gap inside**, and its first and last time say what it speaks for.

## Layout

All integers are little-endian. `varint` is LEB128; signed numbers are zig-zag coded first.

File header, 8 bytes: `EGHS`, version (u16), level (u8), 0.

Then records, one after another. Record header, 32 bytes:

| Bytes | Field |
|---|---|
| 0..2 | `RG` |
| 2 | kind: 1 names, 2 points |
| 3 | 0 |
| 4..8 | payload length (u32) |
| 8..16 | time of the first point (i64, Unix seconds) |
| 16..24 | time of the last point |
| 24..28 | CRC-32 of the payload |
| 28..32 | CRC-32 of bytes 0..28 |

**Names** (kind 1): pairs of `varint number, varint length, id text`, the id as the API writes it. A file numbers its
series as they first appear. The record is written twice, so that one damaged byte cannot take a file's names with it.

**Points** (kind 2): `varint rows`, the column of the rows' times, `varint series count`, then per series
`varint number, varint length, body`, so that a reader skips what it was not asked for. A body is `varint points`; a
bitmap of the rows that have one, only if not all do; then the columns: one (the value) at level 0, five (count, mean,
minimum, maximum, seconds from the first sample to the last) above.

**Column**: a tag byte, then the data. Tag 7: every number as an f64. Otherwise the numbers are integers at a scale of
`10^(tag & 7)`, and bit 3 of the tag says how they are packed: clear, as offsets from the smallest one; set, as steps from
the one before (whichever takes fewer bits). That is `varint base`, `width` (u8), and if the width is not 0,
`varint factor` (the greatest common divisor) and the packed bits, least significant first.

### Precision

- **Samples of plugin figures** (level 0) read back bit for bit: the daily sums are made from them.
- Every other column is rounded: to 0.001 when its largest number is below 100 000 (error at most 0.0005), else to
  integers (error at most 0.5). Integers are exact either way. This applies to a figure once it is written; what is
  still in memory is unrounded.

For the largest figures of a machine that means:

| Figure | At level 0 | At levels 1 to 3 |
|---|---|---|
| Memory, swap and disk used or available, in bytes | **Exact to the byte** (whole numbers, up to 9 PB) | Minimum and maximum exact; the mean within a byte, or a few bytes once an hour of them adds up to more than 9 PB (a volume of some 25 TB) |
| Network and disk rates, in bytes per second | **Not exact**, and they are quotients to begin with: within 0.5 B/s if any sample of the 5-minute block reached 100 000 B/s, else within 0.0005 B/s | The same, with the block of that level |

## Power cuts and damage

Every append ends with `fdatasync`, and a new file is followed by `fsync` of the directory. Level 0 is written before
the other levels.

- A cut at any byte leaves the records before it whole. **At most the block being written is lost**, plus the samples
  not yet written: 5 minutes.
- A torn or damaged record fails its CRC and is stepped over; reading goes on at the next record header. A damaged byte
  costs at most one record. A damaged file header costs that file.
- Nothing is repaired or truncated. A file that is not whole is no longer appended to.
- At open, the points of levels 1 to 3 that were not written yet are rebuilt from level 0. They are never more than a day
  old, and level 0 holds seven.

## The clock

Only a sample with `clock_synchronised == true` is recorded. Others are kept in memory for up to one hour, shown where
nothing recorded exists, and forgotten at the first synchronised sample.

- A sample **not after the newest one, by 5 minutes or less** (a duplicate, a small step back) is not recorded, and
  `append` returns an error.
- **Further back** means the clock was wrong and was set right. What waits is written, and recording goes on from the new
  time in new files. Where old and new files cover the same time, **the one written later wins**, for levels 1 to 3
  by whole minutes, quarters and hours; nothing is counted twice and nothing is deleted. A clock that was wrong for a
  while hides only the time it covered.
- A jump **forward** needs no rule: it is a gap.
- Ageing follows the time of the newest sample written. A clock that is synchronised but far in the future therefore ages
  the finer levels out early. Level 3, which holds everything, is never aged.

## The limit

The limit is on the total size of every file in the directory, and no write goes over it. To make room, the file whose
newest data is the oldest is removed; at the same age, the finer level first. A lower limit takes effect at the next
open. Removal is by whole files, so up to one file (512 KiB) more than needed can go.

Because the oldest data goes first whatever its level, a limit that is small for what is recorded ends all levels at
about the same age: the long, coarse history goes before the recent detail. With the figures below that starts under
some 60 MB.

Files that are not named like the history's count towards the limit and are never touched. If they alone fill it, the
write fails with an error.

A **full disk** is an error from `append`, reported at most once every 5 minutes. The file is left as it was. Meanwhile up
to one hour of samples waits in memory (older ones are dropped), and the next success writes them.

## Versions

The first 8 bytes and the file names stay as they are in every later version. A file with a higher version is **never
read, appended to or changed** by this one: it starts its own files. It counts towards the limit, and its age is its
modification time.

**It is removed, whole, when it is the oldest thing there**, under the same rule as any file. That includes the case in
which only it can free space, or it alone is larger than the limit: the limit is what the owner asked for, and oldest
data goes first whoever wrote it. It is not aged out by level, since only the version that wrote it knows what it holds.

A later version must keep reading version 1: `src/history/tests/version1.hex` is a version 1 file, and a test reads it.

## Queries

**A step of an answer is filled when something was recorded in it, and is `null` when nothing was.** So there is nothing
before the agent first ran, and nothing where it was stopped.

A query takes the coarsest level whose points are no longer than the step. Where that level has nothing left, through
age or the limit, a coarser one stands in. Standing in cannot make up data: a point fills only the steps from its first
sample to its last, and there is no pause inside it. Nothing has to be guessed about why the finer level is empty: a
level that never had data for a time has none at any coarser level either.

- A coarser level that stands in shows the figures of its point in each step of that stretch: less detail, not more data.
- A step that does not start on a mark of the level read (a `from` or `step` that is no multiple of its point) can share
  a point with its neighbour. Both then show that point's figures, so a minimum or a maximum can come from up to one
  point away. The four periods of the page always start on the marks.
- Points not yet written, and the one still being added up, are included.

## Measured

On 2026-12-25, on an x86-64 PC (Linux, btrfs on an encrypted disk, release build with `opt-level = "z"`), with four
other builds sharing the machine. **Not measured on the phone.** Run it again with:

```sh
cargo test --release --lib -- --ignored --nocapture simulated_year
```

The year has 150 series: 40 sensors, 9 usage ratios with every sample different, 8 core frequencies, rates, disk bytes
and 74 plugin figures.

A plugin's boolean is a series of 0 and 1. A day of one, in all four levels together, measured the same day: 2.4 KB
when it never changes, 3.1 KB when it changes every 10 minutes, 3.9 KB when it changes at every sample.

| Level | Bytes on disk after a year | Files | What it holds then |
|---|---|---|---|
| 0 | 16.3 MB | 31 | 7 to 8 days: about 2 MB a day |
| 1 | 17.5 MB | 34 | 30 to 35 days |
| 2 | 16.2 MB | 31 | the year |
| 3 | 3.9 MB | 8 | the year, and 3.9 MB more every later year |
| all | **53.9 MB** | 104 | |

So the first year takes about a quarter of the 200 MB first estimated, and at 1 GB the limit is not reached for
centuries. About 2.6 MB of file data is written a day, in some 317 appends of one file each; what the file system adds
to that was not measured.

| Time | Median | 99% | Worst |
|---|---|---|---|
| A sample that is only kept | 0.095 ms | 0.44 ms | 12 ms |
| A sample that writes a block | 8 ms | 49 ms | 9 s (the slowest of 105 000, disk shared with other builds) |
| Open, with the year on disk | 168 ms | | |
| `query`, 16 series: 15 min, 1 h, 24 h, 7 d | 1.0, 0.9, 1.2, 1.7 ms | | |
| `query`, 16 series: 30 days in 500 points | 5.5 ms | | |
| `query`, 16 series: 7 days in 10 000 points | 62 ms | | 70 ms |
| `query`, 16 series: the whole year in 10 000 points | 277 ms | | 279 ms |
| `raw`, one series, one day | 11 ms | | |

The year was run before the points of levels 1 to 3 kept the seconds from their first to their last sample. A run of
10 days with and without them, side by side, gave level 0 unchanged, levels 1 to 3 larger by 2 to 5% (so about 55 MB
after a year) and the longest queries up to 12% slower.

The queries ran with the files in the page cache.

Memory with 150 series: the points waiting to be written were 5 178 (about 0.2 MB) when measured, and are never more
than about 20 000 (under 1 MB); the index is one small entry per file. The resident set grew by 152 KiB at open.
While the disk is full, the samples that wait can take about 2 MB. A query allocates what it answers with, up to about
14 MB for 16 series of 10 000 points, and gives it back. The API takes at most 1 000 points since then, a tenth of
that, and at most about 1 MB of answer.

## Threads

The agent has one thread for itself and one for file work, made at start and kept: with the service's `TasksMax` used up
by plugins no other could be made. History questions are answered one at a time.

| Work | Where | Why |
|---|---|---|
| A sample that is only kept (29 of 30) | on the thread | about 0.1 ms |
| Writing a block | `spawn_blocking` | `fdatasync` takes milliseconds, at worst seconds |
| `query` and `raw` | `spawn_blocking` | they read files: milliseconds, hundreds at worst |
| `open` | on the thread | once, before the server answers |

## Known limits

- If the agent restarts within an hour after the clock was set back, the coarser points of the time that now exists twice
  can keep the older figures. Level 0 has the newer ones.
- A clock set back while the disk is full loses the samples that were waiting.
- Reading a level reads its files whole, one at a time (at most about 512 KiB each).
