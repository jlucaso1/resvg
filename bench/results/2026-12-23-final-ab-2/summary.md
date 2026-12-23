# Bench results

Started at 2026-12-23T10:46:26.114711+00:00.
Machine. aarch64 CPU part 0xd0c, 2 CPUs, aarch64, Python 3.12.3.
Upstream commit d08bae066591076d8a77abf5b834ad19b91ea9c2, binary 5261768 bytes, stripped 3937992 bytes.
Fork commit de4a9a1071e8c365eaa05d99d3ac55bd049bac3f, binary 5571872 bytes, stripped 4200104 bytes.
Reps per file. 7. Warmup runs excluded. Order alternates per rep.

| file | upstream median ms | fork median ms | fork/upstream | upstream RSS KiB | fork RSS KiB |
|---|---|---|---|---|---|
| gradient-filter.svg | 460.662 | 753.159 | 1.6349 | 16292 | 16964 |
| icon-medium.svg | 14.064 | 13.428 | 0.9548 | 11544 | 11544 |
| icon-small.svg | 5.121 | 4.951 | 0.9668 | 11552 | 11548 |
| large-illustration.svg | 586.659 | 822.214 | 1.4015 | 30376 | 31408 |
| strokes.svg | 409.936 | 357.97 | 0.8732 | 14444 | 15436 |
| text-heavy.svg | 70.633 | 71.671 | 1.0147 | 19364 | 19532 |
