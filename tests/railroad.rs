#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::railroad::{Dialect, Expression, Predicate};
use oxmaid::{detect, parse, render_with, Diagram, DiagramKind, ErrorKind, RenderOptions};
use support::render;

#[test]
fn detects_all_railroad_headers_and_parses_ir_primitives() {
    for dialect in [Dialect::Ir, Dialect::Ebnf, Dialect::Abnf, Dialect::Peg] {
        assert_eq!(detect(dialect.header()).unwrap(), DiagramKind::Railroad);
        assert_eq!(diagram(dialect.header()).dialect, dialect);
    }
    let chart = diagram(
        r#"railroad-beta
title "Operators"
accTitle: A grammar
accDescr { Arcs and branches
  Four constructs }
value = sequence(terminal("hi"), choice(terminal('x'), terminal('y')), optional(nonterminal("ref")), oneOrMore(terminal('*')), zeroOrMore(special('token')));
ref = sequence(terminal('reference'));"#,
    );
    assert_eq!(chart.title.as_deref(), Some("Operators"));
    assert_eq!(chart.acc_title.as_deref(), Some("A grammar"));
    assert_eq!(
        chart.acc_descr.as_deref(),
        Some("Arcs and branches\nFour constructs")
    );
    assert_eq!(chart.rules.len(), 2);
    let Expression::Sequence(parts) = &chart.rules[0].definition else {
        panic!("expected sequence")
    };
    assert_eq!(parts[0], Expression::Terminal("hi".into()));
    assert!(matches!(&parts[1], Expression::Choice(alts) if alts.len() == 2));
    assert!(
        matches!(&parts[2], Expression::Optional(node) if **node == Expression::NonTerminal("ref".into()))
    );
    assert!(matches!(
        &parts[3],
        Expression::Repetition {
            min: 1,
            max: None,
            ..
        }
    ));
    assert!(matches!(
        &parts[4],
        Expression::Repetition {
            min: 0,
            max: None,
            ..
        }
    ));
    assert_eq!(
        chart.rules[1].definition,
        Expression::Terminal("reference".into())
    );
}

#[test]
fn ebnf_supports_iso_groups_exceptions_and_special_lexical_precedence() {
    let chart = diagram(
        r#"railroad-ebnf-beta
foo ::= ('a' | 'b'), [ opt ] { repeat } item+ - 'x' ;
specialized = ? [text] ? (* EBNF comment *) 'a' /* block */ 'b' ;
optional_item = word?;
ambiguous = 'a'? 'b'?;"#,
    );
    let Expression::Sequence(parts) = &chart.rules[0].definition else {
        panic!("expected sequence")
    };
    assert!(matches!(&parts[0], Expression::Choice(alts) if alts.len() == 2));
    assert!(matches!(&parts[1], Expression::Optional(_)));
    assert!(matches!(
        &parts[2],
        Expression::Repetition {
            min: 0,
            max: None,
            ..
        }
    ));
    assert!(
        matches!(&parts[3], Expression::Exception { included, excluded }
        if matches!(**included, Expression::Repetition { min: 1, max: None, .. }) && **excluded == Expression::Terminal("x".into()))
    );
    assert!(
        matches!(&chart.rules[1].definition, Expression::Sequence(items) if items[0] == Expression::Special("[text]".into()))
    );
    assert!(matches!(
        &chart.rules[2].definition,
        Expression::Optional(_)
    ));
    assert!(
        matches!(&chart.rules[3].definition, Expression::Sequence(items) if items[1] == Expression::Special("'b'".into()))
    );
}

#[test]
fn abnf_preserves_numeric_values_and_repeat_bounds() {
    let chart = diagram(
        r#"railroad-abnf-beta
; comment
address = 2*4( ALPHA / %x30-39 ) [ "@" 3DIGIT ] ;
commented = 0*1"x" 1*DIGIT *%b1000001 / %d46.65 ;"#,
    );
    let Expression::Sequence(parts) = &chart.rules[0].definition else {
        panic!("expected sequence")
    };
    let Expression::Repetition {
        element,
        min: 2,
        max: Some(4),
    } = &parts[0]
    else {
        panic!("expected a bounded repetition")
    };
    assert!(
        matches!(&**element, Expression::Choice(parts) if parts[1] == Expression::Numeric("%x30-39".into()))
    );
    let Expression::Optional(node) = &parts[1] else {
        panic!("expected optional group")
    };
    assert!(
        matches!(&**node, Expression::Sequence(group) if matches!(group[1], Expression::Repetition { min: 3, max: Some(3), .. }))
    );
    assert!(
        matches!(&chart.rules[1].definition, Expression::Choice(parts) if parts[1] == Expression::Numeric("%d46.65".into()))
    );
}

