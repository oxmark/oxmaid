#![cfg(feature = "mermaid12")]

mod support;

use oxmaid::{detect, parse, Diagram, DiagramKind, ErrorKind};
use support::render;

#[test]
fn groups_cards_by_indentation_and_keeps_metadata() {
    let input = "kanban\n  todo[Todo]\n    [A card]\n    docs[Documentation]@{ assigned: dev, ticket: T-42, priority: High }\n      ::icon(book)\n      :::urgent\n  done[Done]\n    released{Shipped}";
    let input = input.replace("released{Shipped}", "released{{Shipped}}");
    assert_eq!(detect(&input).unwrap(), DiagramKind::Kanban);
    let Diagram::Kanban(board) = parse(&input).unwrap() else {
        panic!("expected Kanban board");
    };
    assert_eq!(board.columns.len(), 2);
    assert_eq!(board.columns[0].heading.label, "Todo");
    assert_eq!(board.columns[0].cards[0].id, "A card");
    let card = &board.columns[0].cards[1];
    assert_eq!(card.label, "Documentation");
    assert_eq!(card.assigned.as_deref(), Some("dev"));
    assert_eq!(card.ticket.as_deref(), Some("T-42"));
    assert_eq!(card.priority.as_deref(), Some("High"));
    assert_eq!(card.icon.as_deref(), Some("book"));
    assert_eq!(card.class.as_deref(), Some("urgent"));
    assert_eq!(board.columns[1].cards[0].label, "Shipped");
}

#[test]
fn renders_scaled_columns_cards_and_safe_ticket_links() {
    let input = "---\nconfig:\n  kanban:\n    sectionWidth: 200\n    ticketBaseUrl: 'https://example.org/browse/#TICKET#'\n---\nkanban\n  one[Todo]\n    task[A & B]@{ ticket: T-4, assigned: dev, priority: Low }\n  two[Done]";
    let svg = render(input).unwrap();
    assert!(svg.contains("viewBox=\"90 -310 425 111\""));
    assert!(svg.contains("class=\"sections\""));
    assert!(svg.contains("class=\"items\""));
    assert!(svg.contains("width=\"185\" height=\"56\""));
    assert!(svg.contains("href=\"https://example.org/browse/T-4\""));
    assert!(svg.contains("A &amp; B"));
    assert!(svg.contains("stroke=\"blue\""));
    let unsafe_link = input.replace("https://example.org/browse/#TICKET#", "javascript:alert(1)");
    assert!(!render(&unsafe_link).unwrap().contains("href="));
}

#[test]
fn rejects_invalid_boards_with_source_positions() {
    for (source, line) in [
        ("kanban", 1),
        ("kanban\n    one[Todo]\n  two[Done]", 3),
        ("kanban\n:::urgent", 2),
        ("kanban\n  Todo\n    item[unclosed", 3),
        ("kanban\n  Todo\n    item[Done]@{ ticket: unclosed", 3),
    ] {
        let error = parse(source).unwrap_err();
        assert_eq!(
            (error.kind(), error.line()),
            (ErrorKind::Syntax, line),
            "{source}: {error}"
        );
    }
}

#[test]
fn parses_single_and_multiline_markdown_cards() {
    let source =
        "kanban\n  Tasks\n    a[\"`Buy milk`\"]\n    b[\"`Check stock\nReorder supplies`\"]";
    let Diagram::Kanban(board) = parse(source).unwrap() else {
        panic!("expected a Kanban board");
    };
    assert_eq!(board.columns[0].cards[0].label, "Buy milk");
    assert_eq!(
        board.columns[0].cards[1].label,
        "Check stock\nReorder supplies"
    );
    let svg = render(source).unwrap();
    for text in ["Buy milk", "Check stock", "Reorder supplies"] {
        assert!(svg.contains(text), "{svg}");
    }
}
