use cfgrammar::yacc::{YaccKind, YaccOriginalActionKind};
use lrlex::CTLexerBuilder;

fn main() {
    println!("cargo:rerun-if-changed=src/davinci.y");
    println!("cargo:rerun-if-changed=src/davinci.l");
    // Two shift/reduce conflicts, the same as bison reports for c/parser.y. They resolve by shifting.
    CTLexerBuilder::new()
        .lrpar_config(|ctp| {
            ctp.yacckind(YaccKind::Original(YaccOriginalActionKind::UserAction))
                .error_on_conflicts(false)
                .grammar_in_src_dir("davinci.y")
                .unwrap()
        })
        .lexer_in_src_dir("davinci.l")
        .unwrap()
        .build()
        .unwrap();
}
