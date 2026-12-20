//! The root `<svg>` every diagram opens, and its accessible name.
//!
//! Ports `openSvgRoot` and `textElement` of `shared/src/svg/document.ts` (the `auto` theme's
//! style sheet and the reduced-motion sheet are not ported: no built-in theme needs them
//! without `theme: auto`).

use crate::v13::core::pipeline::RenderContext;
use crate::v13::core::svg::style::js_trim;
use crate::v13::core::svg::{px, Attr, SvgWriter};

/// `RootOptions` of `openSvgRoot`.
pub(crate) struct RootOptions<'a> {
    /// The diagram's name: the root's class is `mermaid mermaid-<name>`.
    pub name: &'a str,
    /// `aria-roledescription`, when not the name's first word.
    pub role_description: Option<&'a str>,
    /// `[x, y, width, height]`, written as given.
    pub view_box: [f64; 4],
    /// `width="100%"` and a `max-width` style, or the width and height.
    pub max_width: bool,
    /// The accessible title (`accTitle`).
    pub title: &'a str,
    /// The accessible description (`accDescr`).
    pub desc: &'a str,
    /// More attributes on the root, after the standard ones.
    pub attrs: &'a [(&'a str, Attr<'a>)],
}

/// A `Bounds` view box: `[x, y, max(1, ceil(width)), max(1, ceil(height))]`.
pub(crate) fn bounds_view_box(x: f64, y: f64, width: f64, height: f64) -> [f64; 4] {
    [x, y, width.ceil().max(1.0), height.ceil().max(1.0)]
}

/// `openSvgRoot`: opens the root `<svg>` (closed by the diagram's last `close`) and writes the
/// accessible title and description.
pub(crate) fn open_svg_root(w: &mut SvgWriter, ctx: &RenderContext<'_>, o: &RootOptions<'_>) {
    let prefix = ctx.id_prefix;
    let width = o.view_box[2];
    let title = js_trim(o.title);
    let desc = js_trim(o.desc);
    let role = o
        .role_description
        .unwrap_or_else(|| o.name.split(' ').next().unwrap_or(o.name));
    let class = format!("mermaid mermaid-{}", o.name);
    let view_box = o.view_box.to_vec();
    let tail = ctx.theme.root_style_text();
    let style = if o.max_width {
        let head = format!("max-width:{}", px(width));
        if tail.is_empty() {
            head
        } else {
            format!("{head};{tail}")
        }
    } else {
        tail
    };
    let title_id = (!title.is_empty()).then(|| format!("{prefix}-title"));
    let desc_id = (!desc.is_empty()).then(|| format!("{prefix}-desc"));
    let mut attrs: Vec<(&str, Attr<'_>)> = vec![
        ("xmlns", "http://www.w3.org/2000/svg".into()),
        ("id", prefix.into()),
        ("class", class.into()),
        ("viewBox", Attr::List(view_box)),
        (
            "width",
            if o.max_width {
                "100%".into()
            } else {
                width.into()
            },
        ),
        (
            "height",
            if o.max_width {
                Attr::None
            } else {
                o.view_box[3].into()
            },
        ),
        ("role", "img".into()),
        ("aria-roledescription", role.into()),
        ("aria-labelledby", title_id.as_deref().into()),
        ("aria-describedby", desc_id.as_deref().into()),
        ("data-mermaid-version", ctx.version.into()),
        ("style", style.into()),
    ];
    for (name, value) in o.attrs {
        crate::v13::core::svg::set_attr(&mut attrs, name, value.clone());
    }
    w.open("svg", &attrs);
    if let Some(id) = &title_id {
        w.text_element("title", Some(id), title);
    }
    if let Some(id) = &desc_id {
        w.text_element("desc", Some(id), desc);
    }
}
