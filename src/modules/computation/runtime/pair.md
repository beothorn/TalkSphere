# Runtime pairs

A `RuntimePair` is a `language` identifier and a `version` text. `new(language, version)` returns nothing unless the
language is non-empty lowercase ASCII letters, digits, `.`, `_` or `-` starting with a letter or digit, and the version
is non-empty. Pairs compare exactly, so a case change or another version is another pair.
