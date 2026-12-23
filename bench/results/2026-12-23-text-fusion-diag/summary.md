# Bench results

Started at 2026-12-23T13:04:48.047329+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit 9a79c953ed938ad2f6e7af35d2f33aa9344969d1, binary 5574160 bytes, stripped 4200104 bytes.
Reps per file. 15. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| glyph-diag.svg | 86.197 | 91.736 | 1.0643 | 24476 | 25512 |
