# Memory

**Baseline.** [Memory](../../../plugins/memory/README.md) stores a shared installation-level user profile and an assistant profile in `facts.json`. Voice, chat and the panel support recall and updates.

**Changes.** Place the store on the home server. Key user facts by home/person and assistant facts by the configured assistant profile. Inject the owner from trusted interaction context on every remember, recall, forget, list and edit operation. Restrict panel access and provider context to the authorized scope. Anonymous/ambiguous speakers cannot recall, mutate or receive another person's facts. Updating shared assistant facts requires the corresponding write permission. Preserve stable keys, replacement, bounded profiles, ranked recall and existing edit-conflict behavior.

**Migration.** Keep standalone data readable. A home administrator explicitly assigns legacy personal facts to a consenting profile or leaves them local. Preview collisions and retain the original until import is verified. Use stable import identifiers to make retries idempotent. Apply the same explicit ownership choice to assistant facts from multiple installations.

**Acceptance.** Save a fact in the kitchen and recall it as the same person in the living room. Exercise an unrelated speaker, guest, ambiguous match and panel user without access. Check tool output, injected model context and panel routes for isolation. Concurrent edits surface a conflict. Forgetting a fact takes effect on the next authorized lookup. Import two populated Stations twice without duplicating or silently overwriting facts.
