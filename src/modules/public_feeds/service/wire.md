# Wire

`Remote.read(request)` plans one `read` over the Peer Protocol endpoint with an exact spending ceiling equal to the offering's read price, so a quote above it is refused before anything is reserved. A limit of zero or above the offering's
`maximumResults` is refused locally. Each further page is a separate plan with its own price, and a retry is a new, separately authorized read.
