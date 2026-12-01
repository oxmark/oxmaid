//! The SVG document Mermaid 12.3's `render` builds around every diagram:
//! the root `<svg>` with its attributes in DOM order, the accessibility title
//! and description, the `<style>` element and the empty `<g>` placeholder.

use crate::dom::Dom;

/// `<svg id width="100%" xmlns><g></g></svg>`, as `appendDivSvgG` creates it.
pub(crate) fn root(id: &str) -> Dom {
    let mut dom = Dom::new("svg");
    dom.attr(Dom::ROOT, "id", id.to_string())
        .attr(Dom::ROOT, "width", "100%")
        .attr(Dom::ROOT, "xmlns", "http://www.w3.org/2000/svg");
    dom.append(Dom::ROOT, "g");
    dom
}

/// Mermaid's `configureSvgSize`.
pub(crate) fn configure_size(dom: &mut Dom, height: String, width: String, use_max_width: bool) {
    if use_max_width {
        dom.attr(Dom::ROOT, "width", "100%");
        dom.attr(Dom::ROOT, "style", format!("max-width: {width}px;"));
    } else {
        dom.attr(Dom::ROOT, "height", height);
        dom.attr(Dom::ROOT, "width", width);
    }
}

/// Adds the stylesheet and the accessibility attributes and elements
/// (`setA11yDiagramInfo`, `addSVGa11yTitleDescription`), then serializes.
pub(crate) fn finish(
    mut dom: Dom,
    id: &str,
    aria_type: &str,
    acc_title: Option<&str>,
    acc_descr: Option<&str>,
    css: String,
) -> String {
    let style = dom.prepend(Dom::ROOT, "style");
    dom.text(style, css);
    dom.attr(Dom::ROOT, "role", "graphics-document document");
    if !aria_type.is_empty() {
        dom.attr(Dom::ROOT, "aria-roledescription", aria_type.to_string());
    }
    if let Some(d) = acc_descr.filter(|d| !d.is_empty()) {
        dom.attr(Dom::ROOT, "aria-describedby", format!("chart-desc-{id}"));
        let n = dom.prepend(Dom::ROOT, "desc");
        dom.attr(n, "id", format!("chart-desc-{id}"));
        dom.text(n, d.to_string());
    }
    if let Some(t) = acc_title.filter(|t| !t.is_empty()) {
        dom.attr(Dom::ROOT, "aria-labelledby", format!("chart-title-{id}"));
        let n = dom.prepend(Dom::ROOT, "title");
        dom.attr(n, "id", format!("chart-title-{id}"));
        dom.text(n, t.to_string());
    }
    let mut out = String::new();
    dom.serialize(Dom::ROOT, &mut out);
    out
}
