# Fidelity summary (CLI)

Binary commit d08bae066591076d8a77abf5b834ad19b91ea9c2. Total 1850, pass 1845, fail 5.

| category | pass | fail | mean of mean abs diff | max diff |
|---|---|---|---|---|
| filters | 419 | 0 | 0.008726 | 1 |
| masking | 112 | 0 | 0.000192 | 1 |
| paint-servers | 172 | 0 | 0.001197 | 1 |
| painting | 326 | 0 | 0.005302 | 1 |
| shapes | 133 | 0 | 0.000461 | 1 |
| structure | 267 | 5 | 0.098677 | 255 |
| text | 416 | 0 | 6.9e-05 | 1 |

## Worst by mean abs diff

- tests/structure/style/universal-selector mean 26.265289 max 255 diff pct 27.4311
- tests/filters/feComposite/operator=arithmetic-on-sRGB mean 0.48165 max 1 diff pct 0.0
- tests/filters/feComposite/operator=arithmetic-with-opacity-on-sRGB mean 0.37285 max 1 diff pct 0.0
- tests/filters/filter-functions/hue-rotate-function-0.25turn mean 0.32 max 1 diff pct 0.0
- tests/filters/filter-functions/hue-rotate-function-45rad mean 0.32 max 1 diff pct 0.0
- tests/filters/filter-functions/hue-rotate-function-999deg mean 0.32 max 1 diff pct 0.0
- tests/painting/fill/hsl-999-100percent-25percent mean 0.32 max 1 diff pct 0.0
- tests/painting/fill/rgba-0percent-50percent-0percent-0.5 mean 0.32 max 1 diff pct 0.0
- tests/filters/feGaussianBlur/huge-stdDeviation mean 0.23205 max 1 diff pct 0.0
- tests/filters/feComponentTransfer/type=table-and-tableValues=1-0-1 mean 0.16165 max 1 diff pct 0.0
- tests/filters/feComposite/operator=arithmetic mean 0.16165 max 1 diff pct 0.0
- tests/filters/feGaussianBlur/empty-stdDeviation mean 0.16165 max 1 diff pct 0.0
- tests/filters/feGaussianBlur/negative-stdDeviation mean 0.16165 max 1 diff pct 0.0
- tests/filters/feGaussianBlur/no-stdDeviation mean 0.16165 max 1 diff pct 0.0
- tests/filters/feGaussianBlur/stdDeviation-with-multiple-values mean 0.16165 max 1 diff pct 0.0
