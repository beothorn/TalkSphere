# Multi-host download

`download(share, store, hosts, {perHost, total})` obtains the manifest from the first host that returns a verified one, then
requests missing pieces in consecutive ranges bounded by each host's download limit, hosts taking turns. A range is only
sent when its exact price fits the host and total bounds. Results are checked; matching pieces of a failed answer are kept. A
host that is unreachable, does not have the share, refuses, fails the check or cannot be paid is dropped. An invocation with
unknown outcome drops the host, reports its pieces as uncertain and does not request them again in this run. The report says
whether the share is complete, pieces stored, missing and uncertain, spending per host and dropped hosts.
