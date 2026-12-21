# Spike: ext4 or btrfs for the data partition

**Date:** 2026-12-19 (roadmap M8.80, ADR-013)
**Asked by:** Alimardon, on 2026-12-19: a home folder "risk-free and easy to use for new users", so that "personal things ... can be safe".

## Verdict

**btrfs found the damage, ext4 did not, and btrfs was as fast or faster in daily work. One time missed the 10 percent mark: filling the disk to its very last byte took 24 percent longer, and btrfs leaves about 8 percent less room on a 4 GiB disk.** By M8.80's own rule that miss went to Alimardon with these numbers. The recommendation was btrfs by default; Alimardon chose (2026-12-19) to keep ext4 as the default for now and to offer btrfs as a switch at install, Protect your files (M8.81, ADR-013).

## How it was measured

`ci/data-fs.sh` in the workflow "Data filesystem" ([run 50512182541](https://github.com/alimardon123/edel/actions/runs/50512182541)): a privileged container of the Alpine image the base feature names, on the GitHub runner's kernel (7.0, Azure build), each filesystem on a 4 GiB loop disk under LUKS2 as an encrypted install has it, with btrfs-progs 7.3 and e2fsprogs 1.47.4. Each number is the median of three runs, caches dropped before every read. The small files are 20,000 random files of 1 to 16 KiB in 200 folders; the large one is 1 GiB of random bytes, so compression could flatter neither. The real image's boot, idle memory and frame times are M8.81's checks.

## Results

| Measure | ext4 | btrfs | btrfs against ext4 |
|---|---|---|---|
| Make the filesystem | 60 ms | 30 to 330 ms | once per install |
| Mount | 10 to 20 ms | 0 to 10 ms | same |
| Write 20,000 small files | 7,100 ms | 7,210 ms | 1.5 percent slower |
| Read them back | 4,190 ms | 1,710 ms | 2.4 times faster |
| Write 1 GiB | 5,150 ms | 5,310 ms | 3.1 percent slower |
| Read 1 GiB | 2,520 ms | 2,340 ms | 7 percent faster |
| Fill the disk to the last byte | 9,930 ms | about 12,300 ms | **24 percent slower** |
| Room used when full, 4 GiB disk | 3,918 MiB | 3,596 MiB | 8 percent less room |
| Write after filling and emptying | works | works | same |
| Read-only snapshot of the homes | | 20 ms | |
| Incremental send of 100 changed files | | 40 ms, 164 KiB | |
| Delete two snapshots and wait for the space | | 13 s | in the background |
| One byte flipped under a 1 MiB file | **wrong bytes, no error** | **I/O error** | the point of ADR-013 |
| Scrub after the flip | | 1 checksum error found | |

The less room comes from btrfs keeping its metadata twice and a reserve for itself; on larger disks the reserve, capped by btrfs, weighs less (as far as I know, not measured here). Deleting a snapshot frees its space in the background, which is why ADR-013's space rule waits for it before a new snapshot.

## Principles check

- **Reliable:** decided it: only btrfs told the reader that the file was damaged.
- **Instant:** reading is faster on btrfs, writing within 3.1 percent; the fill is the one miss, and it happens only on a full disk.
- **Efficient:** btrfs costs 8 percent of a small disk's room, traded for checksums and history.
- **Traded off:** room and the speed of the last few percent of a disk, for knowing when files are damaged.