#[test]
fn peg_preserves_ordered_choices_predicates_and_wildcards() {
    let chart = diagram("railroad-peg-beta\nName <- !Keyword &\"x\" (Alpha / '_')+ .* ;\nKeyword <- 'if' / 'else'; # comment\nKeyword <- 'while';");
    let Expression::Sequence(parts) = &chart.rules[0].definition else {
        panic!("expected sequence")
    };
    assert!(
        matches!(&parts[0], Expression::Lookahead { predicate: Predicate::Not, element } if **element == Expression::NonTerminal("Keyword".into()))
    );
    assert!(
        matches!(&parts[1], Expression::Lookahead { predicate: Predicate::And, element } if **element == Expression::Terminal("x".into()))
    );
    assert!(
        matches!(&parts[2], Expression::Repetition { element, min: 1, max: None } if matches!(**element, Expression::Choice(_)))
    );
    assert!(
        matches!(&parts[3], Expression::Repetition { element, min: 0, max: None } if **element == Expression::Any)
    );
    assert!(
        matches!(&chart.rules[1].definition, Expression::Choice(parts) if parts == &[Expression::Terminal("if".into()), Expression::Terminal("else".into())])
    );
    assert_eq!(chart.rules[2].name, "Keyword");
}

#[test]
fn renders_reference_tracks_and_accessible_dialect_names() {
    let svg =
        render("railroad-beta\nzero = zeroOrMore(terminal(\"a\"));\nopt = optional(terminal(''));")
            .unwrap();
    assert!(svg.contains("viewBox=\"0 0 188.921875 193\""));
    assert_eq!(svg.matches("class=\"railroad-rule\"").count(), 2);
    assert_eq!(svg.matches("class=\"railroad-start\"").count(), 2);
    assert_eq!(svg.matches("class=\"railroad-end\"").count(), 2);
    assert!(svg.contains("M 49 38.5 A 10 10 0 0 1 59 48.5 L 59 67"));
    assert!(svg.contains("class=\"railroad-optional\""));
    for (header, name, expr) in [
        (
            "railroad-ebnf-beta",
            "railroadEbnf",
            "expr = (foo | bar)+ ;",
        ),
        (
            "railroad-abnf-beta",
            "railroadAbnf",
            "expr = 1*(foo / bar);",
        ),
        (
            "railroad-peg-beta",
            "railroadPeg",
            "expr <- (foo / bar)+ &foo ;",
        ),
    ] {
        let svg = render(&format!("{header}\n{expr}")).unwrap();
        assert!(svg.contains(&format!("aria-roledescription=\"{name}\"")));
        assert!(svg.contains("class=\"railroad-choice\""));
        assert!(svg.contains("class=\"railroad-repetition\""));
        assert!(svg.contains(">foo</text>"));
        assert!(svg.contains(">bar</text>"));
    }
    assert!(render("railroad-beta")
        .unwrap()
        .contains("viewBox=\"0 0 200 100\""));
}

#[test]
fn honors_source_styles_and_escapes_accessibility_and_symbols() {
    let src = r#"---
config:
  theme: dark
  railroad:
    padding: 8
    fontSize: 18
    fontFamily: sans-serif
    useMaxWidth: false
    terminalFill: '#99ffcc'
    terminalStroke: 'url(test)'
---
railroad-beta
accTitle: A & B
accDescr { First line
 second line }
value = optional(terminal('safe <script>removed()</script> #lt;text#gt;'));"#;
    let options = RenderOptions {
        id_prefix: "syntax\" <id>".into(),
        ..RenderOptions::mermaid12()
    };
    let svg = render_with(src, &options).unwrap();
    assert!(svg.contains("chart-title-syntax&quot; &lt;id&gt;"));
    assert!(svg.contains(">A &amp; B</title>"));
    assert!(svg.contains(">First line\nsecond line</desc>"));
    // Mermaid styles the shapes from the stylesheet, after sanitizing
    // each configured value.
    let styled = render(src).unwrap();
    assert!(styled.contains("rect{fill:#99ffcc;stroke:hsl(180, 0%, 18.3529411765%);"));
    assert!(styled.contains("railroad-diagram{font-family:sans-serif;font-size:18px;}"));
    assert!(!styled.contains("url(test)"));
    assert!(svg.contains(r#"<text x="90.890625" y="18">safe  &lt;text&gt;</text>"#));
    assert!(svg.contains("&lt;text&gt;"));
    assert!(!svg.contains("removed()"));
    assert!(!svg.contains("url(test)"));
    assert!(!svg.contains("width=\"100%\""));
}

#[test]
fn reports_malformed_dialect_syntax() {
    for input in [
        "railroad-beta\nrule = sequence();",
        "railroad-beta\nrule = optional(terminal('x'), terminal('y'));",
        "railroad-beta\nrule = terminal('incomplete);",
        "railroad-beta\n/* unclosed",
        "railroad-ebnf-beta\nfoo = a | ;",
        "railroad-ebnf-beta\nfoo = { a ] ;",
        "railroad-abnf-beta\nfoo = %x ;",
        "railroad-abnf-beta\nfoo = 'ABNF strings need double quotes';",
        "railroad-abnf-beta\nfoo = \"x\" ; comment swallows the terminator",
        "railroad-peg-beta\nfoo = '.';",
        "railroad-peg-beta\nfoo <- item**;",
        "railroad-peg-beta\nfoo <- item",
    ] {
        let error = parse(input).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Syntax, "{input}");
        assert!(error.line() >= 2, "{input}");
    }
}

fn diagram(source: &str) -> oxmaid::railroad::Railroad {
    let Diagram::Railroad(chart) = parse(source).unwrap() else {
        panic!("expected Railroad diagram")
    };
    chart
}
