//! The SVG Mermaid 12.3's unified state renderer writes (`stateRenderer-v3-unified`,
//! the shapes of `rendering-elements`, `insertEdge`, `insertLookDefs` and
//! `setupViewPortForSVG`), around the crate's ELK-style geometry.

use std::fmt::Write;

use super::geometry::{Drawing, NodeText, Text};
use super::{Node, NoteSide, State, StateKind};
use crate::config::Value;
use crate::doc;
use crate::dom::{escape_attr, escape_text, js_num, Dom};
use crate::elk::{self, Rect};
use crate::layout::Point;
use crate::source::decode_entity_markers;
use crate::styles::{fill, stylesheet, user_styles, StyleOptions};
use crate::svg::{css_color, safe_css_value};
use crate::theme::{Theme, V};
use crate::RenderOptions;

/// Mermaid's ELK layout leaves this much padding around the graph.
const OFFSET: f64 = 12.0;
/// `markerOffsets.arrow_barb_neo`.
const BARB_NEO_OFFSET: f64 = 5.5;

const STYLES: &str = r#"
${genColor(options)}
defs [id$="-barbEnd"] {
    fill: ${options.transitionColor};
    stroke: ${options.transitionColor};
  }
g.stateGroup text {
  fill: ${options.nodeBorder};
  stroke: none;
  font-size: 10px;
}
g.stateGroup text {
  fill: ${options.textColor};
  stroke: none;
  font-size: 10px;

}
g.stateGroup .state-title {
  font-weight: bolder;
  fill: ${options.stateLabelColor};
}

g.stateGroup rect {
  fill: ${options.mainBkg};
  stroke: ${options.nodeBorder};
}

g.stateGroup line {
  stroke: ${options.lineColor};
  stroke-width: ${options.strokeWidth || 1};
}

.transition {
  stroke: ${options.transitionColor};
  stroke-width: ${options.strokeWidth || 1};
  fill: none;
}

.stateGroup .composit {
  fill: ${options.background};
  border-bottom: 1px
}

.stateGroup .alt-composit {
  fill: #e0e0e0;
  border-bottom: 1px
}

.state-note {
  stroke: ${options.noteBorderColor};
  fill: ${options.noteBkgColor};

  text {
    fill: ${options.noteTextColor};
    stroke: none;
    font-size: 10px;
  }
}

.stateLabel .box {
  stroke: none;
  stroke-width: 0;
  fill: ${options.mainBkg};
  opacity: 0.5;
}

.edgeLabel .label rect {
  fill: ${options.labelBackgroundColor};
  opacity: 0.5;
}
.edgeLabel {
  background-color: ${options.edgeLabelBackground};
  p {
    background-color: ${options.edgeLabelBackground};
  }
  rect {
    opacity: 0.5;
    background-color: ${options.edgeLabelBackground};
    fill: ${options.edgeLabelBackground};
  }
  text-align: center;
}
.edgeLabel .label text {
  fill: ${options.transitionLabelColor || options.tertiaryTextColor};
}
.label div .edgeLabel {
  color: ${options.transitionLabelColor || options.tertiaryTextColor};
}

.stateLabel text {
  fill: ${options.stateLabelColor};
  font-size: 10px;
  font-weight: bold;
}

.node circle.state-start {
  fill: ${options.specialStateColor};
  stroke: ${options.specialStateColor};
}

.node .fork-join {
  fill: ${options.specialStateColor};
  stroke: ${options.specialStateColor};
}

.node circle.state-end {
  fill: ${options.innerEndBackground};
  stroke: ${options.background};
  stroke-width: 1.5
}
.end-state-inner {
  fill: ${options.compositeBackground || options.background};
  // stroke: ${options.background};
  stroke-width: 1.5
}

.node rect {
  fill: ${options.stateBkg || options.mainBkg};
  stroke: ${options.stateBorder || options.nodeBorder};
  stroke-width: ${options.strokeWidth || 1}px;
}
.node polygon {
  fill: ${options.mainBkg};
  stroke: ${options.stateBorder || options.nodeBorder};;
  stroke-width: ${options.strokeWidth || 1}px;
}
[id$="-barbEnd"] {
  fill: ${options.lineColor};
}

.statediagram-cluster rect {
  fill: ${options.compositeTitleBackground};
  stroke: ${options.stateBorder || options.nodeBorder};
  stroke-width: ${options.strokeWidth || 1}px;
}

.cluster-label, .nodeLabel {
  color: ${options.stateLabelColor};
  // line-height: 1;
}

.statediagram-cluster rect.outer {
  rx: 5px;
  ry: 5px;
}
.statediagram-state .divider {
  stroke: ${options.stateBorder || options.nodeBorder};
}

.statediagram-state .title-state {
  rx: 5px;
  ry: 5px;
}
.statediagram-cluster.statediagram-cluster .inner {
  fill: ${options.compositeBackground || options.background};
}
.statediagram-cluster.statediagram-cluster-alt .inner {
  fill: ${options.altBackground ? options.altBackground : '#efefef'};
}

.statediagram-cluster .inner {
  rx:0;
  ry:0;
}

.statediagram-state rect.basic {
  rx: 5px;
  ry: 5px;
}
.statediagram-state rect.divider {
  stroke-dasharray: 10,10;
  fill: ${options.altBackground ? options.altBackground : '#efefef'};
}

.note-edge {
  stroke-dasharray: 5;
}

.statediagram-note rect {
  fill: ${options.noteBkgColor};
  stroke: ${options.noteBorderColor};
  stroke-width: 1px;
  rx: 0;
  ry: 0;
}
.statediagram-note rect {
  fill: ${options.noteBkgColor};
  stroke: ${options.noteBorderColor};
  stroke-width: 1px;
  rx: 0;
  ry: 0;
}

.statediagram-note text {
  fill: ${options.noteTextColor};
}

.statediagram-note .nodeLabel {
  color: ${options.noteTextColor};
}
.statediagram .edgeLabel {
  color: red; // ${options.noteTextColor};
}

[id$="-dependencyStart"], [id$="-dependencyEnd"] {
  fill: ${options.lineColor};
  stroke: ${options.lineColor};
  stroke-width: ${options.strokeWidth || 1};
}

.statediagramTitleText {
  text-anchor: middle;
  font-size: 18px;
  fill: ${options.textColor};
}

[data-look="neo"].statediagram-cluster rect {
  fill: ${options.mainBkg};
  stroke: ${options.useGradient ? 'url(' + options.svgId + '-gradient)' : options.stateBorder || options.nodeBorder};
  stroke-width: ${options.strokeWidth ?? 1};
}
[data-look="neo"].statediagram-cluster rect.outer {
  rx: ${options.radius}px;
  ry: ${options.radius}px;
  filter: ${options.dropShadow ? options.dropShadow.replace('url(#drop-shadow)', `url(${options.svgId}-drop-shadow)`) : 'none'}
}
"#;

