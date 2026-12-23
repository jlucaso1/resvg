# Bench results

Started at 2026-12-23T12:53:24.910511+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit 41cc70e860763c068b80b0f0abb289abbbc27558, binary 5591792 bytes, stripped 4200104 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 284.242 | 344.643 | 1.2125 | 16292 | 16964 |
| icon-medium.svg | 11.744 | 11.608 | 0.9884 | 11396 | 11396 |
| icon-small.svg | 4.992 | 4.477 | 0.8968 | 11404 | 11400 |
| large-illustration.svg | 387.449 | 454.23 | 1.1724 | 30304 | 31448 |
| strokes.svg | 262.764 | 184.336 | 0.7015 | 14544 | 15616 |
| text-heavy.svg | 38.33 | 46.817 | 1.2214 | 19364 | 19532 |
