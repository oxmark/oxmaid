//! Byte-for-byte test of the sequence renderer against Mermaid 12.3.
//!
//! `tests/fixtures/sequence-svg-mermaid-12.3.txt` lists every diagram of the
//! sequence corpus that Mermaid draws with its default theme (`redux-color`,
//! neo and classic looks), as `>>> source` (escaped) followed by the FNV-1a 64
//! hash and the length of the SVG Mermaid rendered with the id `d`. It is
//! written by `tools/conformance/sequence/svg_fixture.py`.
//!
//! Set `OXMAID_CONFORMANCE_OUT=dir` to write oxmaid's SVG of each case to
//! `dir/<n>.svg` for diffing against the oracle's output.

use oxmaid::RenderOptions;

/// Cases that still differ from Mermaid, by the hash of Mermaid's SVG.
const KNOWN: &[(&str, &str)] = &[
    // `themeCSS` is not supported.
    (
        "34be7e615feb0a09",
        "should-render-alt-else-section-titles-with-label-box-backgrounds",
    ),
    // Classic-look database labels sit on Chromium's float32 bounding box of
    // the cylinder path (e.g. `y="229.00000381469727"`).
    ("14ce16b3f19755c0", "v2-classic-boxes-around-groups"),
    (
        "cfdc5f9fd264b5a5",
        "v2-classic-participant-creation-and-destruction",
    ),
    (
        "5362cf650e6d9cb0",
        "should-render-stereotypes-with-aliases-in-boxes",
    ),
];

fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn fnv1a64(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| {
        (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

// Mermaid's actor IDs are document-global and its mirrored glyphs reuse IDs.
// Undo only the deliberate ID changes for comparison with the frozen oracle.
fn mermaid_actor_ids(svg: &str) -> String {
    let last_actor = svg
        .split(" id=\"d-actor")
        .skip(1)
        .filter_map(|suffix| suffix.split_once('"')?.0.parse::<usize>().ok())
        .max();
    let mut out = String::with_capacity(svg.len());
    for part in svg.split_inclusive('>') {
        let id = part.split_once(" id=\"d-").and_then(|(head, tail)| {
            let (id, suffix) = tail.split_once('"')?;
            let legacy = if id.starts_with("root-")
                || id
                    .strip_prefix("actor")
                    .is_some_and(|n| n.parse::<usize>().is_ok())
            {
                id.to_string()
            } else if let Some(id) = id.strip_prefix("filled-head-control-") {
                id.split('-').next()?.parse::<usize>().ok()?;
                "d-filled-head-control".into()
            } else if let Some((role, count)) = ["actor-man-torso", "actor-man-arms"]
                .into_iter()
                .find_map(|role| id.strip_prefix(role).map(|count| (role, count)))
            {
                if let Some(n) = count.strip_suffix("-bottom") {
                    n.parse::<usize>().ok()?;
                    format!("{role}{}", last_actor?)
                } else {
                    count.parse::<usize>().ok()?;
                    id.to_string()
                }
            } else {
                return None;
            };
            Some((head, " id=\"", legacy, '"', suffix))
        });
        let attr = id.or_else(|| {
            let (head, tail) = part.split_once(" marker-end=\"url(#d-filled-head-control-")?;
            let (count, suffix) = tail.split_once(')')?;
            count.split('-').next()?.parse::<usize>().ok()?;
            Some((
                head,
                " marker-end=\"url(#",
                "d-filled-head-control".into(),
                ')',
                suffix,
            ))
        });
        if let Some((head, attribute, legacy_id, end, suffix)) = attr {
            out.push_str(head);
            out.push_str(attribute);
            out.push_str(&legacy_id);
            out.push(end);
            out.push_str(suffix);
        } else {
            out.push_str(part);
        }
    }
    out
}

#[test]
fn sequence_hrefs_validate_decoded_entity_values() {
    let src = r#"sequenceDiagram
participant A
participant B
participant C
link A: Guide @ https#58;//example.test/guide?a=1#amp;b=2
links A: {"Email":"mailto#colon;hello@example.test","Custom":"sample#58;palette"}
properties A: {"icon":"https#colon;//example.test/icon.png"}
properties B: {"icon":"sample#58;palette"}
properties C: {"icon":"@shape#45;id"}
A->>B: Hello
B->>C: Bye"#;
    let svg = oxmaid::parse(src)
        .unwrap()
        .to_svg(&RenderOptions::default());
    assert!(svg.contains(r#"xlink:href="https://example.test/guide?a=1&amp;b=2""#));
    assert!(svg.contains(r#"xlink:href="mailto:hello@example.test""#));
    assert!(svg.contains(r#"xlink:href="https://example.test/icon.png""#));
    assert!(svg.contains(r##"xlink:href="#shape-id""##));
    assert!(svg.matches(r#"xlink:href="about:blank""#).count() >= 2);
}

#[test]
fn sequence_svg_matches_mermaid() {
    let fixture = include_str!("fixtures/sequence-svg-mermaid-12.3.txt");
    let out_dir = std::env::var_os("OXMAID_CONFORMANCE_OUT").map(std::path::PathBuf::from);
    let options = RenderOptions {
        id_prefix: "d".into(),
        ..RenderOptions::default()
    };
    let mut lines = fixture.lines();
    let (mut total, mut failures) = (0, Vec::new());
    while let Some(head) = lines.next() {
        let src = unesc(head.strip_prefix(">>> ").expect("case header"));
        let (hash, len) = lines.next().expect("hash line").split_once('\t').unwrap();
        let svg = oxmaid::parse(&src)
            .unwrap_or_else(|e| panic!("case {total} does not parse: {e}\n{src}"))
            .to_svg(&options);
        if let Some(dir) = &out_dir {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(format!("{total}.svg")), &svg).unwrap();
        }
        let oracle_svg = mermaid_actor_ids(&svg);
        let got = format!("{:016x}", fnv1a64(oracle_svg.as_bytes()));
        let known = KNOWN.iter().any(|(h, _)| *h == hash);
        if (got != hash || oracle_svg.len().to_string() != len) && !known {
            failures.push(format!(
                "case {total}: {} bytes, expected {len}\n{}",
                oracle_svg.len(),
                src.lines().take(12).collect::<Vec<_>>().join("\n")
            ));
        }
        total += 1;
    }
    assert!(total > 150, "fixture holds {total} cases");
    assert!(
        failures.is_empty(),
        "{} of {total} SVGs differ from Mermaid 12.3:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn sequence_font_styles_require_valid_values() {
    let render = |size: &str, weight: &str, family: &str| {
        let src = format!(
            "---\nconfig:\n  fontSize: '{size}'\n  fontWeight: '{weight}'\n  fontFamily: '{family}'\n---\nsequenceDiagram\nA->>B: hello"
        );
        oxmaid::parse(&src)
            .unwrap()
            .to_svg(&RenderOptions::default())
    };
    let valid = render("18px", "600", "\"Open Sans\", Arial");
    assert!(valid.contains("font-size: 18px;"));
    assert!(valid.contains("font-weight: 600;"));
    assert!(valid.contains("font-family: &quot;Open Sans&quot;, Arial;"));

    let invalid = render("18px; invalid", "600; invalid", "Arial,");
    assert!(invalid.contains("font-size: 16px;"));
    assert!(invalid.contains("font-weight: 400;"));
    assert!(!invalid.contains("font-family: Arial,;"));
    assert!(!invalid.contains("invalid"));
}
