# Client

`Client` is the installed requester contract. `pricing` is the fixed `readPrice`. `validate_result` runs the complete local check with the authenticated provider as publisher, the offering's price and limits, and refuses anything but
`pass`. `verify` is the local check with the requester-owned expectations `expectationsValue(publisher, price, limits)`; missing or malformed expectations give `inconclusive`. Nothing is sent to the publisher.
