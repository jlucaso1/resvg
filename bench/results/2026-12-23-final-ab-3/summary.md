# Bench results

Started at 2026-12-23T10:49:35.655730+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit de4a9a1071e8c365eaa05d99d3ac55bd049bac3f, binary 5571872 bytes, stripped 4200104 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 271.937 | 376.536 | 1.3846 | 16292 | 16956 |
| icon-medium.svg | 10.219 | 10.273 | 1.0053 | 11480 | 11480 |
| icon-small.svg | 3.867 | 3.88 | 1.0034 | 11488 | 11484 |
| large-illustration.svg | 385.759 | 558.876 | 1.4488 | 30368 | 31408 |
| strokes.svg | 262.703 | 205.333 | 0.7816 | 14548 | 15436 |
| text-heavy.svg | 38.397 | 45.607 | 1.1878 | 19364 | 19532 |
