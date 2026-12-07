# Android named shared memory experiment

Source: crates.io `iceoryx2-pal-posix` **0.10.1**, upstream commit
`d49aebe9f963edf01474925819466d1eee0a1193`, directory `iceoryx2-pal/posix`.
The normalized Cargo manifest is retained for standalone consumption. Licenses
and NOTICE are copied from upstream tag `v0.10.1`.

The Android-only patch replaces ENOSYS stubs for `shm_open` / `shm_unlink` and
fixes enumeration to use an explicit private directory. Files are opened relative
to a checked directory descriptor, with no following of final symlinks. Names
cannot escape the directory; file descriptors close on exec. Normal `mmap` with
`MAP_SHARED` provides cross-process shared pages and mappings survive unlink.
This uses Android file-backed memory, not POSIX `/dev/shm`, ashmem, or memfd.

Set `IOX2_ANDROID_SHM_DIRECTORY` **before starting IPC threads** to an existing
absolute directory owned by the process UID with mode **0700**. All participating
processes must share this directory and UID. In an app, use a dedicated directory
inside `Context.getFilesDir()`; `/data/local/tmp/emidi-shm` is only the adb-shell
test location. The backend does not create directories or guess a global path.
Backing files persist until unlinked and use the filesystem/page cache.

The patch is selected by the viewer workspace and the independent
`tools/iceoryx-tunnel-probe` workspace. The tunnel carrier and Android audio IPC
are enabled only by the viewer's opt-in `experimental-iox-tunnel` feature.
No new e_midi version is required; the app uses published e_midi 0.2.0.
Windows and other platform implementations are unchanged. Existing Android
mutex robust/protocol stubs are outside this patch; owner-death recovery and
cross-app sharing are not claimed to work.

`tests/android_shared_memory_tests.rs` is a self-contained, harness-free test
executable. It launches a child process and covers shared writes, exclusive
creation, enumeration, unlink lifetime, invalid names, symlink rejection,
descriptor inheritance, and rejection of a nonprivate directory. Build for
Android with the NDK, push the executable with adb, and run with the environment
variable above. See `docs/iceoryx-tunnel-experiment.md` for the live test results.

The contribution is on `davehorner/iceoryx2`, branch
`android-named-shared-memory`, based on upstream main. Its regression test also
passed on the physical phone using the current upstream PAL (0.10.999).
