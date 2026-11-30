# Computation errors

Failures name a category only, never source, results, diagnostics or peer text: Invalid (malformed input, offering or
completion), Unsupported (a runtime pair that is not advertised or not installed), NotAvailable (a concealed refusal, for
example an untrusted requester), Limit (a bound or price overflow), Conflict, Insufficient (credits), Storage, Unknown
(possibly committed; never retried or re-executed blindly) and Unavailable (the worker could not run: an uncharged
service failure). Each converts to and from the matching Services error category.
