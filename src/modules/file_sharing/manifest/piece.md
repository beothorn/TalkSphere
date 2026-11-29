# Pieces

`PieceSize.new(bytes)` accepts powers of two from 16384 to 4194304. `count(size)` is 0 for an empty file, otherwise
`1 + (size - 1) div P`, Invalid above 2^32-1. `bounds(size, index)` returns the piece's offset and length (only the last may
be shorter), Invalid for an index not below the count.
