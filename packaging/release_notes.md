## 4.6.14

- The mod check retries a forge API call that times out or drops the connection instead of failing the whole mod, and it falls back to `/git/refs/tags` and then `/releases` when a forge's `/tags` endpoint is unavailable. Codeberg's tag list no longer takes Noba out of the check.
- No changes to the app or the mod list.
