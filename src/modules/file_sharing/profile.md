# Public File Sharing profile

Finite local limits; they are not protocol maxima.

| Limit | Value |
|---|---|
| File Sharing value budget | 4259840 bytes (4 MiB plus 64 KiB for fields) |
| Piece size of shares built here | 16384 bytes |
| Largest piece data per download | 4194304 bytes (256 pieces of 16 KiB, or one piece of the largest size) |
| Largest manifest | 4194304 bytes |
| Files per share | 16384 |
| Records per catalog page | 64 |

Every valid piece size (16 KiB to 4 MiB) can be downloaded. A download range is never split inside a piece; the
downloader asks for as many consecutive pieces as the offering's bound and its spending bound allow.