/// `genColor`: one rule set per palette slot, on the color themes.
fn gen_color(theme: &Theme, look: &str) -> String {
    if theme.name != "redux-color" && theme.name != "redux-dark-color" {
        return String::new();
    }
    let arr = |name: &str| match theme.get(name) {
        V::Arr(a) => a.iter().map(V::to_js_string).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    let borders = arr("borderColorArray");
    let bkgs = arr("bkgColorArray");
    if borders.is_empty() {
        return String::new();
    }
    let look = if !look.is_empty()
        && look
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        look
    } else {
        "classic"
    };
    let mut out = String::new();
    for (i, border) in borders.iter().enumerate() {
        let tint = if bkgs.is_empty() {
            String::new()
        } else {
            format!("fill: {};", bkgs[i % bkgs.len()])
        };
        let slot = format!("[data-look=\"{look}\"][data-color-id=\"color-{i}\"]");
        let _ = write!(
            out,
            "\n{slot}.statediagram-cluster rect.outer {{\n stroke: {border};\n {tint}\n}}\n\
             {slot}.statediagram-cluster rect.inner {{\n stroke: {border};\n}}\n\
             {slot}.statediagram-cluster rect.divider {{\n stroke: {border};\n {tint}\n}}\n\
             {slot}.statediagram-cluster .outer path[stroke='none'] {{\n {tint}\n}}\n\
             {slot}.statediagram-cluster .outer path[fill='none'] {{\n stroke: {border};\n}}\n\
             {slot}.statediagram-cluster .divider path[stroke='none'] {{\n {tint}\n}}\n\
             {slot}.statediagram-cluster .divider path[fill='none'] {{\n stroke: {border};\n}}\n"
        );
    }
    out
}

fn or(theme: &Theme, a: &str, b: &str) -> String {
    let v = theme.get(a);
    if v.truthy() {
        v.to_js_string()
    } else {
        theme.s(b)
    }
}

fn state_css(
    theme: &Theme,
    look: &str,
    svg_id: &str,
    config: &crate::config::DiagramConfig,
) -> String {
    let o = StyleOptions {
        theme,
        look,
        svg_id,
    };
    let diagram = fill(STYLES, &o, &mut |expr| match expr {
        "genColor(options)" => gen_color(theme, look),
        "options.strokeWidth || 1" => {
            let v = theme.get("strokeWidth");
            if v.truthy() {
                v.to_js_string()
            } else {
                "1".into()
            }
        }
        "options.strokeWidth ?? 1" => match theme.get("strokeWidth") {
            v if v.is_nullish() => "1".into(),
            v => v.to_js_string(),
        },
        "options.transitionLabelColor || options.tertiaryTextColor" => {
            or(theme, "transitionLabelColor", "tertiaryTextColor")
        }
        "options.compositeBackground || options.background" => {
            or(theme, "compositeBackground", "background")
        }
        "options.stateBkg || options.mainBkg" => or(theme, "stateBkg", "mainBkg"),
        "options.stateBorder || options.nodeBorder" => or(theme, "stateBorder", "nodeBorder"),
        "options.altBackground ? options.altBackground : '#efefef'" => {
            let v = theme.get("altBackground");
            if v.truthy() {
                v.to_js_string()
            } else {
                "#efefef".into()
            }
        }
        e if e.starts_with("options.useGradient") => {
            if theme.get("useGradient").truthy() {
                format!("url({svg_id}-gradient)")
            } else {
                or(theme, "stateBorder", "nodeBorder")
            }
        }
        e if e.starts_with("options.dropShadow") => match theme.get("dropShadow") {
            v if v.truthy() => v.to_js_string().replacen(
                "url(#drop-shadow)",
                &format!("url({svg_id}-drop-shadow)"),
                1,
            ),
            _ => "none".into(),
        },
        e => panic!("unhandled state style expression {e}"),
    });
    stylesheet(&o, &diagram, &user_styles(config))
}

