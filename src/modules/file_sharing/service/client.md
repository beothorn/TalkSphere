# Requester client

Prices a manifest from the provider's stated `manifestBytes` (between 70 and the requester's and offering's bounds; the
result must have exactly that length), a download from the range of the requester's verified manifest (which must equal the
stated `downloadBytes`; no verified manifest means refusal) and a catalog at the fixed price with no factors. Results are
accepted only when the local check passes. No remote check exists. Manifests come from a `Manifests` port; any verified
copy of a share's manifest is equivalent because the ID is its hash.
