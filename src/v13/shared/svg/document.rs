//! The root `<svg>` every diagram opens, and its accessible name.
//!
//! Ports `openSvgRoot` and `textElement` of `shared/src/svg/document.ts`, with the
//! reduced-motion sheet of step-animated edges (`reducedMotionStyle`, D948) and the light and
//! dark sheet of `theme: 'auto'` (`themeStyleSheet`).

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
    open_svg_root_with(w, ctx, o, false);
}

/// `reducedMotionStyle(scope)`: hides the step-animation dots and highlights under
/// `prefers-reduced-motion`.
pub(crate) fn reduced_motion_style(scope: &str) -> String {
    format!(
        "@media (prefers-reduced-motion:reduce){{svg[data-p={scope}] .edge-step-dot[data-p={scope}],svg[data-p={scope}] .edge-step-highlight[data-p={scope}]{{display:none}}}}"
    )
}

/// [`open_svg_root`] with `RootOptions.reducedMotion`: the root gets `data-p` (the style scope
/// of the id prefix) and the scoped reduced-motion `<style>` for step-animated edges (D948).
pub(crate) fn open_svg_root_with(
    w: &mut SvgWriter,
    ctx: &RenderContext<'_>,
    o: &RootOptions<'_>,
    reduced_motion: bool,
) {
    let prefix = ctx.id_prefix;
    let auto = ctx.theme.auto_declarations();
    let scope = (auto.is_some() || reduced_motion)
        .then(|| crate::v13::core::svg::style::style_scope(prefix));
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
        ("id", ctx.root_id.into()),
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
        ("data-p", scope.as_deref().into()),
        ("style", style.into()),
    ];
    for (name, value) in o.attrs {
        crate::v13::core::svg::set_attr(&mut attrs, name, value.clone());
    }
    w.open("svg", &attrs);
    if let Some(scope) = &scope {
        let mut css = auto.map_or(String::new(), |(light, dark)| {
            format!("svg[data-p={scope}]{{{light}}}@media (prefers-color-scheme:dark){{svg[data-p={scope}]{{{dark}}}}}")
        });
        if reduced_motion {
            css.push_str(&reduced_motion_style(scope));
        }
        w.style_sheet(&css);
    }
    if let Some(id) = &title_id {
        w.text_element("title", Some(id), title);
    }
    if let Some(id) = &desc_id {
        w.text_element("desc", Some(id), desc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v13::core::config::value::Map;

    #[test]
    fn writes_the_reduced_motion_sheet_as_mermaid_13() {
        let config = Map::new();
        let options = crate::RenderOptions {
            id_prefix: "d".into(),
            ..Default::default()
        };
        let ctx = RenderContext::new(&config, None, &options);
        let mut w = SvgWriter::new();
        let o = RootOptions {
            name: "flowchart",
            role_description: None,
            view_box: [0.0, 0.0, 10.0, 20.0],
            max_width: true,
            title: " T ",
            desc: "",
            attrs: &[],
        };
        open_svg_root_with(&mut w, &ctx, &o, true);
        w.close();
        // Recorded from `openSvgRoot` of Mermaid 13.0.0 with `reducedMotion: true`.
        assert_eq!(
            w.finish(),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" id=\"d\" class=\"mermaid mermaid-flowchart\" viewBox=\"0 0 10 20\" width=\"100%\" role=\"img\" aria-roledescription=\"flowchart\" aria-labelledby=\"d-title\" data-mermaid-version=\"13.0.0\" data-p=\"d\" style=\"max-width:10px\"><style>@media (prefers-reduced-motion:reduce){svg[data-p=d] .edge-step-dot[data-p=d],svg[data-p=d] .edge-step-highlight[data-p=d]{display:none}}</style><title id=\"d-title\">T</title></svg>"
        );
    }
}
