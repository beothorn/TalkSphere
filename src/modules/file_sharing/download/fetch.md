# Multi-host download

`download(share, store, hosts, {perHost, total})` obtains the manifest from the first host that returns a verified one, then
lists the runs of missing pieces once, then requests consecutive ranges from the front of each run, bounded by each
host's download limit, hosts taking turns. A range is only
sent when its exact price fits the host and total bounds. Results are checked; matching pieces of a failed answer are kept. A
host that is unreachable, does not have the share, refuses, fails the check or cannot be paid is dropped. An invocation with
unknown outcome reports its pieces as uncertain and does not request them again in this run; other ranges are still asked of
that host until it has had three unknown outcomes, so one slow reply does not end a long download. The report says
whether the share is complete, pieces stored, how many are missing, which are uncertain, spending per host and dropped hosts.
