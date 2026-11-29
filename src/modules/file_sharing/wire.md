# File Sharing remote

`Remote.new(terms, selection, cache)` holds one host's offering. `ceiling(request, manifest?)` is the most a request can cost
by the requester's own calculation: the exact download price from its verified manifest, the catalog price, or the price of
the longest accepted manifest. `invoke(request, manifest?, bound)` returns the plan bounded by the smaller of that ceiling and the caller's bound. A lost reply is unknown
and never retried.