/// The two paths roughjs draws for a circle of diameter 14 with roughness 0.
const END_OUTER: &str = "M7 0 C7 0.40517908122283747, 6.964012880168563 0.816513743121899, 6.893654271085456 1.2155372436685123 C6.823295662002349 1.6145607442151257, 6.716427752933756 2.013397210557766, 6.5778483455013586 2.394141003279681 C6.439268938068961 2.7748847960015954, 6.26476736710249 3.149104622578984, 6.062177826491071 3.4999999999999996 C5.859588285879653 3.8508953774210153, 5.622755194947063 4.189128084166967, 5.362311101832846 4.499513267805774 C5.10186700871863 4.809898451444582, 4.809898451444583 5.10186700871863, 4.499513267805775 5.362311101832846 C4.189128084166968 5.622755194947063, 3.8508953774210166 5.859588285879652, 3.500000000000001 6.06217782649107 C3.149104622578985 6.264767367102489, 2.7748847960015963 6.439268938068961, 2.3941410032796817 6.5778483455013586 C2.013397210557767 6.716427752933756, 1.6145607442151264 6.823295662002349, 1.2155372436685128 6.893654271085456 C0.8165137431218992 6.964012880168563, 0.4051790812228379 7, 4.286263797015736e-16 7 C-0.405179081222837 7, -0.8165137431218985 6.964012880168563, -1.2155372436685121 6.893654271085456 C-1.6145607442151257 6.823295662002349, -2.0133972105577667 6.716427752933756, -2.394141003279681 6.5778483455013586 C-2.774884796001595 6.439268938068961, -3.149104622578983 6.26476736710249, -3.4999999999999982 6.062177826491071 C-3.8508953774210135 5.859588285879653, -4.189128084166966 5.6227551949470636, -4.499513267805773 5.362311101832848 C-4.809898451444581 5.101867008718632, -5.101867008718628 4.809898451444586, -5.3623111018328435 4.499513267805779 C-5.622755194947059 4.189128084166971, -5.859588285879649 3.8508953774210206, -6.062177826491068 3.5000000000000053 C-6.264767367102486 3.14910462257899, -6.439268938068958 2.774884796001602, -6.577848345501356 2.394141003279688 C-6.716427752933754 2.0133972105577738, -6.823295662002347 1.614560744215134, -6.893654271085454 1.215537243668521 C-6.9640128801685615 0.816513743121908, -6.999999999999999 0.4051790812228472, -7 1.0183126166254463e-14 C-7.000000000000001 -0.40517908122282686, -6.964012880168565 -0.8165137431218878, -6.893654271085459 -1.215537243668501 C-6.823295662002352 -1.6145607442151142, -6.716427752933759 -2.0133972105577542, -6.577848345501363 -2.394141003279669 C-6.439268938068967 -2.7748847960015834, -6.264767367102496 -3.149104622578972, -6.062177826491078 -3.4999999999999876 C-5.859588285879661 -3.8508953774210033, -5.6227551949470715 -4.1891280841669545, -5.362311101832856 -4.499513267805763 C-5.10186700871864 -4.809898451444571, -4.809898451444594 -5.10186700871862, -4.499513267805787 -5.362311101832836 C-4.189128084166979 -5.622755194947053, -3.850895377421028 -5.859588285879643, -3.5000000000000133 -6.062177826491062 C-3.1491046225789985 -6.264767367102482, -2.774884796001611 -6.439268938068954, -2.3941410032796973 -6.577848345501353 C-2.0133972105577835 -6.716427752933752, -1.6145607442151435 -6.823295662002345, -1.2155372436685306 -6.893654271085453 C-0.8165137431219176 -6.9640128801685615, -0.40517908122285695 -6.999999999999999, -1.9937625952807352e-14 -7 C0.4051790812228171 -7.000000000000001, 0.8165137431218781 -6.964012880168565, 1.2155372436684913 -6.89365427108546 C1.6145607442151044 -6.823295662002354, 2.013397210557745 -6.716427752933763, 2.3941410032796595 -6.5778483455013665 C2.774884796001574 -6.43926893806897, 3.149104622578963 -6.2647673671025, 3.499999999999979 -6.062177826491083 C3.8508953774209953 -5.859588285879665, 4.189128084166947 -5.622755194947077, 4.499513267805756 -5.362311101832862 C4.809898451444564 -5.1018670087186475, 5.101867008718613 -4.809898451444602, 5.362311101832829 -4.499513267805796 C5.622755194947046 -4.189128084166989, 5.859588285879637 -3.8508953774210393, 6.062177826491056 -3.500000000000025 C6.2647673671024755 -3.1491046225790105, 6.439268938068949 -2.774884796001623, 6.577848345501348 -2.3941410032797092 C6.716427752933747 -2.0133972105577955, 6.823295662002342 -1.6145607442151562, 6.893654271085451 -1.2155372436685434 C6.96401288016856 -0.8165137431219307, 6.982275711847575 -0.2025895406114567, 7 -3.2800750208310675e-14 C7.017724288152425 0.2025895406113911, 7.017724288152424 -0.2025895406114242, 7 0";
const END_INNER: &str = "M2.5 0 C2.5 0.14470681472244193, 2.487147457203058 0.29161205111496386, 2.46201938253052 0.4341204441673258 C2.436891307857982 0.5766288372196877, 2.3987241974763416 0.7190704323420595, 2.3492315519647713 0.8550503583141718 C2.299738906453201 0.991030284286284, 2.2374169168223177 1.124680222349637, 2.165063509461097 1.2499999999999998 C2.092710102099876 1.3753197776503625, 2.0081268553382365 1.496117172916774, 1.915111107797445 1.6069690242163481 C1.8220953602566536 1.7178208755159223, 1.7178208755159226 1.8220953602566536, 1.6069690242163484 1.915111107797445 C1.4961171729167742 2.0081268553382365, 1.375319777650363 2.0927101020998755, 1.2500000000000002 2.1650635094610964 C1.1246802223496375 2.2374169168223172, 0.9910302842862845 2.2997389064532, 0.8550503583141721 2.349231551964771 C0.7190704323420597 2.3987241974763416, 0.576628837219688 2.436891307857982, 0.43412044416732604 2.46201938253052 C0.291612051114964 2.487147457203058, 0.14470681472244212 2.5, 1.5308084989341916e-16 2.5 C-0.1447068147224418 2.5, -0.2916120511149638 2.487147457203058, -0.43412044416732576 2.46201938253052 C-0.5766288372196877 2.436891307857982, -0.7190704323420595 2.3987241974763416, -0.8550503583141718 2.3492315519647713 C-0.991030284286284 2.299738906453201, -1.124680222349637 2.2374169168223177, -1.2499999999999996 2.165063509461097 C-1.375319777650362 2.092710102099876, -1.4961171729167733 2.008126855338237, -1.6069690242163475 1.9151111077974459 C-1.7178208755159217 1.8220953602566548, -1.822095360256653 1.7178208755159234, -1.9151111077974443 1.6069690242163495 C-2.0081268553382357 1.4961171729167755, -2.0927101020998746 1.3753197776503645, -2.1650635094610955 1.250000000000002 C-2.2374169168223164 1.1246802223496395, -2.2997389064531992 0.9910302842862865, -2.34923155196477 0.8550503583141743 C-2.3987241974763407 0.7190704323420621, -2.436891307857981 0.5766288372196907, -2.4620193825305194 0.434120444167329 C-2.487147457203058 0.29161205111496724, -2.5 0.14470681472244545, -2.5 3.636830773662308e-15 C-2.5 -0.14470681472243818, -2.4871474572030587 -0.2916120511149599, -2.4620193825305208 -0.4341204441673218 C-2.436891307857983 -0.5766288372196837, -2.398724197476343 -0.7190704323420553, -2.3492315519647726 -0.8550503583141675 C-2.2997389064532023 -0.9910302842862798, -2.23741691682232 -1.1246802223496328, -2.165063509461099 -1.2499999999999956 C-2.092710102099878 -1.3753197776503583, -2.00812685533824 -1.4961171729167695, -1.9151111077974488 -1.606969024216344 C-1.8220953602566576 -1.7178208755159183, -1.7178208755159263 -1.82209536025665, -1.6069690242163523 -1.9151111077974416 C-1.4961171729167784 -2.0081268553382334, -1.3753197776503672 -2.0927101020998724, -1.2500000000000047 -2.1650635094610937 C-1.1246802223496422 -2.237416916822315, -0.9910302842862897 -2.299738906453198, -0.8550503583141776 -2.3492315519647686 C-0.7190704323420656 -2.3987241974763394, -0.5766288372196942 -2.4368913078579806, -0.43412044416733236 -2.462019382530519 C-0.29161205111497057 -2.4871474572030574, -0.1447068147224489 -2.4999999999999996, -7.120580697431198e-15 -2.5 C0.14470681472243463 -2.5000000000000004, 0.29161205111495647 -2.487147457203059, 0.4341204441673183 -2.4620193825305217 C0.5766288372196802 -2.436891307857984, 0.7190704323420518 -2.3987241974763442, 0.8550503583141642 -2.349231551964774 C0.9910302842862766 -2.2997389064532037, 1.1246802223496295 -2.2374169168223212, 1.2499999999999925 -2.165063509461101 C1.3753197776503554 -2.0927101020998804, 1.4961171729167668 -2.008126855338242, 1.6069690242163412 -1.915111107797451 C1.7178208755159157 -1.82209536025666, 1.8220953602566472 -1.7178208755159294, 1.915111107797439 -1.6069690242163557 C2.0081268553382308 -1.496117172916782, 2.09271010209987 -1.3753197776503712, 2.1650635094610915 -1.2500000000000089 C2.237416916822313 -1.1246802223496466, 2.299738906453196 -0.9910302842862939, 2.3492315519647673 -0.855050358314182 C2.3987241974763385 -0.71907043234207, 2.4368913078579792 -0.5766288372196986, 2.462019382530518 -0.4341204441673369 C2.487147457203057 -0.29161205111497523, 2.4936698970884197 -0.07235340736123454, 2.5 -1.1714553645825241e-14 C2.5063301029115803 0.07235340736121111, 2.50633010291158 -0.07235340736122292, 2.5 0";

