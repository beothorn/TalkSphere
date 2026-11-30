# Manifest building (Linux)

`build(path, pieceSize, limits)` builds a manifest from one file or a directory tree and returns it with the opened tree.
The root must not be a symbolic link. Directories and files are reached without following links; links and special files are
skipped; empty directories are not represented. It fails with Invalid for a name that is not a canonical component, a tree
with no regular file, nesting deeper than 32, or a file that changes while read; Limit for more files or a larger manifest than
allowed; Storage when something cannot be read. `tree.open(path)` reopens a listed file the same safe way.

`buildVersion(path, pieceSize, limits, version)` builds version 1 (as `build`) or version 2, which records each file's
piece root and returns the piece hashes beside the manifest (`pieceHashes`, in manifest order) for the host's piece
trees. Either way the result carries each file's `Stamp` (device, inode, size, modification and change times) from
while it was hashed (`stamps`, in manifest order), so a host serving the files in place can tell they are unchanged.
`Stamp.of(file)` reads one.
