# Defining the checker

Now that we have a working parser, the next step is to validate the parsed program.
The checker's job is to ensure that the user only references variables and functions that have been declared.
As mentioned in the [basic structure](./structure.md), we write the checker in a "context-less" style
that allows for more incremental re-use.

## Top-level structure

The checker entry point is `type_check_program`, a tracked function that iterates over each statement:

```rust
{{#include ../../../examples/calc/type_check.rs:parse_statements}}
```

For each statement, we either type-check a function definition or check the expression in a `print` statement.
Notice that `type_check_program` is `#[salsa::tracked]` — just like our parser.
This means Salsa will memoize its result and track what it reads,
so if the parsed program hasn't changed, the checker won't re-execute.

## Per-function checking

`type_check_function` is a separate tracked function that checks a single function body:

```rust
#[salsa::tracked]
pub fn type_check_function<'db>(
    db: &'db dyn crate::Db,
    function: Function<'db>,
    program: Program<'db>,
) {
    CheckExpression::new(db, program, function.args(db)).check(function.body(db))
}
```

### Why a separate tracked function?

Making `type_check_function` its own tracked function is an important design choice.
Because it takes a `Function` (a tracked struct) as input,
Salsa can reason about reuse at the per-function level.
If the user edits one function, only _that_ function needs to be re-checked —
other functions whose bodies haven't changed will simply return their memoized results.

This is the payoff of using tracked structs in the IR:
even though we re-parse the entire input on every change (because parsing is cheap),
the tracked `Function` structs let us avoid re-checking functions that haven't changed.

## Looking up functions

We also define a tracked helper to find a function by name in the program:

```rust
#[salsa::tracked]
pub fn find_function<'db>(
    db: &'db dyn crate::Db,
    program: Program<'db>,
    name: FunctionId<'db>,
) -> Option<Function<'db>> {
    program
        .statements(db)
        .iter()
        .flat_map(|s| match &s.data {
            StatementData::Function(f) if f.name(db) == name => Some(*f),
            _ => None,
        })
        .next()
}
```

This is tracked so that Salsa can memoize the lookup result.
It also makes the dependency explicit:
if the set of functions changes, Salsa knows to re-execute callers of `find_function`.

## The `CheckExpression` helper

The actual expression-checking logic lives in a `CheckExpression` struct
that carries the database, the program, and the set of variable names currently in scope:

```rust
struct CheckExpression<'input, 'db> {
    db: &'db dyn crate::Db,
    program: Program<'db>,
    names_in_scope: &'input [VariableId<'db>],
}
```

For `print` statements (at the top level), `names_in_scope` is empty — no variables are available.
For function bodies, `names_in_scope` is the function's argument list.

The core method recursively walks the expression tree:

```rust
fn check(&self, expression: &Expression<'db>) {
    match &expression.data {
        crate::ir::ExpressionData::Op(left, _, right) => {
            self.check(left);
            self.check(right);
        }
        crate::ir::ExpressionData::Number(_) => {}
        crate::ir::ExpressionData::Variable(v) => {
            if !self.names_in_scope.contains(v) {
                self.report_error(
                    expression.span,
                    format!("the variable `{}` is not declared", v.text(self.db)),
                );
            }
        }
        crate::ir::ExpressionData::Call(f, args) => {
            if self.find_function(*f).is_none() {
                self.report_error(
                    expression.span,
                    format!("the function `{}` is not declared", f.text(self.db)),
                );
            }
            for arg in args {
                self.check(arg);
            }
        }
    }
}
```

The logic is straightforward:

- **Op**: recursively check both sides.
- **Number**: nothing to check.
- **Variable**: verify it's in scope. If not, report an error.
- **Call**: verify the function exists in the program, and recursively check all arguments.

## Error reporting with accumulators (again)

Just like the parser, the checker reports errors using the `Diagnostic` accumulator:

```rust
fn report_error(&self, span: Span, message: String) {
    Diagnostic::new(span.start(self.db), span.end(self.db), message)
        .accumulate(self.db);
}
```

Because accumulators are collected transitively, when you call
`type_check_program::accumulated::<Diagnostic>(db, program)`,
you get all diagnostics from `type_check_program` _and_ all the `type_check_function` calls it made.
This is what makes the accumulator pattern so convenient —
you don't need to manually thread error collections through your call stack.

## Testing with edits

The checker tests demonstrate one of Salsa's most powerful features: incremental recomputation after edits.
Here's the test helper:

```rust
fn check_string(
    source_text: &str,
    expected_diagnostics: expect_test::Expect,
    edits: &[(&str, expect_test::Expect)],
) {
    use salsa::{Database, Setter};

    let mut db = CalcDatabaseImpl::default();
    db.enable_logging();

    let source_program = SourceProgram::new(&db, source_text.to_string());
    let program = parse_statements(&db, source_program);

    db.attach(|db| {
        let rendered_diagnostics: String =
            type_check_program::accumulated::<Diagnostic>(db, program)
                .into_iter()
                .map(|d| d.render(db, source_program))
                .collect::<Vec<_>>()
                .join("\n");
        expected_diagnostics.assert_eq(&rendered_diagnostics);
    });

    for (new_source_text, expected_diagnostics) in edits {
        source_program
            .set_text(&mut db)
            .to(new_source_text.to_string());
        // Re-run — Salsa will only re-execute what's needed
        db.attach(|db| {
            let program = parse_statements(db, source_program);
            expected_diagnostics
                .assert_debug_eq(
                    &type_check_program::accumulated::<Diagnostic>(db, program),
                );
        });
    }
}
```

Notice the key line: `source_program.set_text(&mut db).to(new_source_text.to_string())`.
This changes the input, creating a new revision.
When we then call `parse_statements` and `type_check_program` again,
Salsa automatically determines which tracked functions need to be re-executed.

For example, the `fix_bad_variable_in_function` test starts with a program that has an error
(`a * b` where `b` is undefined), then edits it to `a * 2`.
After the edit, Salsa re-parses (because the input changed),
but only re-checks the `double` function (because only its body changed).
The `quadruple` function's body hasn't changed, so its check is skipped entirely.

## The `compile` function

Finally, we wire everything together in `compile.rs`:

```rust
{{#include ../../../examples/calc/compile.rs}}
```

This is itself a tracked function, chaining the parser and type checker.
To get all diagnostics (from both parsing and checking), you call:

```rust
let diagnostics = compile::compile::accumulated::<Diagnostic>(&db, source_program);
```

This collects diagnostics accumulated by `parse_statements`, `type_check_program`,
and all the functions they transitively called.
