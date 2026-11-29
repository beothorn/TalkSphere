# Manifest building (Linux)

`build(path, pieceSize, limits)` builds a manifest from one file or a directory tree and returns it with the opened tree.
The root must not be a symbolic link. Directories and files are reached without following links; links and special files are
skipped; empty directories are not represented. It fails with Invalid for a name that is not a canonical component, a tree
with no regular file, nesting deeper than 32, or a file that changes while read; Limit for more files or a larger manifest than
allowed; Storage when something cannot be read. `tree.open(path)` reopens a listed file the same safe way.
