# Defining the interpreter

The final piece of our calc compiler is the interpreter,
which actually executes the program and produces output.
As mentioned in the [basic structure](./structure.md),
we don't attempt much incremental re-use here —
once the input changes, we simply re-execute the program.

## The `execute` function

The entry point is the `execute` function, which walks each statement and evaluates `print` expressions:

```rust
{{#include ../../../examples/calc/interpreter.rs:execute}}
```

Like our other top-level functions, `execute` is `#[salsa::tracked]`.
This means Salsa memoizes its result: if the parsed `Program` hasn't changed,
calling `execute` again will return the cached `Vec<f64>` without re-running anything.

Function definitions are skipped — they don't produce output on their own.
Only `print` statements trigger evaluation.

## Evaluating expressions

The core of the interpreter is `eval_expression`,
which recursively evaluates an expression tree to produce a `f64` value:

```rust
{{#include ../../../examples/calc/interpreter.rs:eval_expression}}
```

The function takes the current variable bindings (`params` and `args`) as parallel slices —
parameter names and their corresponding values.
At the top level (for `print` statements), these are empty.
Inside a function call, they hold the function's parameters and the caller's argument values.

The cases are:

- **Op**: evaluate both sides, then apply the arithmetic operator.
- **Number**: return the literal value directly.
- **Variable**: look up the variable name in the current parameter list. If it's not found, accumulate a diagnostic and return `NaN`.
- **Call**: look up the function by name, evaluate all arguments, then evaluate the function body with the arguments bound to the parameters.

### Why not a tracked function?

You might wonder why `eval_expression` is a plain function rather than `#[salsa::tracked]`.
The reason is practical: expression evaluation depends on runtime values (the `args` slice),
not just on salsa-tracked data.
Tracked functions must take a salsa struct as their second parameter,
and the runtime argument values don't fit that pattern.

This is fine — the outer `execute` function is tracked,
so if the program hasn't changed, the entire execution is skipped.
The granularity of reuse is at the program level, which is appropriate for an interpreter.

## Error handling

Even though the checker should catch undeclared variables and functions before we get here,
the interpreter still handles these cases defensively by accumulating diagnostics:

```rust
Diagnostic::new(
    span.start(db),
    span.end(db),
    format!("the variable `{}` is not declared", v.text(db)),
)
.accumulate(db);
```

This follows the same accumulator pattern used in the [parser](./accumulators.md) and [checker](./checker.md).

## Wiring it all together

With the interpreter in place, the `compile` function now chains all three phases:

```rust
{{#include ../../../examples/calc/compile.rs:compile}}
```

The full pipeline is: **parse** → **check** → **execute**.
To collect all diagnostics from the entire pipeline:

```rust
let diagnostics = compile::compile::accumulated::<Diagnostic>(&db, source_program);
```

This gathers errors from parsing, type checking, and execution in one call,
thanks to the transitive nature of accumulators.

## Testing the interpreter

Testing follows the same pattern we've seen throughout the tutorial:

```rust
{{#include ../../../examples/calc/interpreter.rs:interpret_string}}
```

We create a database, set the source text, parse, and then execute.
The test helper returns both the computed results and any diagnostics,
so we can verify both correctness and error reporting:

```rust
#[test]
fn interpret_function_call() {
    let (results, diagnostics) = interpret_string(
        "
            fn area_rectangle(w, h) = w * h
            fn area_circle(r) = 3.14 * r * r
            print area_rectangle(3, 4)
            print area_circle(1)
            print 11 * 2
        ",
    );
    assert_eq!(results, vec![12.0, 3.14, 22.0]);
    assert!(diagnostics.is_empty());
}
```

This is the same example program from the [basic structure](./structure.md) chapter —
our compiler can now parse, check, and execute it end-to-end.

## Incremental reuse in the full pipeline

Let's step back and see how Salsa's incremental reuse works across the entire pipeline.

Suppose the user changes the body of the `area_circle` function.
Here's what happens:

1. **Parsing**: `parse_statements` re-executes (the input text changed). It produces new `Function` tracked structs.
2. **Checking**: `type_check_function` is called for each function. Because `area_rectangle`'s tracked struct has the same fields as before (same name, same args, same body), Salsa skips re-checking it. Only `area_circle` is re-checked.
3. **Execution**: `execute` re-runs because the `Program` changed. (We chose not to do fine-grained reuse at this level.)

The key insight is that **tracked structs are the bridge between phases**.
Even though the parser re-runs fully, it produces tracked structs that Salsa can compare across revisions.
Downstream functions that depend on unchanged tracked structs don't need to re-execute.

This is the core design pattern of Salsa:
cheap phases (like parsing) run in full,
while expensive phases (like type checking) get fine-grained reuse via tracked structs.
