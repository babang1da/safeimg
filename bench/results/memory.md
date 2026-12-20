| input | command | exit | wall (s) | peak RSS (MB) |
|---|---|---:|---:|---:|
| 40 MP baseline JPEG 4:2:0 | convert, no resize | 0 | 5.94 | 715 |
| 40 MP baseline JPEG 4:2:0 | convert, --max-side 1024 | 0 | 2.38 | 147 |
| 40 MP baseline JPEG 4:2:0 | check | 0 | 2.04 | 278 |
| 40 MP progressive JPEG 4:4:4 | convert, no resize | 0 | 9.07 | 628 |
| 40 MP progressive JPEG 4:4:4 | convert, --max-side 1024 | 0 | 5.73 | 286 |
| 40 MP progressive JPEG 4:4:4 | check | 0 | 5.62 | 322 |
| 40 MP PNG RGB | convert, no resize | 0 | 4.25 | 609 |
| 40 MP PNG RGB | convert, --max-side 1024 | 0 | 1.67 | 304 |
| 40 MP PNG RGB | check | 0 | 1.04 | 304 |
| 40 MP PNG RGBA | convert, no resize | 0 | 5.08 | 595 |
| 40 MP PNG RGBA | convert, --max-side 1024 | 0 | 2.24 | 360 |
| 40 MP PNG RGBA | check | 0 | 1.35 | 347 |
| bomb_30kx30k.png (refused) | convert | 1 | 0.00 | 29 |
| bomb_100kx100k.png (refused) | convert | 1 | 0.00 | 29 |
| bomb_65535.jpg (refused) | convert | 1 | 0.00 | 29 |
| zlib_bomb.png (refused) | convert | 1 | 0.00 | 29 |
