use crate::ir::SourceProgram;
use crate::interpreter::execute;
use crate::parser::parse_statements;
use crate::type_check::type_check_program;

// ANCHOR: compile
#[salsa::tracked]
pub fn compile(db: &dyn crate::Db, source_program: SourceProgram) -> Vec<f64> {
    let program = parse_statements(db, source_program);
    type_check_program(db, program);
    execute(db, program)
}
// ANCHOR_END: compile
