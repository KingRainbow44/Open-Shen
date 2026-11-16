# Index of `open-shen-transport/`

The message broker's backend-independent half: server identities, the subject grammar, the
envelope header and typed routes.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/`, package `open_shen.transport`.
- `proto/envelope.proto`: `Envelope` (sender, trace id, uid, reply status, error) and
  `ReplyStatus`.
- `proto/schema.lock`: Field numbers of every message in `proto/`, checked by
  `schema_matches_the_lock_file` in `src/lib.rs`.
- `src/envelope.rs`: Payload codec (`u16` header length, `Envelope`, body sliced without a copy),
  `Context`, `TraceId`, `Sender`, `EnvelopeError`; golden-byte tests.
- `src/identity.rs`: `Region`, `Scope`, `ServiceKind` (labels, discriminants, global kinds),
  `ServerId`, `Incarnation`, `Identity` and `IdentityError`.
- `src/lib.rs`: Re-exports and the lock test.
- `src/proto.rs`: Includes the generated `open_shen.transport.rs`.
- `src/subject.rs`: `Subject` grammar (any, instance and partition forms, `parse`, `parts`),
  `SubjectError`, `QueueGroup`, `Delivery`.
- `src/typed.rs`: `Rpc`, `InstanceRpc`, `PartitionRpc`, `Topic`, `InstanceTopic`, `PartitionTopic`
  (subject constants bound to message types) and the `Route` and `TopicRoute` they resolve to.
