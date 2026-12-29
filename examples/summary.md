## jsonl-grep-kit summary

**244 records** from 1 file(s) · 0 bad line(s) · **14 errors (5.7%)**

| Metric | Value |
|---|---|
| Time range | `2026-12-28T09:12:01.120Z` → `2026-12-29T04:40:21.605Z` |
| Latency (ms) | mean 1,604 · p50 773 · p95 6,741 · max 30,077 (244 measured) |
| Errors | 14 (5.7%) · 11 distinct messages |
| Tokens | 91,600 total · 77,013 prompt · 14,587 completion · 1,502 / record |

### Tools (top 5 of 6 by calls)

| Tool | Calls | Errors | Err% | Mean ms | p50 ms | p95 ms | Max ms | Tokens |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| planner | 77 | 4 | 5.2% | 1,065 | 1,093 | 2,186 | 2,760 | 91,600 |
| search | 46 | 1 | 2.2% | 1,176 | 1,004 | 1,685 | 9,120 | 0 |
| database | 35 | 3 | 8.6% | 608 | 319 | 621 | 10,004 | 0 |
| browser | 30 | 4 | 13.3% | 7,129 | 5,198 | 29,405 | 30,077 | 0 |
| python | 30 | 1 | 3.3% | 639 | 562 | 1,300 | 1,296 | 0 |

### Status

| Status | Count |
|---|---:|
| ok | 164 |
| info | 60 |
| error | 13 |
| warn | 6 |
| failed | 1 |

### Slowest steps (top 5)

| # | ms | tool | timestamp | status | detail |
|--:|---:|---|---|---|---|
| 1 | 30,077 | browser | 2026-12-28T12:36:28.704Z | error | TimeoutError: navigation timeout after 30000ms |
| 2 | 30,012 | browser | 2026-12-28T15:56:04.204Z | error | TimeoutError: navigation timeout after 30000ms |
| 3 | 18,400 | browser | 2026-12-28T11:08:51.168Z | ok | rendered 14 pages for docs crawl (JS hydration) |
| 4 | 10,004 | database | 2026-12-28T16:49:37.143Z | error | connection reset by peer |
| 5 | 10,000 | browser | 2026-12-28T14:04:06.241Z | error | TimeoutError: navigation timeout after 10000ms (low budget) |

### Top error messages (top 5 of 11)

| Count | Message |
|---:|---|
| 2 | RateLimitError: 429 Too Many Requests; retry after 18s |
| 2 | TimeoutError: navigation timeout after 30000ms |
| 2 | connection reset by peer |
| 1 | ContextLengthError: prompt is 412k tokens; limit is 200k |
| 1 | PermissionError: path outside allowed roots: /root/.ssh/id_rsa |
