# Local iceoryx2-pal-posix 0.10.1 patches

- Android named shared memory in a UID-owned private directory: upstream draft
  https://github.com/eclipse-iceoryx/iceoryx2/pull/2320. See
  `ANDROID_SHARED_MEMORY.md` for scope and regression execution.
- Windows security descriptor ownership: `from_mode_to_security_attributes`
  now returns an owning wrapper that releases the LocalAlloc descriptor after
  the consuming file/security call. `from_security_attributes_to_mode` releases
  its converted SDDL string after parsing. A related owner-SID helper retains
  its string until copying completes, rather than reading it after LocalFree.
  No permissions or ACL parsing rules are changed. The Windows patch is local
  to the experimental viewer branch; it is not included in the Android PR.

The isolated `discovery-profile` executable reproduces service-enumeration
growth independently of audio, graphics and networking. With the Windows fix,
80,000 scans plateau near 2 MiB private commit versus roughly 81 MiB before.
The `win32_security_attributes_tests` suite includes a warmed 30,000-conversion
private-memory regression and the existing permission round-trip checks.
