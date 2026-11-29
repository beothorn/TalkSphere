# Public File Sharing profile

Finite local limits; they are not protocol maxima.

| Limit | Value |
|---|---|
| Services value budget | 65536 bytes |
| Piece size of shares built here | 16384 bytes |
| Largest piece data per download | 16384 bytes (one piece) |
| Largest manifest | 32768 bytes (about 1000 pieces, 16 MiB) |
| Files per share | 256 |
| Records per catalog page | 64 |

A piece is indivisible, so a share built with pieces larger than the download bound cannot be downloaded by this node. Such a
request is refused as a whole; nothing partial is returned.
