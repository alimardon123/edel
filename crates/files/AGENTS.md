# Our own files app (`edel-files`)

A files app of ours (roadmap M10.29), a small app on CPUI as the Task Manager and the terminal are (ADR-004's small apps decision), in the look they share (`crates/look`), with the compositor's title bar. Edition 2024, `rust-version = "1.89"`, GPL-3.0-or-later, `publish = false`. It is built and tested with the workspace, and is the add-on `files-app` ("New Files", `features/files-app.toml`): Files is Nemo until ours is as safe with people's files, and the switch waits for Alimardon's word.

## People's files come first

- Only `disk.rs`, `jobs.rs` and `trash.rs` change a person's files; `pack.rs` has an archive tool write into a hidden folder of its own, and `jobs.rs` puts the result in its place; `details.rs` changes only who may read and write a file. The window only starts jobs.
- Nothing at a name is ever overwritten, but for a picture by itself turned (`disk::rewrite`), whole and only while it still is what was read. A copy has its name only once it is whole. What was moved is deleted only once its copy is on the disk and still is what was copied. A change of these three rules needs a test that fails without it.
- What a job did it writes down as a `Change`, and Undo and Do again are the same steps backwards. What cannot be undone, deleting for good and replacing where there is no Trash, happens only after a question that says so.
- Test on throwaway folders only, never on a folder of whoever runs the test. `EDEL_TEST_DISKS=/one:/two` plays the job tests between two disks or servers; run them on ext4, vfat, exfat, ntfs3 and a server after a change of `disk.rs`. `ci/power-cut.py` cuts the power at 200 moments of them; what it must never find is at its top.
- A password goes to a program's input or into the keyring, never into its arguments, a file or the log.
- Another app may only ask to show something (`service.rs`): it never makes ours unpack, connect or change anything.

## What belongs here

- Every toolkit call is in `src/ui/`. Every word a person reads goes through `edel::i18n`, and `po/files.pot` is written afresh with `EDEL_WRITE_DOCS=1 cargo test -p edel i18n` in the same commit.
- Colours, corners and icons come from `crates/look` only, and light has exactly the shapes of dark.
- Nothing runs while nothing happens: no polling, no service that stays. A copy goes on when its window closes, and then the program ends.
- GVfs speaks to servers, udisks2 to disks and libarchive to archives, `qpdf` joins PDFs; we write none of these ourselves. Where one is missing, what needs it is not offered or says so.
- Nemo is GPL-2.0-only: its behaviour is learned, its code is never read across. The rules of `disk.rs` and many of its test cases follow Strata's `strata-fs` (MIT, credited there).

## Checks

- `cargo test -p edel-files` needs no display; `zip` and `bsdtar` for the archive tests and `qpdf` for joining, which are skipped without them.
- `src/ui/pictures.rs` says how to draw pictures of the window while designing it.

## Layout

What each module holds is in [LAYOUT.md](LAYOUT.md), one bullet per module. Keep it true in the same PR.
