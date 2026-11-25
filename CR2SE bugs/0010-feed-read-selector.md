# 0010 — Feed read output omits the selector

Status: resolved upstream. [Issue #15](https://github.com/beothorn/CR2SE/issues/15).

## Evidence and impact

Run a latest read. The procedure emits selectedAt and omits the selector required by the output schema and PF-05. A strict reader rejects the successful result. See the pinned [Public Feeds contract](https://github.com/beothorn/CR2SE/blob/53f12451859e0ad207ade9b8a23be20ceb404495/modules/public-feeds/README.md) and [pseudocode](https://github.com/beothorn/CR2SE/blob/53f12451859e0ad207ade9b8a23be20ceb404495/modules/public-feeds/pseudocode/README.md).

## Resolution

The read procedure echoes the request selector. PF-06 checks bounded reads and PF-11 rejects a missing or substituted selector. [Protocol fix](https://github.com/beothorn/CR2SE/commit/f3f764ca3326bb7dde4898728ee8919dfabb1d89).
