# File Sharing remote

`Remote.new(terms, selection, cache)` holds one host's offering. `ceiling(request, manifest?)` is the most a request can cost
by the requester's own calculation: the exact download price from its verified manifest, the catalog price, or the price of
the longest accepted manifest. `invoke(request, manifest?)` returns the plan bounded by that ceiling. A lost reply is unknown
and never retried.
