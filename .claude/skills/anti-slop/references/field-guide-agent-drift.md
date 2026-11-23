# Field guide: spotting and fixing agent drift (Rust case study)

Read this when reviewing, cleaning up, or extending a codebase that a long-horizon agent has been writing in, or when you're about to write analysis-heavy code yourself and want to avoid the same drift.

The evidence comes from a ~27.6k-line Rust workspace (an IL2CPP metadata dumper) where roughly half was written by hand and half by a long-horizon coding agent. The hand-written code and the agent code sit side by side, so the differences are measurable rather than impressions.

That workspace is not Open Shen. Where its fixes clash with `.claude/rules/`, the rule wins, and the clash is marked **In Open Shen** below. The biggest difference: Open Shen runs on `bevy_ecs`, so free functions taking `&mut World` or a `*Cx` context are the house shape, not drift (see `SKILL.md`, "Rust and Bevy ECS").

## Contents
1. What the drift looks like in numbers
2. What did NOT differ (don't over-flag these)
3. The tells, with fixes
   - Giant accumulator functions
   - Free functions instead of methods
   - Silent bail-outs
   - Stringly-typed everything
   - One literal, many meanings
   - Anonymous tuples
   - Unnamed code shapes and byte patterns
   - Sentence-length, multi-behavior tests
   - Debug probes left in libraries
   - Deep module trees and import chains
   - Comments that claim rigor
4. Cleanup protocol

---

## 1. What the drift looks like in numbers

Early files (written first, mostly by hand) against late files (the agent's bulk output). File modification time is a proxy for authorship, not proof, but the split lines up with what the files look like. Function-length and early-return figures count production code only (everything before `#[cfg(test)]`); the findings row counts whole files.

| Measure | Early (~3.4k lines) | Late (~24k lines) |
|---|---|---|
| Average function length | 17.5 lines | 36.9 lines |
| 90th-percentile function | 35 lines | 104 lines |
| Functions over 100 lines | 3 | 44 |
| Free functions as a share of all functions | 39% | 63% |
| Free functions taking 4+ parameters | 6 | 57 |
| `impl` blocks | 42 | 42 |
| Silent early returns per 1000 lines | 2.6 | 15.6 |
| Deepest indentation | 9 levels | 12 levels |
| `check_slop.py` findings per 1000 lines | 8.0 | 20.9 |

Note the `impl` row: the late code is about six times the production code of the early code and has the same number of `impl` blocks. The new code got functions, not types.

Whole-repo extremes: a 689-line function, a 609-line function, two ~300-line `identify()` functions, and ten files over 800 lines (the largest 1,704). Test names averaged 61 characters against 17 for all functions.

You can reproduce the first table on any repo:
```bash
python3 .claude/skills/anti-slop/scripts/check_slop.py --summary src crates
```

## 2. What did NOT differ (don't over-flag these)

Measuring first kept some false accusations out of the skill. These looked suspicious but turned out to be normal for this project, so don't treat them as agent tells:

- **Verbatim duplication** was only 0.7% of production lines. The problem is size and structure, not copy-paste.
- **One-letter closure parameters** (`|c|`, `|m|`) appear at the same rate in both eras. They're idiomatic Rust when the type is obvious from the iterator.
- **Literal density** was actually *lower* in the late code. Hand-written code is full of PE header offsets too. The problem is not "has numbers", it's one value carrying several meanings (see below).
- **`use super::*;` one level deep** appears in about a third of shallow files in both eras. It's a deliberate prelude. The problem is chains of it through five-plus module levels. **In Open Shen**, `rust.md` is stricter: globs only from a `prelude` or as a test module's `use super::*`.
- **`unsafe` and `.clone()` counts** are domain-driven here (FFI, borrow ergonomics). Don't flag them on count alone.

When you review, keep this discipline: check that a suspected tell actually separates good code from bad in the repo at hand before you build a rule or a review comment around it.

## 3. The tells, with fixes

### Giant accumulator functions

One pass over the input fills five or six maps, then a second pass uses them, then a third scans something else. It reads as a single function but contains five jobs, and the nesting reaches eleven levels.

**Fix:** one method per job, and a top-level method that reads like a table of contents. The five maps become fields of a small struct, so the steps share state without out-parameters.
```rust
struct Identifier<'a> {
    image: &'a Image,
    report: &'a mut Discovery,
    global_getters: BTreeMap<u64, BTreeSet<u64>>,
    namespaces: BTreeMap<u64, u64>,
}

impl Identifier<'_> {
    fn run(&mut self, candidates: &BTreeSet<u64>) {
        self.classify_candidates(candidates);
        self.bind_simple_apis();
        self.scan_code_sections();
        self.bind_lookup_apis();
    }
}
```
Aim for 40 lines or fewer per function; treat 100 as a hard stop. A file past roughly 800 lines is usually two or three modules sharing a name. The next section covers why this is a struct and not more free functions.

### Free functions instead of methods

The late code is 63% free functions against 39% early, with the same 42 `impl` blocks despite roughly six times the code. Concretely:

- `Expr` is a local enum with **no `impl` at all**, yet `replace`, `contains`, `matches_object`, `add_terms` and `collect_globals` all take `&Expr` first. Over 30 free functions do.
- `Discovery`, the shared mutable report, has no methods in its crate.
- Over 100 free functions take `Image` first, even though `Image` already has an `impl` block.
- `(&Image, &mut Discovery)` travels together through **56** signatures, with `&BTreeSet<u64>` joining in 35 more. That is a context struct nobody wrote. Signatures grow a parameter every time the context does, which is how 57 free functions reached four or more parameters (one takes eight).
- `identify` is a free function in **14 different files**, each with a different parameter list: `(image, report)`, `(image, candidates, report)`, `(image, candidates, report, allocator)`, `(image, report, inflate, context)`. Modules are standing in for classes.

Why it hurts: autocomplete on `Expr` shows nothing, so nobody learns it can be searched or rewritten. Every call site must thread the context correctly. State ends up in a function's locals or in `&mut` out-parameters instead of fields. Collisions get resolved by module path (`records::identify`, `types::identify`) instead of by type.

**Fix 1: the first argument is your own type, so it's a method.** Return values instead of filling out-parameters.
```rust
// Before
fn replace(value: &Expr, from: &Expr, to: &Expr) -> Expr { /* ... */ }
fn contains(value: &Expr, needle: &Expr) -> bool { /* ... */ }
fn collect_globals(e: &Expr, out: &mut BTreeSet<u64>) { /* ... */ }

// After
impl Expr {
    fn replace(&self, from: &Expr, to: &Expr) -> Expr { /* ... */ }
    fn contains(&self, needle: &Expr) -> bool { /* ... */ }
    fn globals(&self) -> BTreeSet<u64> { /* ... */ }
}
```

**Fix 2: the same few arguments travel together, so they're a context struct and the functions are its methods.**
```rust
struct Scan<'a> {
    image: &'a Image,
    candidates: &'a BTreeSet<u64>,
    report: &'a mut Discovery,
}

impl Scan<'_> {
    fn layouts(&mut self) { /* ... */ }
    fn initialization(&mut self, allocator: u64) { /* ... */ }
}
```
`initialization(image, candidates, report, allocator)` becomes `initialization(&mut self, allocator)`. Keep the struct to what really travels together; a context with thirty fields is two structs.

**Fix 3: the same function name in many modules means a struct per module, or a trait.** If the orchestrator calls each one by name, a struct per pass with its own `identify(&mut self)` is enough. A trait earns its place only when callers are genuinely interchangeable and it has at least two implementations (`rust.md` bans the one-implementation kind).
```rust
struct LayoutPass<'a> {
    image: &'a Image,
    report: &'a mut Discovery,
}

impl LayoutPass<'_> {
    fn identify(&mut self) { /* ... */ }
}
```
**In Open Shen**, `register` and `install` in every feature crate are the plugin convention, not this tell.

**Fix 4: the type is foreign, so own a wrapper.** Rust's orphan rule stops you adding an `impl` to something like `iced_x86::Instruction`. Wrap the data you work on and put the predicates there. An extension trait would be a one-implementation trait, which `rust.md` bans.
```rust
struct Code<'a>(&'a [Instruction]);

impl Code<'_> {
    fn global_getter_target(&self) -> Option<u64> { /* ... */ }
}
```
**In Open Shen**, `bevy_ecs::World` is the foreign type you'll meet most, and it gets neither a wrapper nor a trait: `fn x(world: &mut World, player: Entity)` is how features talk to each other. The fix there is Fix 1 on the component or resource the logic actually reads.

**When free functions are fine.** Stateless helpers with no natural owner (`parse_header(bytes)`, a unit conversion), constructors, `main`, test helpers, ECS handlers and observers, and script bindings that take a `*Cx` context. The early code is still 39% free functions, mostly small `&str` and integer helpers, and that's healthy. Don't over-correct either: no empty `Manager`/`Helper`/`Utils` structs, no struct whose methods never read `self` (that's a free function in a costume), and no getter and setter on every field. The test is whether the function reads or changes the data of the type it hangs off.

The same applies outside Rust. In Python, functions all taking the same first argument belong on a class or dataclass. In C, a pile of `foo_*(struct foo *f, ...)` is already the right shape; a pile of unrelated `(a, b, c)` helpers that always receive the same triple wants a struct.

### Silent bail-outs

```rust
let Some(type_kind) = report.readers.get("type_kind").and_then(one_byte_field) else {
    return;
};
let Some(byval) = report.readers.get("class_byval_type").and_then(at_zero) else {
    return;
};
```
Repeated hundreds of times in one repo: 134 bare `return None;`, 112 bare `return;`, and 255 `let … else` early exits (the counts overlap). The caller can't tell "nothing to find" from "gave up". A maintainer chasing a missing result has nothing to follow.

**Fix:** make the reason a value, and collect gaps so the end of the run can list what's unresolved.
```rust
enum Gap {
    MissingReader(ReaderKey),
    NoSingleByteField(ReaderKey),
}

fn bind_generic_class(readers: &Readers) -> Result<GenericClass, Gap> {
    let kind = readers.one_byte_field(ReaderKey::TypeKind)?;
    let byval = readers.at_zero(ReaderKey::ClassByvalType)?;
    Ok(GenericClass { kind, byval })
}

match bind_generic_class(&report.readers) {
    Ok(binding) => report.bind(binding),
    Err(gap) => report.gaps.push(gap),
}
```
Rule of thumb: six silent exits in one function means it needs an outcome type.

**In Open Shen**, `let ... else` is still the preferred guard (`rust.md`). A `()` handler may bail on an entity that's legitimately gone. A handler that answers the client may not: its refusals become a `thiserror` enum mapped to a `Retcode`. `anti-patterns.md` entry 1 shows the move.

### Stringly-typed everything

Over 300 calls (145 map operations and 170 helper calls) take a string-literal key, in the form `report.readers.insert("type_definition_size".into(), …)` and `read_value("object_class", …)`, plus `Error(pub String)` and `BTreeMap<String, (u64, u64)>`. A typo is a runtime miss, nothing can find every use, and the compiler can't check coverage.

**Fix:** a fixed set of keys is an enum. Put the display string in one place.
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ReaderKey {
    TypeDefinitionSize,
    ClassByvalType,
    TypeKind,
}

impl ReaderKey {
    fn as_str(self) -> &'static str {
        match self {
            Self::TypeDefinitionSize => "type_definition_size",
            Self::ClassByvalType => "class_byval_type",
            Self::TypeKind => "type_kind",
        }
    }
}
```
Errors get variants too, so callers can match on them.

### One literal, many meanings

`65536` appeared about 20 times in production code and meant at least four different things: maximum record size, lowest plausible pointer, row-count cap, and maximum displacement. Same value, no names.

**Fix:** one constant per *meaning*, never per value. When one limit needs to change, you shouldn't have to read 21 hits and guess.
```rust
const MAX_RECORD_SIZE: u64 = 0x1_0000;
const MIN_PLAUSIBLE_ADDRESS: u64 = 0x1_0000;
const MAX_TABLE_ROWS: usize = 0x1_0000;

fn plausible_record_size(size: u64) -> bool {
    (1..=MAX_RECORD_SIZE).contains(&size)
}
```
The repeated `(1..=N).contains(&size)` check becomes a named predicate in the same move.

### Anonymous tuples

`BTreeSet<(u64, u64, Expr, u64)>` and `BTreeMap<String, (u64, u64)>`. Nobody can tell which `u64` is the call site and which is the stride, or which is "found" and which is "expected".

**Fix:** a struct with named fields, whenever a tuple has three or more fields or two of the same primitive type. A local `let` tuple that dies in the same function is fine.
```rust
struct Allocation {
    call_site: u64,
    allocator: u64,
    count: Expr,
    stride: u64,
}

struct Mismatch {
    found: u64,
    expected: u64,
}
```

### Unnamed code shapes and byte patterns

A condition like `code.len() == 2 && code[0].mnemonic() == M::Mov && code[0].op0_register() == R::RAX && …` repeated in several places, and raw patterns like `window[..3] == [0x48, 0x8b, 0x0d]` inline. A comment next to a bare `0x15` says "written as GENERICINST", so the comment knows the name and the code doesn't use it.

**Fix:** name the shape as a predicate, name the bytes as consts, and let the constant replace the comment.
```rust
// mov rax, [rip+x]; ret
fn global_getter_target(code: &[Instruction]) -> Option<u64> {
    match code {
        [load, ret]
            if load.mnemonic() == M::Mov
                && load.op0_register() == R::RAX
                && load.is_ip_rel_memory_operand()
                && ret.mnemonic() == M::Ret =>
        {
            Some(load.ip_rel_memory_address())
        }
        _ => None,
    }
}

const MOV_RCX_RIP_REL: [u8; 3] = [0x48, 0x8b, 0x0d];
const LEA_RDX_RIP_REL: [u8; 3] = [0x48, 0x8d, 0x15];
const ELEMENT_TYPE_GENERICINST: u8 = 0x15;
```
In Rust, a slice pattern in a `match` is often clearer than index checks on `len() == 2`.

### Sentence-length, multi-behavior tests

Names like `routes_keep_shuffled_flag_branches_and_reject_wrong_copier_inputs` (every `_and_` is a second test), ~300-line test bodies, loops over eight-element positional tuples such as `(image_base, flags, parent, field_type, data, static_mask, pool_a_mask, pool_b_mask)`, and hand-assembled x86 as raw byte arrays with hardcoded patch offsets like `[(17, pool_a), (24, pool_b), (34, copy)]` that silently break when one instruction changes size.

**Fix:**
- One behavior per test. A name containing `_and_` is a question: if each half could fail on its own, it is two tests. **In Open Shen**, `rust.md` wants full-sentence test names, so length alone is no tell.
- Table-driven cases use a struct with named fields, so each row reads as data.
- Build machine-code fixtures with a small assembler helper and labels, so jump targets are computed, not patched by offset.
```rust
struct Case {
    image_base: u64,
    flags_offset: u8,
    static_mask: u32,
}

const CASES: [Case; 2] = [
    Case { image_base: 0x1_4000_1000, flags_offset: 24, static_mask: 0x100 },
    Case { image_base: 0x1_6000_5000, flags_offset: 40, static_mask: 0x800 },
];

#[test]
fn flag_gate_follows_shuffled_masks() {
    for case in &CASES {
        let code = Asm::new(case.image_base)
            .mov_eax_from_rcx(case.flags_offset)
            .test_eax(case.static_mask)
            .jne("static_path")
            .label("static_path")
            .ret()
            .finish();
        // ...
    }
}
```
Rejection cases ("reject wrong inputs") become their own tests with their own names. **In Open Shen**, protocol golden tests keep their captured byte buffers (`rust.md`); a builder there would share the encoder's beliefs and test nothing.

### Debug probes left in libraries

Dozens of `eprintln!("field copy probe {a:#x} => {target:#x}: type {ty:?} …")` dumps in a library crate: development scaffolding that was never removed or gated.

**Fix:** a library never prints. Use the project's logger at `debug`/`trace`, hand diagnostics back through a sink the caller passes in, or delete the probe before committing. `dbg!` never ships. **In Open Shen**, the gate denies `dbg_macro`, and the checker's clippy pass flags new `println!`/`eprintln!` outside tests and `main.rs`.

### Deep module trees and import chains

`discovery/semantic/accessors/metadata/header/types/containers.rs` is seven levels deep, and 16 of the 17 files at depth five or more start with `use super::*;`, each inheriting names from a parent that inherited them from its parent. A reader can't tell where `Image`, `Expr`, `M` or `R` come from without walking the chain. Four of the seven path segments (`accessors`, `metadata`, `header`, `types`) are generic nouns that say nothing about responsibility.

**Fix:** keep paths to about four levels, name modules after what they do (`type_containers.rs`, not `header/types/containers.rs`), and import what you use explicitly in anything deeper than a flat prelude. Split an oversized file by responsibility, not by cutting it at a line number.

### Comments that claim rigor

The comment voice leans on "prove", "corroborate", "independent", "never enough" (those words show up dozens of times) while the code underneath does ordinary pattern matching. A comment that sounds like a proof sets a reader's expectations higher than the code earns.

**Fix:** comments are short and say *why*. State the assumption, skip the verdict.
```rust
// Before
// Both embedded type discriminators are written as GENERICINST. Their
// separation and widths independently corroborate the two inline types.

// After
// Both inline types are tagged GENERICINST, so match on either tag.
```
If an invariant really matters ("a candidate that only points into code never binds an API"), put it where it's enforced: an assertion, a type, or a test, not a module-level essay. **In Open Shen**, "proof" is a protocol term (handshake proofs, HMACs), so the checker doesn't hunt these words; judge them by eye.

## 4. Cleanup protocol

When asked to clean up a drifted codebase, don't rewrite it in one go.

1. Run `check_slop.py --summary` and the full check to get a baseline you can quote.
2. Fix in this order, which is also the order of value: make failures visible (outcome types), then types (enums, structs, named constants), then ownership (move free functions onto the types and context structs they belong to, which also makes splitting easy), then size (split functions, then files), then tests, then noise (debug prints, comments, imports).
3. One behavior-preserving change per commit (when asked to commit, per `commits.md`), with the `rust.md` gate green after each. Refactors that change behavior are a different task; say so and ask.
4. Don't claim equivalence you haven't shown. "Tests pass" is evidence; "should be identical" is not.
5. Re-run the checker at the end and report the before/after numbers.
