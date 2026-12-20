| tool | CPU ms per image | wall ms per image | CPU vs safeimg | peak RSS (MB) |
|---|---:|---:|---:|---:|
| safeimg | 443 | 446 | 1.00x | 121 |
| safeimg --exact | 637 | 645 | 1.44x | 207 |
| ImageMagick | 742 | 754 | 1.68x | 254 |
| Pillow | 140 | 140 | 0.32x | n/a (in-process) |
| libvips | 123 | 119 | 0.28x | n/a (in-process) |
