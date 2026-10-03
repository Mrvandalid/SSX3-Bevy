# SSX 3 → Bevy: agent instructions

The plan is [PLAN.md](PLAN.md); read the section you need, not the whole file. Scope and rules for unattended runs are in PLAN.md §8.

## Be mindful of token usage

Every agent on this project, including subagents, keeps token use down. The data here is huge (a 3.3 GB ISO, a 3.9 MB executable), and one careless call can fill the context.

- **Ghidra:** always pass `limit`/`offset` on list calls and start small (`limit` 50 or less). Search by name or follow xrefs to the one function you need; never list or decompile in bulk. Decompile one function at a time, and only when hex work and community docs have run out (PLAN.md §5).
- **Binary data:** never dump whole files. Read headers and the byte ranges you are investigating (a few hundred bytes), and print summaries (counts, offsets, value ranges) instead of raw data.
- **Program output:** cap it. Pipe long listings through `head`/`Select-Object -First`, write big results to a file and read only the part you need, and keep test and cargo output to failures.
- **Files:** read by line range when you know where to look; search before reading.
- **Subagents:** only when a task is clearly separable. Each one starts cold and re-reads context, so give it a precise brief and ask for a short result.
- **Reports:** findings go into `docs/`, and chat replies stay short.