/// `btoa(JSON.stringify(points))`.
pub(super) fn points_attr(points: &[Point]) -> String {
    let mut json = String::from("[");
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            json.push(',');
        }
        let _ = write!(json, "{{\"x\":{},\"y\":{}}}", js_num(p.x), js_num(p.y));
    }
    json.push(']');
    base64(json.as_bytes())
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The length Chromium's `getTotalLength` reports for [`elk::rounded_path`]:
/// Skia's `SkContourMeasure` over the path parsed to floats.
pub(super) fn path_length(points: &[Point]) -> f64 {
    let d = elk::rounded_path(points);
    f64::from(skia_length(&d))
}

/// `SkContourMeasure`'s length of an `M`/`L`/`Q` path, in single precision.
pub(super) fn skia_length(d: &str) -> f32 {
    let mut nums: Vec<f32> = Vec::new();
    let mut cmds: Vec<(char, usize)> = Vec::new();
    let mut tok = String::new();
    let flush = |tok: &mut String, nums: &mut Vec<f32>| {
        if !tok.is_empty() {
            nums.push(tok.parse::<f64>().unwrap_or(0.0) as f32);
            tok.clear();
        }
    };
    for c in d.chars() {
        match c {
            'M' | 'L' | 'Q' => {
                flush(&mut tok, &mut nums);
                cmds.push((c, nums.len()));
            }
            ',' | ' ' => flush(&mut tok, &mut nums),
            'e' | 'E' | '.' | '0'..='9' => tok.push(c),
            '-' => {
                if !tok.is_empty() && !tok.ends_with(['e', 'E']) {
                    flush(&mut tok, &mut nums);
                }
                tok.push(c);
            }
            _ => {}
        }
    }
    flush(&mut tok, &mut nums);
    fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        (dx * dx + dy * dy).sqrt()
    }
    fn quad(p: [(f32, f32); 3], distance: f32, mint: i32, maxt: i32) -> f32 {
        let dx = p[1].0 * 0.5 - (p[0].0 + p[2].0) * 0.5 * 0.5;
        let dy = p[1].1 * 0.5 - (p[0].1 + p[2].1) * 0.5 * 0.5;
        let curvy = dx.abs().max(dy.abs()) > 0.5;
        if ((maxt - mint) >> 10) != 0 && curvy {
            let half = (mint + maxt) >> 1;
            let lerp =
                |a: (f32, f32), b: (f32, f32)| (a.0 + (b.0 - a.0) * 0.5, a.1 + (b.1 - a.1) * 0.5);
            let p01 = lerp(p[0], p[1]);
            let p12 = lerp(p[1], p[2]);
            let mid = lerp(p01, p12);
            let d = quad([p[0], p01, mid], distance, mint, half);
            quad([mid, p12, p[2]], d, half, maxt)
        } else {
            let d = dist(p[0], p[2]);
            if distance + d > distance {
                distance + d
            } else {
                distance
            }
        }
    }
    let mut total = 0.0f32;
    let mut cur = (0.0f32, 0.0f32);
    let at = |i: usize| {
        (
            nums.get(i).copied().unwrap_or(0.0),
            nums.get(i + 1).copied().unwrap_or(0.0),
        )
    };
    for &(c, i) in &cmds {
        match c {
            'M' => cur = at(i),
            'L' => {
                let p = at(i);
                total += dist(cur, p);
                cur = p;
            }
            'Q' => {
                let (c1, p) = (at(i), at(i + 2));
                total = quad([cur, c1, p], total, 0, 0x3FFF_FFFF);
                cur = p;
            }
            _ => {}
        }
    }
    total
}

/// `x,y` as JavaScript writes them.
pub(super) fn js_num_pair(x: f64, y: f64) -> String {
    format!("{},{}", js_num(x), js_num(y))
}

pub(super) fn attr(text: &str) -> String {
    let mut out = String::new();
    escape_attr(text, &mut out);
    out
}

pub(super) fn html_text(text: &str) -> String {
    let mut out = String::new();
    escape_text(&decode_entity_markers(text), &mut out);
    out
}

pub(super) fn label_html(lines: &[String]) -> String {
    lines
        .iter()
        .map(|l| format!("<p>{}</p>", html_text(l)))
        .collect::<Vec<_>>()
        .join("")
}

fn shift(r: Rect) -> Rect {
    Rect {
        x: r.x + OFFSET,
        y: r.y + OFFSET,
        ..r
    }
}

pub(super) fn dom_id(id: &str, node: &Node, kind: &str) -> String {
    let typed = if kind.is_empty() {
        String::new()
    } else {
        format!("----{kind}")
    };
    format!("{id}-state-{}{typed}-{}", node.id, node.dom_counter)
}

pub(super) struct Ctx<'a> {
    pub theme: &'a Theme,
    pub look: &'a str,
    pub id: &'a str,
    pub class_defs: &'a [crate::flowchart::ClassDef],
}

