# Piece store (Linux)

`Pieces.open(directory, limits)` keeps, per share, the verified manifest and one file per verified piece, and serves the
requester contract's manifests. `begin(manifest)` keeps a manifest within the limits; `record(share, range, data)` stores
every matching piece and reports Invalid when any piece or the total length is wrong (matching pieces stay); `has`, `piece`
(verified again when read; Storage when damaged) and `missing` inspect it; `assemble(share, file, write)` passes a complete
file in order and succeeds only when its whole-file hash matches; `remove(share)` deletes it. Pieces are never shared
between shares.
