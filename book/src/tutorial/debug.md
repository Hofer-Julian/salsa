# Defining the parser: debug impls and testing

As the final part of the parser, we need to write some tests.
To do so, we will create a database, set the input source text, run the parser, and check the result.

## Writing the unit test

We can write a simple unit test harness.
The `parse_string` function below creates a database, sets the source text, and then invokes the parser:

```rust
{{#include ../../../examples/calc/parser.rs:parse_string}}
```

Combined with the [`expect-test`](https://crates.io/crates/expect-test) crate, we can then write unit tests like this one:

```rust
{{#include ../../../examples/calc/parser.rs:parse_print}}
```
