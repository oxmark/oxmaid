//! A render's inline label settings: `InlineSpans` of `packages/core/src/text/inline.ts`
//! (D177), as far as they reach without extensions. Labels read inline links (`<a>`, and
//! Markdown links in Markdown labels) through `link`, and with `imageLabels: true` inline
//! images through `image`.
//!
//! Not ported: inline-box providers (`extract`, `label`). Mermaid 13's math extension
//! (`$$…$$`) has no port, and the icons extension draws no box without an icon pack (the
//! oracle registers none), so `fa:fa-…` stays text as it does there (`ICON_NOT_RENDERED`).

use crate::v13::core::config::value::{Map, Value};
use crate::v13::core::svg::url::SecurityLevel;

/// `MAX_BOXES`: inline boxes per label.
pub(crate) const MAX_BOXES: usize = 32;

/// `LinkLabelConfig`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LinkConfig {
    pub security: SecurityLevel,
    /// The integrator's `linkSchemes` (lowercase, without `:`), replacing http, https and
    /// mailto.
    pub schemes: Option<Vec<String>>,
    /// Text output (no links).
    pub ascii: bool,
}

/// `ImageLabelConfig`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ImageConfig {
    pub security: SecurityLevel,
    pub ascii: bool,
}

/// `InlineSpans`: what `LabelOptions.inline` gives label layout.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct InlineSpans {
    /// Set when `imageLabels: true`.
    pub image: Option<ImageConfig>,
    /// Inline links; `tagsOnly` clears it.
    pub link: Option<LinkConfig>,
}

impl InlineSpans {
    /// `inlineSpans(providers, warn, 'svg', packs, standIns, { image, securityLevel,
    /// linkSchemes })`, as the draw context makes it.
    pub(crate) fn new(
        security: SecurityLevel,
        image_labels: bool,
        schemes: Option<Vec<String>>,
    ) -> Self {
        InlineSpans {
            image: image_labels.then_some(ImageConfig {
                security,
                ascii: false,
            }),
            link: Some(LinkConfig {
                security,
                schemes,
                ascii: false,
            }),
        }
    }

    /// The render's spans from its config: `securityLevel`, `imageLabels` (truthy) and
    /// `linkSchemes`.
    pub(crate) fn from_config(config: &Map) -> Self {
        let security = SecurityLevel::resolve(config.get("securityLevel").and_then(Value::as_str));
        let images = config.get("imageLabels").is_some_and(Value::truthy);
        let schemes = match config.get("linkSchemes") {
            Some(Value::Arr(list)) => Some(
                list.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect(),
            ),
            _ => None,
        };
        InlineSpans::new(security, images, schemes)
    }

    /// The spans of text output: links drawn as their text, images as their `alt`.
    pub(crate) fn for_text(mut self) -> Self {
        if let Some(image) = &mut self.image {
            image.ascii = true;
        }
        if let Some(link) = &mut self.link {
            link.ascii = true;
        }
        self
    }

    /// `tagsOnly`: for a label that draws no inline boxes, images or links, such as a title.
    pub(crate) fn tags_only(&self) -> InlineSpans {
        InlineSpans {
            image: None,
            link: None,
        }
    }
}