/// Writes the diagram; `drawing` is in layout coordinates.
pub(super) fn emit(
    chart: &State,
    text: &[NodeText],
    labels: &[Text],
    drawing: &Drawing,
    options: &RenderOptions,
) -> String {
    emit_with(chart, options, |ctx, inner| {
        let (id, look, theme) = (ctx.id, ctx.look, ctx.theme);
        inner.push_str(r#"<g class="root"><g class="clusters">"#);
        // Color themes give each composite a color slot in turn; its regions
        // share it. Nesting levels alternate the `-alt` cluster class.
        let color_theme = matches!(theme.name.as_str(), "redux-color" | "redux-dark-color");
        let mut colors: Vec<Option<usize>> = vec![None; chart.nodes.len()];
        let mut slot = 0;
        for (i, node) in chart.nodes.iter().enumerate() {
            colors[i] = match node.kind {
                StateKind::Composite if color_theme => {
                    slot += 1;
                    Some(slot - 1)
                }
                StateKind::Concurrent => node.parent.and_then(|p| colors.get(p).copied().flatten()),
                _ => None,
            };
        }
        for (i, node) in chart.nodes.iter().enumerate() {
            if matches!(node.kind, StateKind::Composite | StateKind::Concurrent) {
                let color = colors[i].filter(|_| node.classes.is_empty());
                let mut depth = 0;
                let mut up = node.parent;
                while let Some(p) = up {
                    depth += 1;
                    up = chart.nodes[p].parent;
                }
                if let Some(rect) = drawing.nodes[i].body {
                    let alt = depth % 2 == 1;
                    cluster(inner, ctx, node, &text[i], shift(rect), color, alt);
                }
            }
        }
        inner.push_str(r#"</g><g class="edges edgePaths">"#);
        let marker_end = if look == "neo" {
            format!("{id}_stateDiagram-barbEnd-margin")
        } else {
            format!("{id}_stateDiagram-barbEnd")
        };
        for (t, line) in chart.transitions.iter().zip(&drawing.lines) {
            let Some(points) = line else { continue };
            let points: Vec<Point> = points
                .iter()
                .map(|p| Point {
                    x: p.x + OFFSET,
                    y: p.y + OFFSET,
                })
                .collect();
            let mut drawn = points.clone();
            if look == "neo" && drawn.len() >= 2 {
                let n = drawn.len();
                drawn[n - 1] = elk::pull(drawn[n - 1], drawn[n - 2], BARB_NEO_OFFSET);
            }
            let d = elk::rounded_path(&drawn);
            let eid = format!("edge{}", t.counter);
            let style = if look == "neo" {
                format!(
                    "stroke-dasharray: 0 0 {} 0; stroke-dashoffset: 0;fill:none;;;fill:none",
                    js_num(path_length(&drawn))
                )
            } else {
                "fill:none;;;fill:none".to_string()
            };
            let _ = write!(
                inner,
                r#"<path d="{d}" id="{id}-{eid}" class="edge-thickness-normal edge-pattern-solid transition" style="{style}" data-edge="true" data-et="edge" data-id="{eid}" data-points="{}" data-look="{look}" marker-end="url(#{marker_end})"></path>"#,
                points_attr(&points)
            );
        }
        for (i, node) in chart.nodes.iter().enumerate() {
            let placement = &drawing.nodes[i];
            let Some(body) = placement.body else { continue };
            let body = shift(body);
            for (j, (note, rect)) in node.notes.iter().zip(&placement.notes).enumerate() {
                let rect = shift(*rect);
                let y = body.center().y;
                let (a, b) = if note.side == NoteSide::Left {
                    (rect.x + rect.w, body.x)
                } else {
                    (body.x + body.w, rect.x)
                };
                let pts = [Point { x: a, y }, Point { x: b, y }];
                let note_id = format!("{}----note-{}", node.id, node.dom_counter + j);
                let eid = if note.side == NoteSide::Left {
                    format!("{note_id}-{}", node.id)
                } else {
                    format!("{}-{note_id}", node.id)
                };
                let style = if look == "neo" {
                    let len = path_length(&pts);
                    let pairs = ((len / 4.0).floor()).max(0.0) as usize;
                    let middle = vec!["2 2"; pairs].join(" ");
                    format!(
                        "stroke-dasharray: 0 0 {middle} 0; stroke-dashoffset: 0;fill:none;;;fill:none"
                    )
                } else {
                    "fill:none;;;fill:none".to_string()
                };
                let mut eid_attr = String::new();
                escape_attr(&eid, &mut eid_attr);
                let _ = write!(
                    inner,
                    r#"<path d="{}" id="{id}-{eid_attr}" class="edge-thickness-normal edge-pattern-dashed transition note-edge" style="{style}" data-edge="true" data-et="edge" data-id="{eid_attr}" data-points="{}" data-look="{look}"></path>"#,
                    elk::rounded_path(&pts),
                    points_attr(&pts)
                );
            }
        }
        inner.push_str(r#"</g><g class="edgeLabels">"#);
        for ((t, label), rect) in chart.transitions.iter().zip(labels).zip(&drawing.labels) {
            let Some(rect) = rect else { continue };
            if label.lines.is_empty() {
                continue;
            }
            let rect = shift(*rect);
            let c = rect.center();
            let (w, h) = (label.width, label.height);
            let _ = write!(
                inner,
                r#"<g class="edgeLabel" transform="translate({}, {})"><g class="label" data-id="edge{}" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" class="labelBkg" style="display: table-cell; white-space: nowrap; line-height: 1.5; max-width: 200px; text-align: center;"><span class="edgeLabel">{}</span></div></foreignObject></g></g>"#,
                js_num(c.x),
                js_num(c.y),
                t.counter,
                js_num(-w / 2.0),
                js_num(-h / 2.0),
                js_num(w),
                js_num(h),
                label_html(&label.lines)
            );
        }
        inner.push_str(r#"</g><g class="nodes">"#);
        for (i, node) in chart.nodes.iter().enumerate() {
            let placement = &drawing.nodes[i];
            let Some(body) = placement.body else { continue };
            let body = shift(body);
            if !matches!(node.kind, StateKind::Composite | StateKind::Concurrent) {
                // `sanitizeUrl`: script-like schemes become `about:blank`, other
                // links stay as written (no `new URL()` normalizing here).
                let link = node.link.as_deref().and_then(|l| {
                    crate::flowchart::format_url(l).map(|f| {
                        if f == "about:blank" {
                            f
                        } else {
                            l.trim().to_string()
                        }
                    })
                });
                if let Some(url) = &link {
                    let _ = write!(inner, r#"<a xlink:href="{}""#, attr(url));
                    if let Some(tip) = &node.tooltip {
                        let _ = write!(inner, r#" title="{}""#, attr(tip));
                    }
                    inner.push('>');
                    let mut node_svg = String::new();
                    state_node(&mut node_svg, ctx, node, &text[i], body.center(), body);
                    if let Some(tip) = &node.tooltip {
                        // The tooltip also lands on the node group, last.
                        if let Some(end) = node_svg.find('>') {
                            node_svg.insert_str(end, &format!(r#" title="{}""#, attr(tip)));
                        }
                    }
                    inner.push_str(&node_svg);
                    inner.push_str("</a>");
                } else {
                    state_node(inner, ctx, node, &text[i], body.center(), body);
                }
            }
            for (j, (note, rect)) in node.notes.iter().zip(&placement.notes).enumerate() {
                let rect = shift(*rect);
                note_node(
                    inner,
                    ctx,
                    node,
                    j,
                    note_text(&text[i], j),
                    rect,
                    &note.text,
                );
            }
        }
        inner.push_str("</g></g>");
        let (w, h) = (drawing.width, drawing.height);
        (OFFSET, OFFSET, OFFSET + w, OFFSET + h)
    })
}

/// The SVG around a diagram body: `body` writes the `root` group and returns
/// the drawing's bounding box.
pub(super) fn emit_with(
    chart: &State,
    options: &RenderOptions,
    body: impl FnOnce(&Ctx, &mut String) -> (f64, f64, f64, f64),
) -> String {
    let id = options.id_prefix.as_str();
    let look = match chart.config.look.as_deref() {
        Some("classic") => "classic",
        Some("handDrawn") => "handDrawn",
        _ => "neo",
    };
    let theme = Theme::resolve(&chart.config, "state");
    let svg_id = format!("#{id}");
    let mut css = state_css(&theme, look, &svg_id, &chart.config);
    css.push_str(&class_css(chart, id));
    let ctx = Ctx {
        theme: &theme,
        look,
        id,
        class_defs: &chart.class_defs,
    };

    let mut dom = doc::root(id);
    dom.attr(Dom::ROOT, "class", "statediagram");
    let top = 1; // the `<g>` doc::root appended
    let mut inner = String::new();
    // insertMarkers
    let line_color = theme.s("lineColor");
    if look == "neo" {
        let _ = write!(
            inner,
            r#"<defs><marker id="{id}_stateDiagram-barbEnd" refX="19" refY="7" markerWidth="20" markerHeight="14" markerUnits="strokeWidth" orient="auto"><path d="M 19,7 L11,14 L13,7 L11,0 Z"></path></marker></defs><defs><marker id="{id}_stateDiagram-barbEnd-margin" refX="17" refY="7" markerWidth="20" markerHeight="14" markerUnits="userSpaceOnUse" orient="auto"><path d="M 19,7 L11,14 L13,7 L11,0 Z" fill="{line_color}"></path></marker></defs>"#
        );
    } else {
        let _ = write!(
            inner,
            r#"<defs><marker id="{id}_stateDiagram-barbEnd" refX="19" refY="7" markerWidth="20" markerHeight="14" markerUnits="userSpaceOnUse" orient="auto"><path d="M 19,7 L9,13 L14,7 L9,1 Z"></path></marker></defs>"#
        );
    }
    let (mut x0, mut y0, mut x1, mut y1) = body(&ctx, &mut inner);
    dom.append_raw(top, inner);

    // insertLookDefs
    let flood = if theme.name.contains("dark") {
        "#FFFFFF"
    } else {
        "#000000"
    };
    let mut defs = String::new();
    for (name, size, offset) in [
        ("drop-shadow", "130%", "4"),
        ("drop-shadow-small", "150%", "2"),
    ] {
        let _ = write!(
            defs,
            r#"<defs><filter id="{id}-{name}" height="{size}" width="{size}"><feDropShadow dx="{offset}" dy="{offset}" stdDeviation="0" flood-opacity="0.06" flood-color="{flood}"></feDropShadow></filter></defs>"#
        );
    }
    if theme.get("useGradient").truthy() {
        let _ = write!(
            defs,
            r#"<linearGradient id="{id}-gradient" gradientUnits="objectBoundingBox" x1="0%" y1="0%" x2="100%" y2="0%"><stop offset="0%" stop-color="{}" stop-opacity="1"></stop><stop offset="100%" stop-color="{}" stop-opacity="1"></stop></linearGradient>"#,
            theme.s("gradientStart"),
            theme.s("gradientStop")
        );
    }
    dom.append_raw(Dom::ROOT, defs);

    // setupViewPortForSVG
    let padding = 8.0;
    let mut defs_after = String::new();
    let use_max_width = chart
        .config
        .lookup("state", "useMaxWidth")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    // insertTitle: centered over the drawing, `titleTopMargin` above it.
    if let Some(title) = chart.title.as_deref().filter(|t| !t.is_empty()) {
        let margin = chart
            .config
            .lookup("state", "titleTopMargin")
            .and_then(Value::as_f64)
            .filter(|m| (0.0..=10_000.0).contains(m))
            .unwrap_or(25.0);
        let x = x0 + (x1 - x0) / 2.0;
        let tw = crate::text::arial_width(title, 18.0, crate::text::FontStyle::Regular);
        let _ = write!(
            defs_after,
            r#"<text x="{}" y="{}" class="statediagramTitleText">{}</text>"#,
            js_num(x),
            js_num(-margin),
            html_text(title)
        );
        x0 = x0.min(x - tw / 2.0);
        x1 = x1.max(x + tw / 2.0);
        y0 = y0.min(-margin - 18.0 * 0.905);
        y1 = y1.max(-margin + 18.0 * 0.212);
    }
    if !defs_after.is_empty() {
        dom.append_raw(Dom::ROOT, std::mem::take(&mut defs_after));
    }
    let width = x1 - x0 + padding * 2.0;
    let height = y1 - y0 + padding * 2.0;
    doc::configure_size(&mut dom, js_num(height), js_num(width), use_max_width);
    dom.attr(
        Dom::ROOT,
        "viewBox",
        format!(
            "{} {} {} {}",
            js_num(x0 - padding),
            js_num(y0 - padding),
            js_num(width),
            js_num(height)
        ),
    );
    doc::finish(
        dom,
        id,
        "stateDiagram",
        chart.acc_title.as_deref(),
        chart.acc_descr.as_deref(),
        css,
    )
}

/// The `classDef` rules Mermaid appends to the stylesheet.
fn class_css(chart: &State, id: &str) -> String {
    let mut out = String::new();
    for def in &chart.class_defs {
        if !def
            .name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        {
            continue;
        }
        let props: Vec<(&String, String)> = def
            .styles
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .filter_map(|(k, v)| safe_css_value(v).map(|v| (k, css_color(v))))
            .filter(|(k, _)| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            .collect();
        if props.is_empty() {
            continue;
        }
        let decls: String = props
            .iter()
            .map(|(k, v)| format!("{k}:{v}!important;"))
            .collect();
        let _ = write!(
            out,
            "#{id} .{0}>*{{{decls}}}#{id} .{0} span{{{decls}}}",
            def.name
        );
        if let Some((_, color)) = props.iter().find(|(k, _)| k.as_str() == "color") {
            let _ = write!(out, "#{id} .{} tspan{{fill:{color}!important;}}", def.name);
        }
    }
    out
}

/// Mermaid's `styles2String`: label properties go to the label, the rest
/// to the shape, each marked `!important`.
fn split_styles<'a>(props: impl Iterator<Item = &'a (String, String)>) -> (String, String) {
    // A JS `Map`: a later value replaces an earlier one in place.
    let mut merged: Vec<(String, String)> = Vec::new();
    for (k, v) in props {
        let (k, v) = (k.trim(), v.trim());
        match merged.iter_mut().find(|(mk, _)| mk == k) {
            Some(slot) => slot.1 = v.to_string(),
            None => merged.push((k.to_string(), v.to_string())),
        }
    }
    let mut shape = Vec::new();
    let mut label = Vec::new();
    for (k, v) in &merged {
        if v.is_empty() {
            continue;
        }
        let Some(v) = safe_css_value(v) else { continue };
        let k = k.trim();
        if !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            continue;
        }
        let decl = format!("{k}:{v} !important");
        if k == "color" || k.starts_with("font") || k.starts_with("text") {
            label.push(decl);
        } else {
            shape.push(decl);
        }
    }
    (shape.join(";"), label.join(";"))
}

fn note_text(text: &NodeText, j: usize) -> &Text {
    &text.notes[j]
}

/// A point as roughjs writes it: `x y`.
fn rough_point(p: (f64, f64)) -> String {
    format!("{} {}", js_num(p.0), js_num(p.1))
}

/// The fill path roughjs draws for a closed polygon with roughness 0:
/// straight sides, or (`curved`, a `path` shape) a curve along each side.
/// The curve control points are random in Mermaid; these are fixed.
pub(super) fn rough_fill(points: &[(f64, f64)], curved: bool) -> String {
    let mut d = format!("M{}", rough_point(points[0]));
    for (i, &b) in points.iter().enumerate().skip(1) {
        if curved {
            let a = points[i - 1];
            let _ = write!(d, " C{}", rough_curve(a, b, 0.25, 0.5));
        } else {
            let _ = write!(d, " L{}", rough_point(b));
        }
    }
    if curved {
        let (a, b) = (points[points.len() - 1], points[0]);
        let _ = write!(d, " C{}", rough_curve(a, b, 0.25, 0.5));
    }
    d
}

fn rough_curve(a: (f64, f64), b: (f64, f64), t1: f64, t2: f64) -> String {
    let at = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    format!(
        "{}, {}, {}",
        rough_point(at(t1)),
        rough_point(at(t2)),
        rough_point(b)
    )
}

/// The outline roughjs strokes for a closed polygon with roughness 0: each
/// side drawn twice as a curve.
pub(super) fn rough_outline(points: &[(f64, f64)]) -> String {
    let mut parts = Vec::new();
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        for (t1, t2) in [(0.25, 0.5), (0.3, 0.6)] {
            parts.push(format!(
                "M{} C{}",
                rough_point(a),
                rough_curve(a, b, t1, t2)
            ));
        }
    }
    parts.join(" ")
}

pub(super) fn shadow_small(ctx: &Ctx) -> String {
    if ctx.look != "handDrawn" && ctx.theme.get("nodeShadow").truthy() {
        format!(r#" style="filter:url(#{}-drop-shadow-small)""#, ctx.id)
    } else {
        String::new()
    }
}

pub(super) fn node_label(
    text: &Text,
    width: f64,
    height: f64,
    min_width: f64,
    wrap: f64,
) -> String {
    styled_label(text, width, height, min_width, wrap, "")
}

fn styled_label(
    text: &Text,
    width: f64,
    height: f64,
    min_width: f64,
    wrap: f64,
    label_style: &str,
) -> String {
    let wrapped = text.lines.len() > text.paragraphs.len();
    let lines = if wrapped {
        &text.paragraphs
    } else {
        &text.lines
    };
    let style = if wrapped {
        format!("display: table; white-space: break-spaces; line-height: 1.5; max-width: {}px; text-align: center; width: {}px;", js_num(wrap), js_num(wrap))
    } else if width <= min_width && min_width > 0.0 {
        format!("display: table; white-space: nowrap; line-height: 1.5; max-width: {}px; text-align: center; width: {}px;", js_num(wrap), js_num(min_width))
    } else {
        format!(
            "display: table-cell; white-space: nowrap; line-height: 1.5; max-width: {}px; text-align: center;",
            js_num(wrap)
        )
    };
    let (div, span_style) = if label_style.is_empty() {
        (
            format!(r#"<div xmlns="http://www.w3.org/1999/xhtml" style="{style}">"#),
            String::new(),
        )
    } else {
        let prefix: String = label_style
            .split(';')
            .map(|d| format!("{}; ", d.replacen(':', ": ", 1)))
            .collect();
        (
            format!(
                r#"<div style="{}{style}" xmlns="http://www.w3.org/1999/xhtml">"#,
                attr(&prefix)
            ),
            format!(r#" style="{}""#, attr(label_style)),
        )
    };
    format!(
        r#"<g class="label" style="{}" transform="translate({}, {})"><rect></rect><foreignObject width="{}" height="{}">{div}<span{span_style} class="nodeLabel markdown-node-label">{}</span></div></foreignObject></g>"#,
        attr(label_style),
        js_num(-width / 2.0),
        js_num(-height / 2.0),
        js_num(width),
        js_num(height),
        label_html(lines)
    )
}

pub(super) fn state_node(
    out: &mut String,
    ctx: &Ctx,
    node: &Node,
    text: &NodeText,
    c: Point,
    rect: Rect,
) {
    let id = ctx.id;
    let look = ctx.look;
    let transform = format!("translate({}, {})", js_num(c.x), js_num(c.y));
    match node.kind {
        StateKind::Start => {
            let _ = write!(
                out,
                r#"<g class="node default" id="{}" data-look="{look}" transform="{transform}"><circle class="state-start" r="7" width="14" height="14"{}></circle></g>"#,
                dom_id(id, node, ""),
                shadow_small(ctx)
            );
        }
        StateKind::End => {
            let fill = ctx.theme.s("mainBkg");
            let stroke = ctx.theme.s("lineColor");
            let inner = or(ctx.theme, "stateBorder", "nodeBorder");
            let _ = write!(
                out,
                r#"<g class="node default" id="{}" data-look="{look}" transform="{transform}"><g class="outer-path"{}><path d="{END_OUTER}" stroke="none" stroke-width="0" fill="{fill}" style=""></path><path d="{END_OUTER}" stroke="{stroke}" stroke-width="2" fill="none" stroke-dasharray="0 0" style=""></path><g><path d="{END_INNER}" stroke="none" stroke-width="0" fill="{inner}" style=""></path><path d="{END_INNER}" stroke="{inner}" stroke-width="2" fill="none" stroke-dasharray="0 0" style=""></path></g></g></g>"#,
                dom_id(id, node, ""),
                shadow_small(ctx)
            );
        }
        StateKind::Fork | StateKind::Join => {
            // roughjs's rectangle (roughness 0): a fill and a stroke path.
            let (x, y) = (-rect.w / 2.0, -rect.h / 2.0);
            let corners = [
                (x, y),
                (x + rect.w, y),
                (x + rect.w, y + rect.h),
                (x, y + rect.h),
            ];
            let line = ctx.theme.s("lineColor");
            let _ = write!(
                out,
                r#"<g class="node {} statediagram-state" id="{}" data-look="{look}" transform="{transform}"><g><path d="{}" stroke="none" stroke-width="0" fill="{line}" style=""></path><path d="{}" stroke="{line}" stroke-width="1.3" fill="none" stroke-dasharray="0 0" style=""></path></g></g>"#,
                node.classes.join(" "),
                dom_id(id, node, ""),
                rough_fill(&corners, false),
                rough_outline(&corners),
            );
        }
        StateKind::Choice => {
            let s = rect.w / 2.0;
            let corners = [(0.0, s), (s, 0.0), (0.0, -s), (-s, 0.0)];
            let _ = write!(
                out,
                r#"<g class="node {} statediagram-state" id="{}" data-look="{look}" transform="{transform}"><g><path d="{}" stroke="none" stroke-width="0" fill="{}" style=""></path><path d="{}" stroke="{}" stroke-width="1.3" fill="none" stroke-dasharray="0 0" style=""></path></g></g>"#,
                node.classes.join(" "),
                dom_id(id, node, ""),
                rough_fill(&corners, true),
                ctx.theme.s("mainBkg"),
                rough_outline(&corners),
                ctx.theme.s("nodeBorder"),
            );
        }
        _ if !text.description.lines.is_empty() => {
            // rectWithTitle: the title, a divider, then the descriptions.
            let classes = node.classes.join(" ");
            let (t, d) = (&text.title, &text.description);
            let half = 4.0;
            let bw = t.width.max(d.width);
            let bh = t.height + half + 5.0 + d.height;
            let (x, y) = (-bw / 2.0 - half, -bh / 2.0 - half);
            let _ = write!(
                out,
                r#"<g class="node {classes} statediagram-state" id="{}" data-look="{look}" transform="{transform}"><g><rect class="outer title-state" style="" x="{}" y="{}" width="{}" height="{}"></rect><line class="divider" x1="{}" x2="{}" y1="{}" y2="{}"></line></g><g class="label" style="" transform="translate({}, {})">"#,
                dom_id(id, node, ""),
                js_num(x),
                js_num(y),
                js_num(bw + 2.0 * half),
                js_num(bh + 2.0 * half),
                js_num(x),
                js_num(bw / 2.0 + half),
                js_num(y + t.height + half),
                js_num(y + t.height + half),
                js_num(-bw / 2.0),
                js_num(-bh / 2.0 - half + 3.0),
            );
            let title_dx = if d.width < t.width {
                0.0
            } else {
                (d.width - t.width) / 2.0
            };
            let descr_dx = if d.width > t.width {
                0.0
            } else {
                (t.width - d.width) / 2.0
            };
            // Mermaid keeps a description as written, leading space included.
            let raw = node.descriptions.get(1..).unwrap_or_default();
            let descr_lines: &[String] = if d.lines.len() == raw.len() {
                raw
            } else {
                &d.lines
            };
            for (box_, lines, dx, dy) in [
                (t, &t.lines[..], title_dx, 0.0),
                (d, descr_lines, descr_dx, t.height + half + 5.0),
            ] {
                let _ = write!(
                    out,
                    r#"<foreignObject width="{}" height="{}" transform="translate( {}, {})"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5;"><span class="nodeLabel"><p>{}</p></span></div></foreignObject>"#,
                    js_num(box_.width),
                    js_num(box_.height),
                    js_num(dx + 0.0),
                    js_num(dy),
                    lines
                        .iter()
                        .map(|l| html_text(l))
                        .collect::<Vec<_>>()
                        .join("<br>"),
                );
            }
            out.push_str("</g></g>");
        }
        _ => {
            let classes = node.classes.join(" ");
            let radius = ctx.theme.get("radius");
            let rx = if radius.is_nullish() {
                "5".to_string()
            } else {
                radius.to_js_string()
            };
            let title = &text.title;
            let class_props = node
                .classes
                .iter()
                .filter_map(|c| ctx.class_defs.iter().find(|d| &d.name == c))
                .flat_map(|d| d.styles.iter());
            let (shape_style, label_style) = split_styles(class_props.chain(node.styles.iter()));
            let _ = write!(
                out,
                r#"<g class="node {classes} statediagram-state" id="{}" data-look="{look}" transform="{transform}"><rect class="basic label-container" style="{}" rx="{rx}" ry="{rx}" x="{}" y="{}" width="{}" height="{}"></rect>"#,
                dom_id(id, node, ""),
                attr(&shape_style),
                js_num(-rect.w / 2.0),
                js_num(-rect.h / 2.0),
                js_num(rect.w),
                js_num(rect.h)
            );
            let label_w = (rect.w - 16.0).max(0.0);
            out.push_str(&styled_label(
                title,
                label_w,
                title.height,
                120.0,
                120.0,
                &label_style,
            ));
            out.push_str("</g>");
        }
    }
}

fn note_node(
    out: &mut String,
    ctx: &Ctx,
    node: &Node,
    j: usize,
    text: &Text,
    rect: Rect,
    _raw: &str,
) {
    let id = ctx.id;
    let c = rect.center();
    let look = ctx.look;
    let _ = write!(
        out,
        r#"<g class="node statediagram-note" id="{id}-state-{}----note-{}" data-look="{look}" transform="translate({}, {})"><rect class="basic label-container" style="" x="{}" y="{}" width="{}" height="{}"></rect>"#,
        node.id,
        node.dom_counter + j,
        js_num(c.x),
        js_num(c.y),
        js_num(-rect.w / 2.0),
        js_num(-rect.h / 2.0),
        js_num(rect.w),
        js_num(rect.h)
    );
    out.push_str(&node_label(text, text.width, text.height, 0.0, 200.0));
    out.push_str("</g>");
}

fn cluster(
    out: &mut String,
    ctx: &Ctx,
    node: &Node,
    text: &NodeText,
    rect: Rect,
    color: Option<usize>,
    alt: bool,
) {
    let id = ctx.id;
    let look = ctx.look;
    let color = color
        .map(|c| format!(r#" data-color-id="color-{c}""#))
        .unwrap_or_default();
    let alt = if alt { " statediagram-cluster-alt" } else { "" };
    if node.kind == StateKind::Concurrent {
        let _ = write!(
            out,
            r#"<g class="statediagram-state statediagram-cluster{alt}" id="{}" data-look="{look}"{color}><g><rect class="divider" x="{}" y="{}" width="{}" height="{}" data-look="{look}"></rect></g></g>"#,
            dom_id(id, node, ""),
            js_num(rect.x),
            js_num(rect.y),
            js_num(rect.w),
            js_num(rect.h)
        );
        return;
    }
    let _ = write!(
        out,
        r#"<g class="{}statediagram-state statediagram-cluster{alt}" id="{}" data-id="{}" data-look="{look}"{color}><g><rect class="outer" x="{}" y="{}" width="{}" height="{}" data-look="{look}"></rect></g>"#,
        node.classes
            .iter()
            .map(|c| format!("{c} "))
            .collect::<String>(),
        dom_id(id, node, ""),
        attr(&node.id),
        js_num(rect.x),
        js_num(rect.y),
        js_num(rect.w),
        js_num(rect.h)
    );
    if node.kind != StateKind::Concurrent {
        let t = &text.title;
        let _ = write!(
            out,
            r#"<g class="cluster-label" transform="translate({}, {})"><foreignObject width="{}" height="{}"><div xmlns="http://www.w3.org/1999/xhtml" style="display: table-cell; white-space: nowrap; line-height: 1.5;"><span class="nodeLabel">{}</span></div></foreignObject></g><rect class="inner" x="{}" y="{}" width="{}" height="{}"></rect>"#,
            js_num(rect.center().x - t.width / 2.0),
            js_num(rect.y + 1.0),
            js_num(t.width),
            js_num(t.height),
            label_html(&t.lines),
            js_num(rect.x),
            js_num(rect.y + t.height + 2.0),
            js_num(rect.w),
            js_num((rect.h - t.height - 6.0).max(0.0))
        );
    }
    out.push_str("</g>");
}
