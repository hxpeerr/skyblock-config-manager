## 4.6.13

- The mod check no longer gives up when a mod's git host is having a bad day. If `git clone` fails, it retries with a short pause and then downloads the source as an archive over plain HTTPS, which keeps working when the git endpoint returns 503 or 504. Noba on Codeberg is checked again during those outages.
- No changes to the app or the mod list.
