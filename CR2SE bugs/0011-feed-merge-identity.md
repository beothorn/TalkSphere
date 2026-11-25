# 0011 — Feed merge uses inconsistent identity keys

Status: resolved upstream. [Issue #16](https://github.com/beothorn/CR2SE/issues/16).

## Evidence and impact

Observe two signed messages from one publisher with the same ID and different bodies. Section 14 identifies one message, while the pseudocode hash key admits both as distinct posts. See the pinned [Public Feeds contract](https://github.com/beothorn/CR2SE/blob/53f12451859e0ad207ade9b8a23be20ceb404495/modules/public-feeds/README.md) and [pseudocode](https://github.com/beothorn/CR2SE/blob/53f12451859e0ad207ade9b8a23be20ceb404495/modules/public-feeds/pseudocode/README.md).

## Resolution

The reader groups verified observations by publisher and message ID. PF-12 retains identical copies once and omits conflicting variants in either arrival order while preserving unrelated posts. [Protocol fix](https://github.com/beothorn/CR2SE/commit/24c1cf1a427ff655f17bdb27d7f3e38d9885264a).
