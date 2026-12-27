## 4.6.12

- The window no longer ships the accessibility bridge, which pulled in a D-Bus library with a known denial-of-service advisory (RUSTSEC-2026-0724). Screen readers are no longer supported on any platform until the upstream bridge moves to a patched D-Bus library.
