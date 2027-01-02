## 4.6.24

- The mod check now retries a forge response that isn't valid JSON or arrives truncated, which it previously gave up on immediately. A 404 or 403 is no longer retried four times before falling back to the next endpoint.
- Retrying is capped by a time budget, so a forge that is fully down reports "couldn't check" instead of running the job past its timeout.
- A forge that answers with an empty tag list now falls through to the next endpoint instead of ending the lookup.
- Mod list revision 20.
