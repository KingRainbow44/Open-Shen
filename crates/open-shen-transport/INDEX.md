# Index of `open-shen-transport/`

The message broker's backend-independent half: server identities, the subject grammar, the
envelope header and typed routes.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `src/identity.rs`: `Region`, `Scope`, `ServiceKind` (labels, discriminants, global kinds),
  `ServerId`, `Incarnation`, `Identity` and `IdentityError`.
- `src/lib.rs`: Re-exports only.
- `src/subject.rs`: `Subject` grammar (any, instance and partition forms, `parse`, `parts`),
  `SubjectError`, `QueueGroup`, `Delivery`.
