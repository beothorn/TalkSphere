# Extraction (Linux)

`extract(store, share, destination)` writes a complete share beneath an existing directory. Names containing a colon, ending
with a dot or space, or equal to a reserved device name (with or without extension) are refused before anything is written
(`hazardous(name)`). Directories are entered without following links or crossing mounts; each file is written to a new
temporary file, verified against its hash and renamed without replacing. An existing name, including one the destination
treats as equal, is a Conflict. Files are not executable and nothing runs. A failure reports the files already written.

When the download store and the destination are on the same file system, a file is verified completely and its stored
copy is then moved into place (without replacing anything) instead of being copied, so a large file needs no second copy;
the share is then removed from the store. Otherwise the file is copied as above.
