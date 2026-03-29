use salsa::Accumulator;
#[cfg(test)]
use test_log::test;

use crate::ir::{
    Diagnostic, Expression, ExpressionData, Function, FunctionId, Op, Program, SourceProgram,
    StatementData,
};

// ANCHOR: execute
#[salsa::tracked]
pub fn execute<'db>(db: &'db dyn crate::Db, program: Program<'db>) -> Vec<f64> {
    let mut results = vec![];
    for statement in program.statements(db) {
        match &statement.data {
            StatementData::Function(_) => {
                // Function definitions don't produce output
            }
            StatementData::Print(expr) => {
                let value = eval_expression(db, program, &[], &[], expr);
                results.push(value);
            }
        }
    }
    results
}
// ANCHOR_END: execute

// ANCHOR: eval_expression
fn eval_expression<'db>(
    db: &'db dyn crate::Db,
    program: Program<'db>,
    params: &[crate::ir::VariableId<'db>],
    args: &[f64],
    expr: &Expression<'db>,
) -> f64 {
    match &expr.data {
        ExpressionData::Op(lhs, op, rhs) => {
            let lhs = eval_expression(db, program, params, args, lhs);
            let rhs = eval_expression(db, program, params, args, rhs);
            match op {
                Op::Add => lhs + rhs,
                Op::Subtract => lhs - rhs,
                Op::Multiply => lhs * rhs,
                Op::Divide => lhs / rhs,
            }
        }
        ExpressionData::Number(n) => **n,
        ExpressionData::Variable(v) => {
            let index = params.iter().position(|p| p == v);
            match index {
                Some(i) => args[i],
                None => {
                    let span = expr.span;
                    Diagnostic::new(
                        span.start(db),
                        span.end(db),
                        format!("the variable `{}` is not declared", v.text(db)),
                    )
                    .accumulate(db);
                    f64::NAN
                }
            }
        }
        ExpressionData::Call(f, call_args) => {
            let function = find_function(db, program, *f);
            match function {
                Some(func) => {
                    let evaluated_args: Vec<f64> = call_args
                        .iter()
                        .map(|a| eval_expression(db, program, params, args, a))
                        .collect();
                    eval_expression(db, program, func.args(db), &evaluated_args, func.body(db))
                }
                None => {
                    let span = expr.span;
                    Diagnostic::new(
                        span.start(db),
                        span.end(db),
                        format!("the function `{}` is not declared", f.text(db)),
                    )
                    .accumulate(db);
                    f64::NAN
                }
            }
        }
    }
}
// ANCHOR_END: eval_expression

fn find_function<'db>(
    db: &'db dyn crate::Db,
    program: Program<'db>,
    name: FunctionId<'db>,
) -> Option<Function<'db>> {
    crate::type_check::find_function(db, program, name)
}

// ANCHOR: interpret_string
#[cfg(test)]
fn interpret_string(source_text: &str) -> (Vec<f64>, Vec<String>) {
    use salsa::Database;

    use crate::db::CalcDatabaseImpl;
    use crate::parser::parse_statements;

    let db = CalcDatabaseImpl::default();
    let source_program = SourceProgram::new(&db, source_text.to_string());
    let program = parse_statements(&db, source_program);

    db.attach(|db| {
        let results = execute(db, program);
        let diagnostics: Vec<String> = execute::accumulated::<Diagnostic>(db, program)
            .into_iter()
            .map(|d| d.render(db, source_program))
            .collect();
        (results, diagnostics)
    })
}
// ANCHOR_END: interpret_string

#[test]
fn interpret_print() {
    let (results, diagnostics) = interpret_string("print 1 + 2");
    assert_eq!(results, vec![3.0]);
    assert!(diagnostics.is_empty());
}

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

#[test]
fn interpret_nested_calls() {
    let (results, diagnostics) = interpret_string(
        "
            fn double(a) = a * 2
            fn quadruple(a) = double(double(a))
            print quadruple(3)
        ",
    );
    assert_eq!(results, vec![12.0]);
    assert!(diagnostics.is_empty());
}
