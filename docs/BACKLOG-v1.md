# v1 backlog

Items decided for after v0. A v1 plan will order and scope them.

## Emergent philosophies (Pranav's priority)

In v0 a citizen's values change only at birth (parents' mean plus noise), so no living citizen's label ever moves
away from its origin. Pranav wants philosophies to emerge, not only be inherited. v1 adds:

1. **Value spread within a lifetime:** citizens drift toward the values of the people they live and work with
   (household, settlement, partners), at rates set in `configs/`.
2. **Conversion triggers:** a jump to a new value vector after a crisis (famine, deaths in the household), through
   a charismatic figure, or by persuasion. The data model already supports it (`label` apart from `origin`).
3. **Naming emergent philosophies:** find clusters of citizens in value space each year and name the clusters that
   are not close to any archetype, as new labels. Labels are open strings in the engine, metrics and replay format,
   so this needs no format change. Add a `conversion` event kind (`citizen`, `from`, `to`) to the replay events;
   readers skip unknown kinds, so no version bump.
