# Bench results

Started at 2026-12-23T04:59:47.574629+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit feb931ab, binary 5424992 bytes, stripped 4069032 bytes.
Fork commit wave3-wip, binary 5432040 bytes, stripped 4069032 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 963.545 | 720.442 | 0.7477 | 109604 | 33740 |
