# File Sharing errors

Failures name a category only, never paths, content, identifiers or peer text: Invalid, Unsupported, NotAvailable (a
concealed refusal that says nothing about possession), ShareUnavailable (the host does not hold the complete share; wire
code `share_unavailable`), Limit, Conflict, Insufficient, Storage, Unknown (possibly committed; never retried blindly) and
Unavailable. Both NotAvailable and ShareUnavailable map to the Services denial until Peer Protocol carries the share code.
